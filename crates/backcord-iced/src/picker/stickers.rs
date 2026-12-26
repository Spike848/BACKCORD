//! The Stickers tab: the search field; the rail of collections (Favorites,
//! Frequently Used, every server's own stickers, the open server's first,
//! then Discord's default packs); the grid of 96 px tiles in columns under
//! each collection's name, those this account may not send here greyed with
//! a lock; the pointed sticker's name at the foot. A click sends a sticker
//! as a message of its own; its star keeps it among the favourites. Only
//! the pictures in sight and a screen either side are asked of the core.

use std::hash::{Hash, Hasher};

use backcord_core::application::{Action, StickerPicture};
use iced::{
    Alignment, Element, Length, Rectangle, Size, Task,
    widget::{Space, button, column, container, mouse_area, row, stack},
};

use super::{
    Event, Picker, View,
    kit::{self, Grid},
};
use crate::{
    app::Message,
    controls::lit_style,
    ctx::Cx,
    media::{Fit, Shot},
    pictures::Icon,
    widgets::Pic,
};

/// A tile's side, the gap between them and the grid's edge, as Discord's
/// picker has them, and a collection's heading's height.
const TILE: f32 = 96.0;
const GAP: f32 = 8.0;
const PADDING: f32 = 12.0;
const HEADING: f32 = 28.0;

/// What a collection's heading and rail button show.
pub enum Mark {
    Clock,
    /// A server's icon, by its address.
    Icon(String),
    /// A pack's first sticker's picture, by its address.
    Sticker(String),
}

pub enum Item {
    Heading(String),
    Sticker {
        id: String,
        name: String,
        picture: String,
        usable: bool,
        favorite: bool,
    },
}

#[derive(Default)]
pub struct Stickers {
    grid: Grid<Item, Mark>,
    /// The section each heading heads, by the heading's place.
    headings: std::collections::HashMap<usize, usize>,
    /// The pictures last asked for.
    asked: Vec<String>,
    /// Each section's collection id, in the rail's order, so a click on
    /// the rail finds its collection again once a search is cleared.
    ids: Vec<String>,
}

impl Stickers {
    pub fn section_top(&self, index: usize) -> Option<f32> {
        self.grid.sections.get(index).map(|section| section.top)
    }

    /// How tall the grid is.
    pub fn height(&self) -> f32 {
        self.grid.height
    }

    /// What the section at `index` is kept folded by, and whether it is.
    pub fn fold_of(&self, index: usize) -> Option<(String, bool)> {
        let section = self.grid.sections.get(index)?;
        Some((section.key.clone(), section.folded))
    }

    /// The place of the section showing collection `id`.
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.ids.iter().position(|known| known == id)
    }

    /// Where an arrow key goes from `from`, and how far the grid scrolls
    /// to show it.
    pub(super) fn step(
        &self,
        from: Option<usize>,
        way: kit::Way,
        scroll: kit::Scroll,
    ) -> (Option<usize>, Option<f32>) {
        let takes = |item: &Item| matches!(item, Item::Sticker { .. });
        let to = self.grid.step(from, way, scroll, false, takes);
        (to, to.and_then(|to| self.grid.reveal(to, scroll)))
    }

    /// The tile at `index` as a screen reader says it.
    pub(super) fn named(&self, index: usize) -> Option<String> {
        let Item::Sticker { name, usable, .. } = &self.grid.tiles.get(index)?.item else {
            return None;
        };
        let mut words = name.clone();
        if !usable {
            crate::app::focus::after(&mut words, backcord_iced_kit::i18n::tr("Not available"));
        }
        Some(words)
    }

    /// What the tile at `index` is known by in any layout, and where that is
    /// in this one.
    pub(super) fn known(&self, index: usize) -> Option<kit::Known> {
        match &self.grid.tiles.get(index)?.item {
            Item::Sticker { id, .. } => Some(self.grid.known(index, id.clone())),
            Item::Heading(_) => None,
        }
    }

    pub(super) fn again(&self, known: &kit::Known) -> Option<usize> {
        let is = |item: &Item| matches!(item, Item::Sticker { id, .. } if *id == known.1);
        self.grid.again(known, is)
    }

    /// Whether the sticker at `index` is a favourite.
    pub(super) fn favorite(&self, index: usize) -> bool {
        let tile = self.grid.tiles.get(index);
        tile.is_some_and(|tile| matches!(tile.item, Item::Sticker { favorite: true, .. }))
    }

    /// The collection id of the rail's section at `index`.
    pub fn section_id(&self, index: usize) -> Option<&str> {
        self.ids.get(index).map(String::as_str)
    }

    /// The top of the section showing collection `id`.
    pub fn top_of(&self, id: &str) -> Option<f32> {
        self.section_top(self.index_of(id)?)
    }

    /// The servers' icons the rail and headings show, from the app's
    /// pictures.
    pub fn icons(&self) -> Vec<String> {
        self.grid
            .sections
            .iter()
            .filter_map(|section| match &section.mark {
                Mark::Icon(url) => Some(url.clone()),
                _ => None,
            })
            .collect()
    }
}

