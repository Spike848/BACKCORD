//! The emoji tab: the search field; the rail of sections down its left; the
//! grid, in 56 px buttons under each section's heading, of the Discord
//! account's Favorites, its Frequently Used (or for a reaction the emoji it
//! reacts with most), each server's custom emoji (those this account may
//! not use here greyed with a lock), then Unicode's categories; the pointed
//! emoji with its name at the foot. A search lists the matches alone. Every
//! emoji has a star that keeps it among the favourites, as Discord's
//! settings keep them.
//!
//! Only the tiles near the viewport are built, and only their pictures
//! made, each once, at the size it shows (36 px) from the Twemoji font's
//! PNGs; the tab holds them alone, and lets go of them with itself. The
//! custom emoji's pictures are the core's: those within three screens of
//! what shows are asked for, those in sight first, and the rest let go of
//! as the grid scrolls on, so a large account's emoji cost a few screens
//! of memory however far it goes; leaving the tab lets go of them all.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::OnceLock,
    time::Instant,
};

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::Action,
    application::Application,
    application::SettingsPage,
    chat::{CustomEmoji, EmojiSet},
    emoji as names,
};
use iced::{
    Alignment, Element, Length, Rectangle, Size, Task,
    advanced::{graphics::text::cosmic_text, image::Handle},
    widget::{Space, button, column, container, mouse_area, row, stack},
};

use super::{
    Event, Picker, Target, View,
    kit::{self, Grid},
};
use crate::{
    app::Message,
    controls::lit_style,
    ctx::{Cx, Request},
    paint, pictures,
    pictures::Icon,
    widgets::{
        Pic,
        press::{Role, key_row},
    },
};

const CELL: f32 = 56.0;
const GLYPH: u32 = 36;
const HEADING: f32 = 28.0;
/// The grid's padding beside its cells.
const INSET: f32 = 8.0;
/// How many screens either side of what shows the custom emoji's pictures
/// are asked for ahead and kept: a scroll finds them come, and a row
/// further off lets go of its own.
const REACH: f32 = 3.0;

/// The most bytes of Unicode emoji pictures kept while the window is open:
/// some screens of the grid, 5 KB each, and the rail.
const MADE_MOST: usize = 3 << 20;

/// The Unicode emoji pictures made for this window, by emoji and size.
#[derive(Default)]
struct Made {
    pictures: HashMap<(&'static str, u32), (Handle, u64)>,
    bytes: usize,
    /// Counts the pictures' uses, so the one longest unused goes first.
    uses: u64,
    /// When one was last used.
    used: Option<Instant>,
}

impl Made {
    fn rest(&mut self, now: Instant, unused: std::time::Duration) {
        if self
            .used
            .is_some_and(|used| now.saturating_duration_since(used) >= unused)
        {
            *self = Self::default();
        }
    }

    fn get(&mut self, key: (&'static str, u32)) -> Option<Handle> {
        self.uses += 1;
        self.used = Some(Instant::now());
        let (handle, used) = self.pictures.get_mut(&key)?;
        *used = self.uses;
        Some(handle.clone())
    }

    /// Keeps a picture, and lets go of those longest unused past
    /// [`MADE_MOST`], an eighth of it at a time.
    fn keep(&mut self, key: (&'static str, u32), handle: Handle) {
        self.uses += 1;
        self.used = Some(Instant::now());
        self.bytes += weight(&handle);
        if let Some((old, _)) = self.pictures.insert(key, (handle, self.uses)) {
            self.bytes -= weight(&old);
        }
        if self.bytes <= MADE_MOST {
            return;
        }
        let mut oldest: Vec<_> = self
            .pictures
            .iter()
            .map(|(key, (_, used))| (*used, *key))
            .collect();
        oldest.sort_unstable();
        for (_, key) in oldest {
            if self.bytes <= MADE_MOST / 8 * 7 {
                break;
            }
            if let Some((handle, _)) = self.pictures.remove(&key) {
                self.bytes -= weight(&handle);
            }
        }
    }
}

/// The pictures made go once none was used for `unused`: an open picker
/// holds those it shows.
pub fn rest_made(unused: std::time::Duration) {
    if let Ok(mut made) = made().lock() {
        made.rest(Instant::now(), unused);
    }
}

/// The bytes a picture's pixels take.
fn weight(handle: &Handle) -> usize {
    match handle {
        Handle::Rgba { pixels, .. } => pixels.len(),
        Handle::Bytes(_, bytes) => bytes.len(),
        Handle::Path(..) => 0,
    }
}

fn made() -> &'static std::sync::Mutex<Made> {
    static MADE: OnceLock<std::sync::Mutex<Made>> = OnceLock::new();
    MADE.get_or_init(Default::default)
}

/// The bytes of the pictures made, and how many there are.
pub fn made_held() -> (usize, usize) {
    made()
        .lock()
        .map_or((0, 0), |made| (made.bytes, made.pictures.len()))
}

/// The pictures made go: with the window, or as Emoji Packs changes the
/// font they were made from.
pub fn forget_made() {
    if let Ok(mut made) = made().lock() {
        *made = Made::default();
    }
}

/// A category: its rail icon, heading and emoji.
struct Category {
    icon: &'static str,
    name: &'static str,
    emoji: Vec<&'static str>,
}

/// Every category with the emoji Twemoji draws as one picture, in Unicode's
/// order, up to Unicode 15.0; worked out once, the first time a picker
/// opens.
fn catalog(system: &mut cosmic_text::FontSystem) -> &'static [Category] {
    static CATALOG: OnceLock<Vec<Category>> = OnceLock::new();
    if let Some(catalog) = CATALOG.get() {
        return catalog;
    }
    let catalog = emojis::Group::iter()
        .map(|group| {
            let (icon, name) = names::category(group);
            let emoji = emojis::of_group(group)
                .filter(|&emoji| listed(emoji) && draws(system, emoji))
                .map(emojis::Emoji::as_str)
                .collect();
            Category { icon, name, emoji }
        })
        .collect();
    CATALOG.get_or_init(|| catalog)
}

fn shared_catalog() -> &'static [Category] {
    let mut system = iced::advanced::graphics::text::font_system()
        .write()
        .expect("font system");
    catalog(system.raw())
}

/// Whether the grid may list `emoji`: in no skin tone but its default, and
/// not newer than the names BACKCORD has.
fn listed(emoji: &emojis::Emoji) -> bool {
    emoji.unicode_version() <= names::NEWEST
        && matches!(emoji.skin_tone(), None | Some(emojis::SkinTone::Default))
}

/// Whether Twemoji has a picture for each emoji looked up so far: finding
/// out shapes it, so it's done once for each.
fn known() -> std::sync::MutexGuard<'static, HashMap<&'static str, bool>> {
    static KNOWN: std::sync::LazyLock<std::sync::Mutex<HashMap<&'static str, bool>>> =
        std::sync::LazyLock::new(Default::default);
    KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether Twemoji has a picture for `emoji`.
fn draws(system: &mut cosmic_text::FontSystem, emoji: &'static emojis::Emoji) -> bool {
    let key = emoji.as_str();
    let before = known().get(key).copied();
    before.unwrap_or_else(|| {
        let draws = paint::has_emoji(system, key);
        known().insert(key, draws);
        draws
    })
}

/// Whether the client draws this Unicode emoji: one of the catalog's,
/// which has only those Twemoji has a picture for. It looks up that one
/// alone: the first chat shown asks, and all of them together held the
/// window up. The rest follow on a thread.
pub fn drawn(key: &str) -> bool {
    learn_rest_soon();
    let Some(emoji) = emojis::get(key).filter(|&emoji| emoji.as_str() == key && listed(emoji))
    else {
        return false;
    };
    let before = known().get(key).copied();
    before.unwrap_or_else(|| {
        let mut system = iced::advanced::graphics::text::font_system()
            .write()
            .expect("font system");
        draws(system.raw(), emoji)
    })
}

/// How long after the first emoji is asked about the rest are looked up,
/// out of the way of the window's first frames.
const REST_AFTER: std::time::Duration = std::time::Duration::from_secs(3);
/// How many are looked up between two pauses.
const REST_AT_ONCE: usize = 8;

/// Has the emoji nobody asked about yet looked up once, on a thread of its
/// own, so the first picker or suggestion finds them known.
fn learn_rest_soon() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    // The tests look them up themselves.
    if cfg!(test) {
        return;
    }
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("backcord-emoji".into())
            .spawn(|| {
                std::thread::sleep(REST_AFTER);
                learn_rest(|| std::thread::sleep(std::time::Duration::from_millis(2)));
            });
        if let Err(error) = spawned {
            tracing::debug!(%error, "the emoji are looked up as a picker opens");
        }
    });
}

/// Looks up every emoji the grid may list. The font system is held for one
/// at a time, and `pause` lets the window have it in between.
fn learn_rest(pause: impl Fn()) {
    for (at, emoji) in emojis::iter().filter(|&emoji| listed(emoji)).enumerate() {
        if at % REST_AT_ONCE == REST_AT_ONCE - 1 {
            pause();
        }
        let mut system = iced::advanced::graphics::text::font_system()
            .write()
            .expect("font system");
        draws(system.raw(), emoji);
    }
}

/// An emoji the grid shows.
#[derive(Clone, Debug)]
pub enum Face {
    Unicode(&'static str),
    Custom(CustomEmoji),
}

impl Face {
    /// Whether Hide Unusable Expressions and Hidden Emoji, in Plugins,
    /// leave it in the grid.
    fn kept(&self, rules: &crate::chat_extras::PickerRules, usable: bool) -> bool {
        (usable || !rules.hide_unusable)
            && match self {
                Self::Unicode(key) => rules.keeps_unicode(key),
                Self::Custom(emoji) => rules.keeps_custom(&emoji.text, &emoji.id),
            }
    }

    /// Its key: the emoji, or a custom one's `name:id`.
    fn key(&self) -> String {
        match self {
            Self::Unicode(key) => (*key).to_owned(),
            Self::Custom(emoji) => names::custom_key(emoji),
        }
    }
}

/// How well an emoji called `names` answers the search `query`: 0 its whole
/// name, 1 its start, 2 a word's start in it, 3 anywhere.
fn rank<'n>(names: impl Iterator<Item = &'n str>, query: &str) -> u8 {
    names
        .map(|name| {
            if name == query {
                0
            } else if name.starts_with(query) {
                1
            } else if name
                .split(['_', '-', ' '])
                .any(|word| word.starts_with(query))
            {
                2
            } else {
                3
            }
        })
        .min()
        .unwrap_or(3)
}

/// What a section's heading and rail button show.
pub enum Mark {
    Star,
    Clock,
    Face(Face),
    /// A server's icon, by its address.
    Icon(String),
}

pub enum Item {
    Heading(String),
    Cell {
        face: Face,
        usable: bool,
        favorite: bool,
    },
}