impl Picker {
    /// The usable sticker at `index` of the Stickers tab opened for the
    /// composer: its id, name and picture (Sticker Preview, `chat_extras.rs`).
    pub(crate) fn sticker_at(&self, index: usize) -> Option<(String, String, String)> {
        if self.tab != super::Tab::Stickers || self.target != super::Target::Composer {
            return None;
        }
        match self.sticker_item(index)? {
            Item::Sticker {
                id,
                name,
                picture,
                usable: true,
                ..
            } => Some((id.clone(), name.clone(), picture.clone())),
            _ => None,
        }
    }

    pub(super) fn build_stickers(&mut self, cx: &Cx<'_>) {
        let state = cx.state();
        // Hide Unusable Expressions, in Plugins.
        let hide = crate::chat_extras::PickerRules::of(&cx.layout.prefs).hide_unusable;
        let picker_state = &state.stickers;
        let nitro = cx.client.app.discord_nitro();
        let listed = picker_state.listed(nitro);
        let mut hasher = std::hash::DefaultHasher::new();
        picker_state.query.hash(&mut hasher);
        // Which stickers are usable: Nitro's, or Fake Nitro's.
        (nitro, backcord_core::extras::fake_nitro().on, hide).hash(&mut hasher);
        // A search looks in every section, folded or not.
        let folded: &[String] = if picker_state.query.trim().is_empty() {
            &cx.layout.prefs.folded_picker
        } else {
            &[]
        };
        kit::folds(folded).hash(&mut hasher);
        for collection in &listed {
            (collection.id, collection.name, collection.stickers.len()).hash(&mut hasher);
            for (sticker, usable) in &collection.stickers {
                (&sticker.id, &sticker.name, *usable).hash(&mut hasher);
            }
        }
        for sticker in &picker_state.favorites {
            sticker.id.hash(&mut hasher);
        }
        let signature = hasher.finish();
        let picker = &mut *self;
        if picker.built == signature {
            return;
        }
        picker.built = signature;
        let width = picker.grid_width();
        let Some(tab) = &mut picker.stickers else {
            return;
        };
        let columns = (((width - 2.0 * PADDING + GAP) / (TILE + GAP)).floor() as usize).max(1);
        let favorites = &picker_state.favorites;
        let mut grid = Grid::default();
        let mut headings = std::collections::HashMap::new();
        let mut ids = Vec::new();
        let mut top = 0.0;
        for collection in listed {
            let mut shown: Vec<_> = collection
                .stickers
                .iter()
                .filter(|(_, usable)| *usable || !hide)
                .collect();
            if shown.is_empty() {
                continue;
            }
            let start = top;
            let mark = if collection.id == "frequent" {
                Mark::Clock
            } else {
                let server = backcord_core::discord::server_id(collection.id);
                match state
                    .servers
                    .iter()
                    .find(|known| known.id == server)
                    .and_then(|server| server.icon.clone())
                {
                    Some(url) => Mark::Icon(url),
                    None => Mark::Sticker(
                        shown
                            .first()
                            .map(|(sticker, _)| sticker.picture.clone())
                            .unwrap_or_default(),
                    ),
                }
            };
            // The core's own two collections are named in English; a
            // server's or a pack's name is shown as it is.
            let name: String = match collection.id {
                "favorites" | "frequent" => backcord_iced_kit::i18n::t(collection.name),
                _ => collection.name.to_owned(),
            };
            headings.insert(grid.tiles.len(), grid.sections.len());
            grid.place(
                Rectangle::new(iced::Point::new(0.0, top), Size::new(width, HEADING)),
                Item::Heading(name.clone()),
            );
            top += HEADING;
            let key = format!("stickers/{}", collection.id);
            let shut = folded.contains(&key);
            if shut {
                shown.clear();
            }
            for (index, (sticker, usable)) in shown.iter().copied().enumerate() {
                let (column, line) = (index % columns, index / columns);
                grid.place(
                    Rectangle::new(
                        iced::Point::new(
                            PADDING + column as f32 * (TILE + GAP),
                            top + line as f32 * (TILE + GAP),
                        ),
                        Size::new(TILE, TILE),
                    ),
                    Item::Sticker {
                        id: sticker.id.clone(),
                        name: sticker.name.clone(),
                        picture: sticker.picture.clone(),
                        usable: *usable,
                        favorite: favorites.iter().any(|known| known.id == sticker.id),
                    },
                );
            }
            top += shown.len().div_ceil(columns) as f32 * (TILE + GAP) + GAP;
            grid.sections.push(kit::Section {
                top: start,
                end: top,
                mark,
                name,
                key,
                folded: shut,
            });
            ids.push(collection.id.to_owned());
        }
        grid.height = top;
        tab.grid = grid;
        tab.headings = headings;
        tab.ids = ids;
        picker.hover = None;
        picker.keyed = None;
    }