/// The tab's layout and the pictures it made.
#[derive(Default)]
pub struct Emoji {
    grid: Grid<Item, Mark>,
    /// The section each heading heads, by the heading's place.
    headings: HashMap<usize, usize>,
    pictures: RefCell<HashMap<(&'static str, u32), Handle>>,
    used: RefCell<HashSet<(&'static str, u32)>>,
    /// The animated custom emoji playing in the grid's cells, which go
    /// with the tab, before the heap is given back.
    players: crate::animated::Players,
    /// The layout and the tiles, from and to, whose custom emoji's
    /// pictures were last asked for and kept.
    reached: Option<(u64, usize, usize)>,
}

impl Emoji {
    /// The emoji whose cells show a lit star, in the grid's order.
    #[cfg(test)]
    pub fn starred(&self) -> Vec<String> {
        self.grid
            .tiles
            .iter()
            .filter_map(|tile| match &tile.item {
                Item::Cell {
                    face,
                    favorite: true,
                    ..
                } => Some(face.key()),
                _ => None,
            })
            .collect()
    }

    /// The sections' names, as their headings and the rail say them.
    #[cfg(test)]
    pub fn section_names(&self) -> Vec<&str> {
        self.grid
            .sections
            .iter()
            .map(|section| section.name.as_str())
            .collect()
    }

    /// The grid's players.
    #[cfg(test)]
    pub fn players(&self) -> &crate::animated::Players {
        &self.players
    }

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

    /// Where an arrow key goes from `from`, and how far the grid scrolls
    /// to show it.
    pub(super) fn step(
        &self,
        from: Option<usize>,
        way: kit::Way,
        scroll: kit::Scroll,
    ) -> (Option<usize>, Option<f32>) {
        let takes = |item: &Item| matches!(item, Item::Cell { .. });
        let to = self.grid.step(from, way, scroll, false, takes);
        (to, to.and_then(|to| self.grid.reveal(to, scroll)))
    }

    /// The tile at `index` as a screen reader says it.
    pub(super) fn named(&self, index: usize) -> Option<String> {
        let Item::Cell { face, usable, .. } = &self.grid.tiles.get(index)?.item else {
            return None;
        };
        let key = face.key();
        let mut words = crate::emojiplus::title(&key).unwrap_or_else(|| names::title(&key));
        if !usable {
            crate::app::focus::after(&mut words, backcord_iced_kit::i18n::tr("Not available"));
        }
        Some(words)
    }

    /// What the tile at `index` is known by in any layout, and where that is
    /// in this one.
    pub(super) fn known(&self, index: usize) -> Option<kit::Known> {
        match &self.grid.tiles.get(index)?.item {
            Item::Cell { face, .. } => Some(self.grid.known(index, face.key())),
            Item::Heading(_) => None,
        }
    }

    pub(super) fn again(&self, known: &kit::Known) -> Option<usize> {
        let is = |item: &Item| matches!(item, Item::Cell { face, .. } if face.key() == known.1);
        self.grid.again(known, is)
    }

    /// Whether the emoji at `index` is a favourite.
    pub(super) fn favorite(&self, index: usize) -> bool {
        let tile = self.grid.tiles.get(index);
        tile.is_some_and(|tile| matches!(tile.item, Item::Cell { favorite: true, .. }))
    }

    /// The servers' icons and first emoji the rail shows, all at once.
    pub fn pictures(&self) -> Vec<String> {
        self.grid
            .sections
            .iter()
            .filter_map(|section| match &section.mark {
                Mark::Icon(url) => Some(url.clone()),
                Mark::Face(Face::Custom(emoji)) => Some(emoji.picture.clone()),
                _ => None,
            })
            .collect()
    }

    /// A Unicode emoji's picture at `size`, made once while it's in sight,
    /// and kept until the window closes ([`made`]), so coming back to the
    /// tab draws none of them again.
    fn picture(&self, key: &'static str, size: u32) -> Option<Handle> {
        self.used.borrow_mut().insert((key, size));
        if let Some(handle) = self.pictures.borrow().get(&(key, size)) {
            return Some(handle.clone());
        }
        if let Some(handle) = made().lock().ok()?.get((key, size)) {
            self.pictures
                .borrow_mut()
                .insert((key, size), handle.clone());
            return Some(handle);
        }
        let canvas = {
            let mut system = iced::advanced::graphics::text::font_system()
                .write()
                .expect("font system");
            paint::emoji(system.raw(), key, size)?
        };
        let handle = pictures::handle(canvas);
        if let Ok(mut made) = made().lock() {
            made.keep((key, size), handle.clone());
        }
        self.pictures
            .borrow_mut()
            .insert((key, size), handle.clone());
        Some(handle)
    }
}

/// What the grid is built from.
struct Lists {
    query: String,
    favorites: Vec<(String, bool)>,
    frequent: Vec<(String, bool)>,
    sets: Vec<EmojiSet>,
}

impl Lists {
    fn signature(&self) -> u64 {
        let mut hasher = std::hash::DefaultHasher::new();
        self.query.hash(&mut hasher);
        self.favorites.hash(&mut hasher);
        self.frequent.hash(&mut hasher);
        for set in &self.sets {
            set.id.hash(&mut hasher);
            (&set.server, &set.icon).hash(&mut hasher);
            for emoji in &set.emoji {
                (&emoji.id, &emoji.text, emoji.usable).hash(&mut hasher);
            }
        }
        hasher.finish()
    }
}

impl Picker {
    /// What the search looks for: the field's text without the colons an
    /// emoji's name is written between.
    fn emoji_query(&self) -> String {
        self.field.text().trim().trim_matches(':').to_lowercase()
    }

    /// The account's favourites and most used, and the servers' emoji, for
    /// the picker's target.
    fn emoji_lists(&self, app: &Application) -> Lists {
        let query = self.emoji_query();
        // Fake Nitro's links can't be a reaction or a call's effect.
        let mut sets = match self.target {
            Target::React(..) | Target::VoiceEffect(_) => app.reaction_emoji_sets(),
            _ => app.emoji_sets(),
        };
        // Twitch Emotes: its emotes in a section of their own, where an
        // emoji is written.
        if matches!(
            self.target,
            Target::Composer | Target::Edit | Target::Bio(_) | Target::AutoStatus(_)
        ) {
            sets.extend(crate::emojiplus::picker_set());
        }
        let by_id: HashMap<&str, &CustomEmoji> = sets
            .iter()
            .flat_map(|set| &set.emoji)
            .map(|emoji| (emoji.id.as_str(), emoji))
            .collect();
        let lists = &app.state.discord_emojis;
        // While searching too: the cells' stars come from them, and one left
        // empty on a favourite would take it out when clicked to add it.
        let mut favorites = names::discord_keys(&lists.favorites, &by_id);
        let mut frequent = if query.is_empty() {
            let used = match self.target {
                Target::React(..) | Target::VoiceEffect(_) => &lists.reactions,
                Target::Composer
                | Target::Edit
                | Target::Status(_)
                | Target::Poll(..)
                | Target::Bio(_)
                | Target::AutoStatus(_)
                | Target::TypingStyle(_)
                | Target::ServerTrait(..)
                | Target::RoleIcon(_)
                | Target::Expression(_)
                | Target::PostReaction(_)
                | Target::ForumTag(..) => &lists.frequent,
            };
            let mut frequent = names::discord_keys(used, &by_id);
            for key in app.frequent_reactions(16) {
                // A custom emoji is locked here as in its server's section;
                // one of a server left has nothing to show.
                let usable = match key.rsplit_once(':') {
                    Some((_, id)) => match by_id.get(id) {
                        Some(emoji) => emoji.usable,
                        None => continue,
                    },
                    None => true,
                };
                if !frequent.iter().any(|(known, _)| *known == key) {
                    frequent.push((key, usable));
                }
            }
            frequent
        } else {
            Vec::new()
        };
        // No custom emoji for a role's icon: theirs are keys of ASCII.
        if matches!(self.target, Target::RoleIcon(_)) {
            sets.clear();
            favorites.retain(|(key, _)| !key.is_ascii());
            frequent.retain(|(key, _)| !key.is_ascii());
        }
        Lists {
            query,
            favorites,
            frequent,
            sets,
        }
    }

    /// Lays the grid out again when what it shows changed.
    pub(super) fn build_emoji(&mut self, cx: &Cx<'_>) {
        let lists = self.emoji_lists(&cx.client.app);
        // Unicode's emoji in the skin tone chosen, where they have tones.
        let skin = cx.layout.prefs.skin_tone;
        let tone = move |key: &'static str| names::toned(key, skin).unwrap_or(key);
        let rules = crate::chat_extras::PickerRules::of(&cx.layout.prefs);
        let folded = &cx.layout.prefs.folded_picker;
        let signature = lists.signature()
            ^ kit::folds(folded).rotate_left(31)
            ^ u64::from(skin).rotate_right(8)
            ^ {
                let mut hasher = std::hash::DefaultHasher::new();
                rules.hash(&mut hasher);
                hasher.finish().rotate_left(17) * u64::from(!rules.none())
            };
        let picker = &mut *self;
        if picker.built == signature {
            return;
        }
        picker.built = signature;
        let width = picker.grid_width();
        let Some(tab) = &mut picker.emoji else {
            return;
        };
        let columns = (((width - 2.0 * INSET) / CELL).floor() as usize).max(1);
        let Lists {
            query,
            favorites,
            frequent,
            sets,
        } = lists;
        let starred: HashSet<&str> = favorites
            .iter()
            .map(|(key, _)| match emojis::get(key) {
                Some(emoji) => tone(emoji.as_str()),
                None => key.as_str(),
            })
            .collect();
        let custom: HashMap<&str, &CustomEmoji> = sets
            .iter()
            .flat_map(|set| &set.emoji)
            .map(|emoji| (emoji.id.as_str(), emoji))
            .collect();
        // A key of the account's lists as the grid shows it.
        let face = |key: &str| match key.rsplit_once(':') {
            Some((_, id)) => custom.get(id).map(|emoji| Face::Custom((*emoji).clone())),
            None => emojis::get(key).map(|emoji| Face::Unicode(tone(emoji.as_str()))),
        };
        let mut grid = Grid::default();
        let mut headings = HashMap::new();
        let mut top = 0.0;
        let mut section = |grid: &mut Grid<Item, Mark>,
                           heading: Option<(String, String, Mark)>,
                           mut cells: Vec<(Face, bool)>| {
            if !rules.none() {
                cells.retain(|(face, usable)| face.kept(&rules, *usable));
            }
            if cells.is_empty() {
                return;
            }
            let start = top;
            if let Some((key, name, mark)) = heading {
                let key = format!("emoji/{key}");
                let shut = folded.contains(&key);
                headings.insert(grid.tiles.len(), grid.sections.len());
                let heading = name.to_uppercase();
                grid.sections.push(kit::Section {
                    top: start,
                    end: start,
                    mark,
                    name,
                    key,
                    folded: shut,
                });
                grid.place(
                    Rectangle::new(iced::Point::new(0.0, top), Size::new(width, HEADING)),
                    Item::Heading(heading),
                );
                top += HEADING;
                if shut {
                    cells.clear();
                }
            }
            for (index, (face, usable)) in cells.into_iter().enumerate() {
                let (column, line) = (index % columns, index / columns);
                let favorite = starred.contains(face.key().as_str());
                grid.place(
                    Rectangle::new(
                        iced::Point::new(INSET + column as f32 * CELL, top + line as f32 * CELL),
                        Size::new(CELL, CELL),
                    ),
                    Item::Cell {
                        face,
                        usable,
                        favorite,
                    },
                );
            }
            top = grid.height;
            if let Some(last) = grid.sections.last_mut()
                && last.top == start
            {
                last.end = top;
            }
        };
        let catalog = shared_catalog();
        if !query.is_empty() {
            let mut found: Vec<(u8, Face, bool)> = sets
                .iter()
                .flat_map(|set| &set.emoji)
                .filter_map(|emoji| {
                    let name = emoji.text.to_lowercase();
                    name.contains(&query).then(|| {
                        let rank = rank(std::iter::once(name.as_str()), &query);
                        (rank, Face::Custom(emoji.clone()), emoji.usable)
                    })
                })
                .collect();
            found.extend(
                catalog
                    .iter()
                    .flat_map(|category| category.emoji.iter().copied())
                    .filter_map(|key| {
                        let emoji = emojis::get(key)?;
                        names::matches(emoji, &query).then(|| {
                            let called = emoji.shortcodes().chain(std::iter::once(emoji.name()));
                            (rank(called, &query), Face::Unicode(tone(key)), true)
                        })
                    }),
            );
            // The best matches first, those locked here after the rest; the
            // servers' before Unicode's, in the grid's order, among equals.
            found.sort_by_key(|(rank, _, usable)| (!usable, *rank));
            let cells = found
                .into_iter()
                .map(|(_, face, usable)| (face, usable))
                .collect();
            section(&mut grid, None, cells);
        } else {
            // Each once: two names of the account's lists can be one emoji in
            // the skin tone chosen.
            let listed = |list: &[(String, bool)]| -> Vec<(Face, bool)> {
                let mut seen = HashSet::new();
                list.iter()
                    .filter_map(|(key, usable)| Some((face(key)?, *usable)))
                    .filter(|(face, _)| seen.insert(face.key()))
                    .collect()
            };
            section(
                &mut grid,
                Some((
                    "favorites".into(),
                    backcord_iced_kit::i18n::tr("Favorites").into(),
                    Mark::Star,
                )),
                listed(&favorites),
            );
            section(
                &mut grid,
                Some((
                    "frequent".into(),
                    backcord_iced_kit::i18n::tr("Frequently Used").into(),
                    Mark::Clock,
                )),
                listed(&frequent),
            );
            for set in &sets {
                let Some(first) = set.emoji.first() else {
                    continue;
                };
                let mark = match &set.icon {
                    Some(url) => Mark::Icon(url.clone()),
                    None => Mark::Face(Face::Custom(first.clone())),
                };
                section(
                    &mut grid,
                    Some((set.id.clone(), set.server.clone(), mark)),
                    set.emoji
                        .iter()
                        .map(|emoji| (Face::Custom(emoji.clone()), emoji.usable))
                        .collect(),
                );
            }
            for category in catalog {
                section(
                    &mut grid,
                    Some((
                        // Folded by its English name, whatever the language.
                        category.name.into(),
                        backcord_iced_kit::i18n::tr(category.name).into(),
                        Mark::Face(Face::Unicode(category.icon)),
                    )),
                    category
                        .emoji
                        .iter()
                        .map(|key| (Face::Unicode(tone(key)), true))
                        .collect(),
                );
            }
        }
        tab.grid = grid;
        tab.headings = headings;
        picker.hover = None;
        picker.keyed = None;
    }

    pub(super) fn emoji_search(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        self.build_emoji(cx);
        let task = self.scroll_grid(0.0);
        self.emoji_reach(cx);
        task
    }

    /// The custom emoji's pictures within [`REACH`] screens of what the
    /// grid shows: those missing are asked for, the nearest first and
    /// those in sight before all, ahead of what was asked for before; the
    /// others the picker had go, with those the rail shows kept. Only when
    /// the tiles within reach changed, so a scroll within a row asks
    /// nothing.
    pub(super) fn emoji_reach(&mut self, cx: &mut Cx<'_>) {
        let (scroll, built) = (self.scroll, self.built);
        let Some(tab) = &mut self.emoji else {
            return;
        };
        let (top, bottom) = (scroll.top, scroll.top + scroll.height);
        let reach = REACH * scroll.height;
        // The tiles go down the grid in their order.
        let tiles = &tab.grid.tiles;
        let from = tiles.partition_point(|tile| tile.at.y + tile.at.height < top - reach);
        let to = tiles.partition_point(|tile| tile.at.y <= bottom + reach);
        if tab.reached == Some((built, from, to)) {
            return;
        }
        tab.reached = Some((built, from, to));
        let mut near: Vec<(f32, &str)> = tiles[from..to.max(from)]
            .iter()
            .filter_map(|tile| match &tile.item {
                Item::Cell {
                    face: Face::Custom(emoji),
                    ..
                } => {
                    let away = (top - tile.at.y - tile.at.height)
                        .max(tile.at.y - bottom)
                        .max(0.0);
                    Some((away, emoji.picture.as_str()))
                }
                _ => None,
            })
            .collect();
        // Stable, so those in sight keep the grid's order.
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let pictures = &cx.state().pictures;
        let missing: Vec<String> = near
            .iter()
            .filter(|(_, url)| !url.is_empty() && !pictures.contains_key(*url))
            .map(|(_, url)| (*url).to_owned())
            .collect();
        let mut keep: Vec<String> = near.into_iter().map(|(_, url)| url.to_owned()).collect();
        keep.extend(tab.pictures());
        cx.request(Request::KeepEmoji {
            near: keep,
            first: missing,
        });
    }

    fn emoji_cell(&self, index: usize) -> Option<(&Face, bool)> {
        let tab = self.emoji.as_ref()?;
        match &tab.grid.tiles.get(index)?.item {
            Item::Cell { face, usable, .. } => Some((face, *usable)),
            Item::Heading(_) => None,
        }
    }

    pub(super) fn emoji_pick(&self, index: usize, cx: &mut Cx<'_>) -> Task<Message> {
        match self.emoji_cell(index) {
            Some((face, true)) => {
                let key = face.key();
                self.place_emoji(key, cx)
            }
            _ => Task::none(),
        }
    }

    /// Enter picks the first match.
    pub(super) fn emoji_first(&self, cx: &mut Cx<'_>) -> Task<Message> {
        let searching = !self.emoji_query().is_empty();
        let first = Some(self).and_then(|picker| {
            picker
                .emoji
                .as_ref()?
                .grid
                .tiles
                .iter()
                .position(|tile| matches!(tile.item, Item::Cell { usable: true, .. }))
        });
        match first {
            Some(first) if searching => self.emoji_pick(first, cx),
            _ => Task::none(),
        }
    }

    /// The star keeps the emoji among the Discord account's favourites, or
    /// lets it go.
    pub(super) fn emoji_star(&self, index: usize, cx: &mut Cx<'_>) {
        let Some(name) = self
            .emoji_cell(index)
            .map(|(face, _)| face.key())
            // Twitch Emotes: an emote isn't Discord's to keep.
            .filter(|key| crate::emojiplus::written(key).is_none())
            .and_then(|key| names::discord_name(&key))
        else {
            return;
        };
        cx.dispatch(Action::FavoriteEmoji(name));
    }
}

/// The hand the skin tone button shows, as Discord's.
const TONE_HAND: &str = "✋";
/// The tones by their number, as they're said.
const TONE_NAMES: [&str; 6] = [
    "Default skin tone",
    "Light skin tone",
    "Medium-light skin tone",
    "Medium skin tone",
    "Medium-dark skin tone",
    "Dark skin tone",
];

impl<'a> View<'a> {
    /// Discord's skin tone button beside the search: the hand in the tone
    /// chosen, and while open each tone's, the chosen one first. To the keys
    /// the open ones are a list's, which Up and Down go through too.
    fn tones_view(&self, tab: &Emoji, open: bool) -> Element<'a, Message> {
        use backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let chosen = self.cx.layout.prefs.skin_tone.min(5);
        let tip = tr("Select emoji skin tone");
        let hand = |tone: u8| -> Element<'a, Message> {
            let key = names::toned(TONE_HAND, tone).unwrap_or(TONE_HAND);
            let pressed = if open {
                Event::Tone(tone)
            } else {
                Event::Tones
            };
            let (words, role) = if open {
                let chosen = tone == chosen;
                (tr(TONE_NAMES[usize::from(tone)]), Role::Option { chosen })
            } else {
                (tip, Role::Button)
            };
            key_row(
                words,
                role,
                theme.text,
                Some(Message::Picker(pressed.clone())),
                button(self.face_view(tab, &Face::Unicode(key), 32.0, 24, 1.0))
                    .padding(0)
                    .on_press(Message::Picker(pressed))
                    .style(lit_style(None, theme.wash(0.12), 6.0)),
            )
        };
        let tones: Vec<Element<'a, Message>> = if open {
            std::iter::once(chosen)
                .chain((0..=5).filter(|tone| *tone != chosen))
                .map(hand)
                .collect()
        } else {
            vec![hand(chosen)]
        };
        let tones = iced::widget::tooltip(
            row(tones).spacing(2),
            backcord_iced_kit::controls::tip(theme, tip),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6);
        container(tones)
            .padding(iced::Padding::ZERO.right(10).top(4))
            .into()
    }

    /// Discord's Super Reaction toggle beside the search, for a reaction: lit
    /// while on. Without Nitro it's greyed and its tooltip offers Nitro.
    fn super_view(&self, on: bool) -> Element<'a, Message> {
        use backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let nitro = self.cx.app.discord_nitro();
        // No Nitro Upsell: without Nitro there's no toggle to offer it.
        if !nitro && backcord_core::tweaks::Tweak::NoNitroUpsell.on() {
            return iced::widget::Space::new().into();
        }
        let on = on && nitro;
        let tint = if on { theme.accent } else { theme.secondary };
        let glyph = self.cx.look.glyph(Icon::Gem, 20, tint);
        let pressed = nitro.then_some(Message::Picker(Event::SuperReactions));
        let toggle = button(container(glyph).center(32.0))
            .padding(0)
            .on_press_maybe(pressed.clone())
            .style(lit_style(
                on.then_some(theme.accent_soft),
                theme.wash(0.12),
                6.0,
            ));
        let toggle = key_row(
            tr("Super Reactions"),
            Role::Switch(on),
            theme.text,
            pressed,
            toggle,
        );
        let tip = if !nitro {
            tr("Want to start the hype train? Get Nitro to add a Super Reaction.")
        } else if on {
            tr("Super Reactions enabled")
        } else {
            tr("Enable Super Reactions")
        };
        let toggle = iced::widget::tooltip(
            toggle,
            backcord_iced_kit::controls::tip(theme, tip),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6);
        container(toggle)
            .padding(iced::Padding::ZERO.right(4).top(4))
            .into()
    }

    /// An emoji as the grid, rail or foot draws it, `size` across.
    fn face_view(
        &self,
        tab: &Emoji,
        face: &Face,
        side: f32,
        size: u32,
        opacity: f32,
    ) -> Element<'a, Message> {
        let handle = match face {
            Face::Unicode(key) => tab.picture(key, size),
            Face::Custom(emoji) => self.cx.sharp_picture(&emoji.picture, size, false),
        };
        match handle {
            Some(handle) => Pic::square(handle, size as f32)
                .opacity(opacity)
                .boxed(side)
                .into(),
            None => Space::new().width(side).height(side).into(),
        }
    }

    /// The pointed emoji at the foot, an animated custom one playing as
    /// it does in its cell.
    fn foot_face(&self, tab: &'a Emoji, face: &Face) -> Element<'a, Message> {
        if let Face::Custom(emoji) = face
            && let Some(playing) = self.cx.playing_emoji(&emoji.picture, 26, &tab.players)
        {
            return container(playing).center(30.0).into();
        }
        self.face_view(tab, face, 30.0, 26, 1.0)
    }

    fn section_mark(self, tab: &Emoji, mark: &Mark, side: f32, size: u32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        match mark {
            Mark::Star => self
                .cx
                .look
                .glyph(
                    Icon::StarFilled,
                    size,
                    crate::style::seen(theme, crate::style::CROWN),
                )
                .boxed(side)
                .into(),
            Mark::Clock => self
                .cx
                .look
                .glyph(Icon::Clock, size, theme.secondary)
                .boxed(side)
                .into(),
            Mark::Face(face) => self.face_view(tab, face, side, size, 1.0),
            Mark::Icon(url) => match self.cx.sharp_picture(url, size, true) {
                Some(handle) => Pic::square(handle, size as f32).boxed(side).into(),
                None => Space::new().width(side).height(side).into(),
            },
        }
    }

    /// Why a custom emoji is locked here, for the foot: what `usable` goes
    /// by. None with No Nitro Upsell on, where it's Nitro.
    fn why_locked(self, face: &Face) -> Option<&'static str> {
        use backcord_iced_kit::i18n::tr;
        let Face::Custom(emoji) = face else {
            return None;
        };
        if self.cx.app.discord_nitro() {
            return Some(tr("This channel doesn't allow other servers' emoji."));
        }
        (!backcord_core::tweaks::Tweak::NoNitroUpsell.on()).then(|| {
            if emoji.animated {
                tr("Animated emoji need Nitro.")
            } else {
                tr("Other servers' emoji need Nitro.")
            }
        })
    }

    pub(super) fn emoji_view(self, picker: &'a Picker) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let Some(tab) = &picker.emoji else {
            return Space::new().into();
        };
        tab.used.borrow_mut().clear();
        tab.players.begin();
        let field = kit::search(
            &picker.field,
            backcord_iced_kit::i18n::tr("Find an emoji"),
            picker.keyed.is_some(),
            theme,
        );
        let searching = !picker.emoji_query().is_empty();
        let rail = kit::rail(
            tab.grid.sections.iter().map(|section| {
                let mark = self.section_mark(tab, &section.mark, 36.0, 32);
                (section.name.as_str(), mark)
            }),
            (!searching)
                .then(|| tab.grid.current(picker.scroll))
                .flatten(),
            theme,
        );
        let wash = theme.wash(0.12);
        // The heading the keys come to: that of the tile they chose.
        let heading = picker.keyed.and_then(|index| tab.grid.section_of(index));
        let rows = tab
            .grid
            .rows(picker.scroll, picker.built, |index, item, _| match item {
                Item::Heading(name) => {
                    let place = tab.headings.get(&index).copied();
                    let section = place.and_then(|place| tab.grid.sections.get(place));
                    let mark =
                        section.map(|section| self.section_mark(tab, &section.mark, 16.0, 16));
                    let fold = place.zip(section.map(|section| section.folded));
                    let said = section
                        .filter(|_| place == heading)
                        .map(|section| section.name.as_str());
                    kit::heading(self.cx.look, mark, name, fold, said)
                }
                Item::Cell {
                    face,
                    usable,
                    favorite,
                } => {
                    let fade = if *usable { 1.0 } else { 0.4 };
                    // An animated custom emoji plays in its cell, greyed
                    // or not, and at the foot; the rail shows its still.
                    let playing = match face {
                        Face::Custom(emoji) => {
                            self.cx.playing_emoji(&emoji.picture, GLYPH, &tab.players)
                        }
                        Face::Unicode(_) => None,
                    };
                    let shown = match playing {
                        Some(playing) => container(playing.opacity(fade)).center(CELL).into(),
                        None => self.face_view(tab, face, CELL, GLYPH, fade),
                    };
                    // A custom one fades in over its blank cell once loaded.
                    let shown = match face {
                        Face::Custom(emoji)
                            if self.cx.state.pictures.contains_key(&emoji.picture) =>
                        {
                            crate::widgets::come::reveal(
                                shown,
                                crate::widgets::motion::key(&("emoji", &emoji.picture)),
                                std::time::Duration::ZERO,
                                crate::widgets::come::Under::default(),
                            )
                        }
                        _ => shown,
                    };
                    let mut face_shown = stack![shown];
                    if !usable {
                        face_shown = face_shown.push(kit::pinned(
                            self.cx.look.glyph(Icon::Lock, 14, theme.text),
                            Alignment::End,
                            Alignment::End,
                            4.0,
                        ));
                    }
                    let cell = button(crate::widgets::come::swell(face_shown, 1.12))
                        .padding(0)
                        .width(CELL)
                        .height(CELL)
                        .on_press_maybe(usable.then_some(Message::Picker(Event::Pick(index))))
                        .style(lit_style(None, wash, 6.0));
                    let mut layers = stack![cell];
                    if picker.keyed == Some(index) {
                        layers = layers.push(kit::ring(6.0, theme));
                    }
                    if *favorite || picker.pointed() == Some(index) {
                        layers = layers.push(kit::pinned(
                            kit::star(
                                self.cx.look,
                                *favorite,
                                18.0,
                                12,
                                (picker.keyed == Some(index))
                                    .then(|| kit::star_words(*favorite, tab.named(index))),
                                Message::Picker(Event::Star(index)),
                            ),
                            Alignment::End,
                            Alignment::Start,
                            0.0,
                        ));
                    }
                    mouse_area(layers)
                        .on_enter(Message::Picker(Event::Hover(index)))
                        .on_exit(Message::Picker(Event::Left(index)))
                        .into()
                }
            });
        let grid: Element<'a, Message> = if tab.grid.tiles.is_empty() {
            kit::note(
                backcord_iced_kit::i18n::t(format!(
                    "No emoji match \"{}\".",
                    picker.field.text().trim()
                )),
                theme,
            )
        } else {
            kit::grid(rows)
        };
        // The pointed emoji, larger, with its name.
        let pointed = picker
            .pointed()
            .and_then(|index| match &tab.grid.tiles.get(index)?.item {
                Item::Cell { face, usable, .. } => Some((face, *usable)),
                Item::Heading(_) => None,
            });
        // Else the rail's section under the pointer, by its mark and name.
        let section = picker
            .rail_hover
            .and_then(|index| tab.grid.sections.get(index));
        let foot: Element<'a, Message> = match (pointed, section) {
            (Some((face, usable)), _) => {
                let mut words = column![kit::foot_words(
                    crate::emojiplus::title(&face.key())
                        .unwrap_or_else(|| names::title(&face.key())),
                    true,
                    theme
                )];
                if !usable && let Some(why) = self.why_locked(face) {
                    words = words.push(
                        crate::elide::elide(why.to_owned())
                            .size(12)
                            .color(theme.muted),
                    );
                }
                row![self.foot_face(tab, face), words]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into()
            }
            (None, Some(section)) => row![
                self.section_mark(tab, &section.mark, 30.0, 26),
                kit::foot_words(section.name.clone(), true, theme)
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .into(),
            (None, None) => kit::foot_words(
                match picker.target {
                    Target::Composer | Target::Edit => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for your message.")
                    }
                    Target::React(..) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji to react with.")
                    }
                    Target::VoiceEffect(_) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji to send in the call.")
                    }
                    Target::Status(_) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for your status.")
                    }
                    Target::Bio(_) => backcord_iced_kit::i18n::tr("Pick an emoji for your bio."),
                    Target::AutoStatus(_) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for the channel's status.")
                    }
                    Target::TypingStyle(_) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for your typing indicator.")
                    }
                    // Community's pages pick theirs from the same place.
                    Target::ServerTrait(..) => {
                        let settings = self.cx.state.server_settings.as_ref();
                        match settings.and_then(|core| core.page.as_ref()) {
                            Some(SettingsPage::WelcomeScreen(_)) => {
                                backcord_iced_kit::i18n::tr("Pick an emoji for the channel.")
                            }
                            Some(SettingsPage::Onboarding(_)) => {
                                backcord_iced_kit::i18n::tr("Pick an emoji for the answer.")
                            }
                            _ => backcord_iced_kit::i18n::tr("Pick an emoji for the trait."),
                        }
                    }
                    Target::RoleIcon(_) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for the role's icon.")
                    }
                    Target::Expression(_) => backcord_iced_kit::i18n::tr("Pick a related emoji."),
                    Target::PostReaction(_) => {
                        backcord_iced_kit::i18n::tr("Pick the emoji posts offer to react with.")
                    }
                    Target::ForumTag(..) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for the tag.")
                    }
                    Target::Poll(..) => {
                        backcord_iced_kit::i18n::tr("Pick an emoji for your message.")
                    }
                }
                .into(),
                false,
                theme,
            ),
        };
        let mut field = row![field].align_y(Alignment::Center);
        if matches!(picker.target, Target::React(..)) {
            field = field.push(self.super_view(picker.super_react));
        }
        let field = field.push(self.tones_view(tab, picker.tones));
        let view = column![
            field,
            row![rail, grid].height(Length::Fill),
            kit::foot(foot, 48.0, theme)
        ]
        .height(Length::Fill);
        // Pictures of tiles no longer built go, and their players.
        tab.players.end();
        let used = tab.used.borrow();
        tab.pictures
            .borrow_mut()
            .retain(|key, _| used.contains(key));
        view.into()
    }
}