    /// Tells the core the pictures of the tiles in sight, and the packs'
    /// first stickers the rail shows; it lets go of the rest.
    pub(super) fn ask_stickers(&mut self, cx: &mut Cx<'_>) {
        let picker = &mut *self;
        let scroll = picker.scroll;
        let Some(tab) = &mut picker.stickers else {
            return;
        };
        let mut asked: Vec<String> = Vec::new();
        for section in &tab.grid.sections {
            if let Mark::Sticker(url) = &section.mark
                && !url.is_empty()
                && !asked.contains(url)
            {
                asked.push(url.clone());
            }
        }
        for (_, tile) in tab.grid.in_sight(scroll) {
            if let Item::Sticker { picture, .. } = &tile.item
                && !asked.contains(picture)
            {
                asked.push(picture.clone());
            }
        }
        if asked == tab.asked {
            return;
        }
        tab.asked.clone_from(&asked);
        cx.client.dispatch(Action::StickersShown(asked));
    }

    pub(super) fn stickers_search(&mut self, text: String, cx: &mut Cx<'_>) -> Task<Message> {
        cx.dispatch(Action::SearchStickers(text));
        self.scroll_grid(0.0)
    }

    fn sticker_item(&self, index: usize) -> Option<&Item> {
        Some(&self.stickers.as_ref()?.grid.tiles.get(index)?.item)
    }

    pub(super) fn sticker_pick(&self, index: usize, cx: &mut Cx<'_>) -> Task<Message> {
        let Some(Item::Sticker {
            id, usable: true, ..
        }) = self.sticker_item(index)
        else {
            return Task::none();
        };
        let id = id.clone();
        cx.dispatch(Action::PickSticker(id));
        self.ask_close(cx)
    }

    /// Enter sends the first sticker the search shows; nothing without a
    /// search.
    pub(super) fn sticker_first(&self, cx: &mut Cx<'_>) -> Task<Message> {
        if self.field.text().trim().is_empty() {
            return Task::none();
        }
        let first = Some(self).and_then(|picker| {
            picker
                .stickers
                .as_ref()?
                .grid
                .tiles
                .iter()
                .position(|tile| matches!(tile.item, Item::Sticker { usable: true, .. }))
        });
        match first {
            Some(first) => self.sticker_pick(first, cx),
            None => Task::none(),
        }
    }

    pub(super) fn sticker_star(&self, index: usize, cx: &mut Cx<'_>) {
        if let Some(Item::Sticker { id, .. }) = self.sticker_item(index) {
            let id = id.clone();
            cx.dispatch(Action::FavoriteSticker(id));
        }
    }
}

impl<'a> View<'a> {
    fn sticker_mark(self, mark: &Mark, side: f32) -> Element<'a, Message> {
        let size = side as u32;
        let state = self.cx.state;
        match mark {
            Mark::Clock => self
                .cx
                .look
                .glyph(Icon::Clock, size, self.cx.look.theme.secondary)
                .boxed(side)
                .into(),
            Mark::Icon(url) => match self.cx.sharp_picture(url, size, true) {
                Some(handle) => Pic::square(handle, side).into(),
                None => Space::new().width(side).height(side).into(),
            },
            Mark::Sticker(url) => {
                let shown = match state.stickers.pictures.get(url) {
                    Some(StickerPicture::Shown(picture)) => Some(picture),
                    _ => None,
                };
                self.cx.shot(
                    Shot::new(shown, Size::new(side, side))
                        .fit(Fit::Contain)
                        .bare(),
                )
            }
        }
    }

    pub(super) fn stickers_view(self, picker: &'a Picker) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(tab) = &picker.stickers else {
            return Space::new().into();
        };
        let state = self.cx.state;
        let field = kit::search(
            &picker.field,
            backcord_iced_kit::i18n::tr("Find the perfect sticker"),
            picker.keyed.is_some(),
            theme,
        );
        let rail = kit::rail(
            tab.grid.sections.iter().map(|section| {
                let mark = self.sticker_mark(&section.mark, 32.0);
                (section.name.as_str(), mark)
            }),
            tab.grid.current(picker.scroll),
            theme,
        );
        let hover = theme.hover;
        // The heading the keys come to: that of the tile they chose.
        let heading = picker.keyed.and_then(|index| tab.grid.section_of(index));
        let rows = tab
            .grid
            .rows(picker.scroll, picker.built, |index, item, _| match item {
                Item::Heading(name) => {
                    let place = tab.headings.get(&index).copied();
                    let section = place.and_then(|place| tab.grid.sections.get(place));
                    let mark = section.map(|section| self.sticker_mark(&section.mark, 16.0));
                    let fold = place.zip(section.map(|section| section.folded));
                    let said = section
                        .filter(|_| place == heading)
                        .map(|section| section.name.as_str());
                    container(kit::heading(self.cx.look, mark, name, fold, said))
                        .padding(iced::Padding::ZERO.left(4))
                        .into()
                }
                Item::Sticker {
                    picture,
                    usable,
                    favorite,
                    ..
                } => {
                    let shown = match state.stickers.pictures.get(picture) {
                        Some(StickerPicture::Shown(picture)) => Some(picture),
                        _ => None,
                    };
                    let mut face = stack![
                        self.cx.shot(
                            Shot::new(shown, Size::new(TILE, TILE))
                                .fit(Fit::Contain)
                                .bare()
                                .comes_after(&("sticker", picture), index)
                        )
                    ];
                    if !usable {
                        // Greyed, as at 40%: the panel's ground over it.
                        let veil = crate::style::faded(theme.raised, 0.6);
                        face = face.push(
                            container(Space::new())
                                .width(TILE)
                                .height(TILE)
                                .style(move |_| crate::style::fill(veil)),
                        );
                        face = face.push(kit::pinned(
                            self.cx.look.glyph(Icon::Lock, 14, theme.text),
                            Alignment::End,
                            Alignment::End,
                            4.0,
                        ));
                    }
                    let tile = button(crate::widgets::come::swell(face, 1.06))
                        .padding(0)
                        .width(TILE)
                        .height(TILE)
                        .on_press_maybe(usable.then_some(Message::Picker(Event::Pick(index))))
                        .style(lit_style(None, hover, 8.0));
                    let mut layers = stack![tile];
                    if picker.keyed == Some(index) {
                        layers = layers.push(kit::ring(8.0, theme));
                    }
                    if picker.pointed() == Some(index) {
                        layers = layers.push(kit::pinned(
                            kit::star(
                                self.cx.look,
                                *favorite,
                                24.0,
                                16,
                                (picker.keyed == Some(index))
                                    .then(|| kit::star_words(*favorite, tab.named(index))),
                                Message::Picker(Event::Star(index)),
                            ),
                            Alignment::End,
                            Alignment::Start,
                            4.0,
                        ));
                    }
                    mouse_area(layers)
                        .on_enter(Message::Picker(Event::Hover(index)))
                        .on_exit(Message::Picker(Event::Left(index)))
                        .into()
                }
            });
        let grid: Element<'a, Message> = if tab.grid.tiles.is_empty() {
            let words = state
                .stickers
                .error
                .as_deref()
                .map(backcord_iced_kit::i18n::t)
                .unwrap_or_else(|| {
                    if state.stickers.query.trim().is_empty() {
                        String::new()
                    } else {
                        backcord_iced_kit::i18n::tr("No stickers match your search.").into()
                    }
                });
            kit::note(words, theme)
        } else {
            kit::grid(rows)
        };
        let pointed = picker
            .pointed()
            .and_then(|index| match &tab.grid.tiles.get(index)?.item {
                // Another server's, where the channel turns them off: why
                // it's locked, in Discord's words.
                Item::Sticker { usable: false, .. } if !state.stickers.external => Some(
                    backcord_iced_kit::i18n::tr(
                        backcord_core::application::Disabled::EXTERNAL_STICKERS,
                    )
                    .into(),
                ),
                Item::Sticker { name, .. } => Some(name.clone()),
                Item::Heading(_) => None,
            });
        // Else the collection on the rail under the pointer.
        let pointed = pointed.or_else(|| {
            let section = tab.grid.sections.get(picker.rail_hover?)?;
            Some(section.name.clone())
        });
        let foot = match pointed {
            Some(name) => kit::foot_words(name, true, theme),
            None => kit::foot_words(
                backcord_iced_kit::i18n::tr("Click a sticker to send it.").into(),
                false,
                theme,
            ),
        };
        column![
            field,
            row![rail, grid].height(Length::Fill),
            kit::foot(foot, 46.0, theme)
        ]
        .height(Length::Fill)
        .into()
    }
}