#[cfg(test)]
mod tests {
    use super::{Handle, MADE_MOST, Made, made, rank};

    /// They were bounded by their number alone, whatever their size, and
    /// past it every new one was drawn again each time.
    #[test]
    fn the_emoji_pictures_made_stay_within_their_bytes() {
        let picture = || Handle::from_rgba(256, 256, vec![0; 256 * 256 * 4]);
        let mut kept = Made::default();
        let keys: &[&'static str] = &["a", "b", "c", "d"];
        for size in 0..8 {
            for key in keys {
                kept.keep((key, size), picture());
                // One in use all along stays.
                assert!(kept.get(("a", 0)).is_some());
                assert!(kept.bytes <= MADE_MOST);
            }
        }
        assert!(kept.get(("d", 7)).is_some(), "the newest");
        assert!(kept.get(("b", 0)).is_none(), "the longest unused");
        assert_eq!(kept.bytes, kept.pictures.len() * 256 * 256 * 4);
        // The same again takes no more.
        let before = kept.bytes;
        kept.keep(("a", 0), picture());
        assert_eq!(kept.bytes, before);
    }

    #[test]
    fn the_pictures_made_go_an_hour_after_the_last_use() {
        const HOUR: std::time::Duration = std::time::Duration::from_secs(60 * 60);
        let mut kept = Made::default();
        kept.keep(("a", 0), Handle::from_rgba(1, 1, vec![0; 4]));
        let used = kept.used.expect("just used");
        kept.rest(used + HOUR - std::time::Duration::from_secs(60), HOUR);
        assert_eq!(kept.bytes, 4, "not an hour yet");
        kept.rest(used + HOUR, HOUR);
        assert!(kept.pictures.is_empty() && kept.bytes == 0);
        assert_eq!(kept.used, None);
    }

    /// They stayed for the session, in the tray too, where nobody sees them.
    #[test]
    fn closing_the_window_lets_go_of_the_emoji_pictures_made() {
        // No emoji of that name or size, so no test beside this one makes it.
        let key = ("the closed window's", 1);
        let (mut app, _folder) = crate::tests::preview();
        app.shell.window = Some(iced::window::Id::unique());
        let picture = Handle::from_rgba(1, 1, vec![0; 4]);
        made().lock().unwrap().keep(key, picture);
        let _ = app.close_window();
        assert!(made().lock().unwrap().get(key).is_none());
    }

    /// The first emoji of the first chat had all of them looked up at once,
    /// on the window's thread.
    #[test]
    fn an_emoji_looked_up_alone_is_drawn_as_the_grid_has_it() {
        use super::{drawn, emojis, known, learn_rest, listed, shared_catalog};
        crate::tests::install_fonts();
        assert!(drawn("😀"));
        assert!(!drawn("not an emoji"));
        assert!(!drawn("👋🏽"), "the grid has the default tone alone");
        assert!(!drawn("\u{2764}"), "not written whole");
        learn_rest(|| ());
        let grid: std::collections::HashSet<&str> = shared_catalog()
            .iter()
            .flat_map(|category| category.emoji.iter().copied())
            .collect();
        for emoji in emojis::iter() {
            let key = emoji.as_str();
            assert_eq!(drawn(key), grid.contains(key), "{key}");
            assert_eq!(known().contains_key(key), listed(emoji), "{key}");
        }
    }

    #[test]
    fn a_search_puts_the_closest_names_first() {
        let rank = |names: &[&str]| rank(names.iter().copied(), "fire");
        assert_eq!(rank(&["fire"]), 0);
        assert_eq!(rank(&["fire_engine", "fire engine"]), 1);
        assert_eq!(rank(&["heart_on_fire"]), 2);
        assert_eq!(rank(&["campfire"]), 3);
        assert_eq!(rank(&["flame", "fire"]), 0, "by its best name");
    }
}
