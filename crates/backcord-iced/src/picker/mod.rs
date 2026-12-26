//! The expression picker: from the composer in a Discord room, a panel of
//! three tabs over the composer (GIFs, Emoji, Stickers, 498 by 486, each
//! grid under the tabs); from the composer elsewhere, the edit or a
//! message's Add Reaction, the emoji alone at its reaction popup's size
//! (408 by 432). The tabs are built from one kit ([`kit`]): the search
//! field, the rail, the grid of tiles of which only those near the viewport
//! are built, the stars and the foot.
//!
//! Each tab holds what it laid out while it shows; another tab showing, or
//! the picker closing, lets go of it and of the pictures it made. The GIFs
//! and stickers are the core's (`application/gifs.rs`,
//! `application/stickers.rs`), which keeps the pictures of the tiles in
//! sight alone, as it's told them.

mod emoji;
mod gifs;
pub mod kit;
mod stickers;

use std::time::{Duration, Instant};

use backcord_core::application::Action;
pub use emoji::{drawn, forget_made, made_held};
use iced::{
    Color, Element, Length, Padding, Point, Size, Task,
    widget::{column, container, operation, scrollable::AbsoluteOffset, scrollable::Viewport},
};

use crate::{
    app::{App, Message},
    composer::Writing,
    ctx::{Ctx, Cx, Focus, Request, Screen, cx},
    field::{self, Draft},
    slot::{Closes, Why},
    widgets::press,
};
use kit::{FIELD, GRID, Scroll};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Composer,
    /// The message being edited in its row.
    Edit,
    /// A reaction to the message with this item, the menu's place.
    React(String, Point),
    /// The custom status's emoji, beside where its button was pressed.
    Status(Point),
    /// A poll's answer's emoji, by its place, likewise.
    Poll(usize, Point),
    /// The bio being written in the profile editor, beside its emoji
    /// button.
    Bio(Point),
    /// Auto Voice Status's status, in its dialog, beside its emoji button.
    AutoStatus(Point),
    /// An emoji for everyone in the call, beside the call's button for it.
    VoiceEffect(Point),
    /// One of the custom typing indicator's emojis, in its window in the
    /// profile editor, beside its emoji button.
    TypingStyle(Point),
    /// The emoji of a trait in a server's Server Profile, by its place,
    /// beside its emoji button.
    ServerTrait(usize, Point),
    /// The icon of the role open in a server's settings, beside Choose
    /// Emoji: Unicode's emoji alone, as Discord takes for one.
    RoleIcon(Point),
    /// The related emoji of a server's sticker or sound, in its form in
    /// the server's settings, beside its button.
    Expression(Point),
    /// A forum's: its default reaction, in its channel settings, and the
    /// emoji of one of its tags in Edit Tags, by its place, beside the
    /// button.
    PostReaction(Point),
    ForumTag(usize, Point),
}

/// The expression picker's tabs, as Discord orders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Gifs,
    Emoji,
    Stickers,
}

#[derive(Clone, Debug)]
pub enum Event {
    Field(field::Event),
    Scrolled(Viewport),
    /// An arrow key the search left to the grid.
    Step(kit::Way),
    /// The pointer came onto a tile, by its place, or left it.
    Hover(usize),
    Left(usize),
    Pick(usize),
    /// A tile's star.
    Star(usize),
    /// A section on the rail, by its place.
    Jump(usize),
    /// A section's heading, by its place: folds it shut, or opens it.
    Fold(usize),
    /// The pointer came onto a section on the rail, or left it.
    RailHover(usize),
    RailLeft(usize),
    /// A press in the picker that nothing in it took.
    Pressed,
    Tab(Tab),
    /// The GIFs' Back, to their home.
    Back,
    /// A trending or suggested term, searched for.
    Term(String),
    /// A press outside it.
    Close,
    /// The search a pause in typing GIFs' search lets go, by its count.
    SearchDue(u64),
    /// Its left edge dragged this far since the press, let go, and double
    /// clicked back to its own width.
    Widen(f32),
    Widened,
    ResetWidth,
    /// The skin tone button, opening its tones or closing them, and a tone
    /// chosen, 0 none to 5 dark.
    Tones,
    Tone(u8),
    /// The Super Reaction toggle beside the search, for a reaction.
    SuperReactions,
    /// GIF Collections: a collection shown in Favorites (none for all), a
    /// new one named as the search field reads, one deleted, and a tile's
    /// GIF put in the collection last chosen or taken out of the one shown.
    Collection(Option<usize>),
    NewCollection,
    DeleteCollection(usize),
    Collect(usize),
}

/// The expression picker's own width, and its height, as Discord's; its
/// left edge drags it wider.
pub const WIDTH: f32 = 498.0;
const HEIGHT: f32 = 486.0;
/// How long after an arrow key a tile coming under the pointer is the
/// grid's scrolling, not the pointer's doing.
const KEYS_HOLD: Duration = Duration::from_millis(400);

pub struct Picker {
    pub target: Target,
    pub tab: Tab,
    /// The composer's picker in a Discord room: the three tabs.
    pub tabs: bool,
    pub field: Draft,
    pub scroll: Scroll,
    /// The tile the pointer is on, by its place.
    pub hover: Option<usize>,
    /// The tile the arrow keys chose, which Enter picks, and when they did:
    /// tiles that scroll under a resting pointer then don't take it back.
    keyed: Option<usize>,
    keyed_at: Option<Instant>,
    /// The rail's section the pointer is on, which the foot names.
    rail_hover: Option<usize>,
    emoji: Option<emoji::Emoji>,
    gifs: Option<gifs::Gifs>,
    stickers: Option<stickers::Stickers>,
    /// What the layout was built for, so one built again for the same is
    /// skipped.
    built: u64,
    /// The searches typed into the GIFs' field, the last of which goes once
    /// typing pauses.
    typed: u64,
    /// The expression picker's width, and what it was as its edge was
    /// pressed, while it's dragged.
    width: f32,
    widen_from: Option<f32>,
    /// The emoji's skin tones, open beside the search.
    tones: bool,
    /// A reaction picked goes as a super reaction (Nitro).
    super_react: bool,
}

impl Picker {
    /// The panel's size: the expression picker's, or the reaction popup's.
    pub fn size(&self) -> Size {
        if self.tabs {
            Size::new(self.width, HEIGHT)
        } else {
            Size::new(408.0, 432.0)
        }
    }

    /// [`Self::size`] in a window `tall`, whose edges it stays inside.
    pub fn fitted(&self, tall: f32) -> Size {
        let size = self.size();
        Size::new(size.width, size.height.min((tall - 16.0).max(200.0)))
    }

    /// The tab's own grid's width, beside its rail.
    fn grid_width(&self) -> f32 {
        match self.tab {
            Tab::Gifs => self.size().width,
            Tab::Emoji | Tab::Stickers => self.size().width - kit::RAIL,
        }
    }

    /// A tab shows, its field saying the core's search: the GIFs' and the
    /// stickers' are kept while the picker is shut, as Discord's are.
    fn show(&mut self, tab: Tab, query: &str) {
        self.tab = tab;
        // A search still waiting was the other tab's.
        self.typed += 1;
        self.field.reset(query);
        self.scroll = Scroll::default();
        self.hover = None;
        self.keyed = None;
        self.rail_hover = None;
        self.built = 0;
        self.emoji = (tab == Tab::Emoji).then(emoji::Emoji::default);
        self.gifs = (tab == Tab::Gifs).then(gifs::Gifs::default);
        self.stickers = (tab == Tab::Stickers).then(stickers::Stickers::default);
    }
}

impl Picker {
    /// The emoji tab, while it shows.
    #[cfg(test)]
    pub fn emoji_tab(&self) -> Option<&emoji::Emoji> {
        self.emoji.as_ref()
    }

    /// A picker for `target` on `tab`, `width` wide if it has the tabs;
    /// the core opens what the tab shows.
    fn open(target: Target, tab: Tab, tabs: bool, width: f32, cx: &mut Cx<'_>) -> Self {
        let mut picker = Picker {
            target,
            tab,
            tabs,
            field: Draft::default(),
            scroll: Scroll::default(),
            hover: None,
            keyed: None,
            keyed_at: None,
            rail_hover: None,
            emoji: None,
            gifs: None,
            stickers: None,
            built: 0,
            typed: 0,
            width,
            widen_from: None,
            tones: false,
            super_react: false,
        };
        let query = open_tab(tab, cx);
        picker.show(tab, &query);
        picker
    }

    fn switch_tab(&mut self, tab: Tab, cx: &mut Cx<'_>) -> Task<Message> {
        let old = self.tab;
        if old == tab {
            return Task::none();
        }
        close_tab(old, cx);
        let query = open_tab(tab, cx);
        self.show(tab, &query);
        crate::control_file::trim();
        cx.touch();
        let top = self.scroll_grid(0.0);
        // A tab pressed with a key keeps the keys.
        if press::held().is_some() {
            return top;
        }
        Task::batch([top, operation::focus(FIELD)])
    }

    /// Asks the root to close the picker.
    fn ask_close(&self, cx: &mut Cx<'_>) -> Task<Message> {
        cx.request(Request::Close(Screen::Picker));
        Task::none()
    }

    fn scroll_grid(&mut self, top: f32) -> Task<Message> {
        self.scroll.top = top;
        operation::scroll_to(
            GRID,
            AbsoluteOffset {
                x: None,
                y: Some(top),
            },
        )
    }

    /// The tab's layout follows the core, and the pictures in sight are
    /// asked for; called as the window syncs.
    pub fn sync(&mut self, cx: &mut Cx<'_>) {
        let built = self.built;
        let chosen = self.keyed.and_then(|index| self.known(index));
        match self.tab {
            Tab::Emoji => {
                self.build_emoji(cx);
                self.emoji_reach(cx);
            }
            Tab::Gifs => {
                self.build_gifs(cx);
                self.ask_gifs(cx);
            }
            Tab::Stickers => {
                self.build_stickers(cx);
                self.ask_stickers(cx);
            }
        }
        // Laid out anew, as its star does, the tile the arrows chose is
        // found where it is now.
        if self.built != built
            && let Some(chosen) = chosen
        {
            self.keyed = self.again(&chosen);
        }
    }

    /// What the tile at `index` is known by in any layout; none for one
    /// that's only the way to others.
    fn known(&self, index: usize) -> Option<kit::Known> {
        match self.tab {
            Tab::Emoji => self.emoji.as_ref()?.known(index),
            Tab::Gifs => self.gifs.as_ref()?.known(index),
            Tab::Stickers => self.stickers.as_ref()?.known(index),
        }
    }

    /// Where the tile `known` is in the layout now.
    fn again(&self, known: &kit::Known) -> Option<usize> {
        match self.tab {
            Tab::Emoji => self.emoji.as_ref()?.again(known),
            Tab::Gifs => self.gifs.as_ref()?.again(known),
            Tab::Stickers => self.stickers.as_ref()?.again(known),
        }
    }

    /// The tile at `index` as a screen reader says it.
    fn named(&self, index: usize) -> Option<String> {
        match self.tab {
            Tab::Emoji => self.emoji.as_ref()?.named(index),
            Tab::Gifs => self.gifs.as_ref()?.named(index),
            Tab::Stickers => self.stickers.as_ref()?.named(index),
        }
    }

    /// The pictures the picker's rail draws from the app's own: servers'
    /// icons and their first emoji. The emoji grid asks for its own
    /// (`emoji_reach`).
    pub fn pictures(&self) -> Vec<String> {
        match (&self.emoji, &self.stickers) {
            (Some(emoji), _) => emoji.pictures(),
            (_, Some(stickers)) => stickers.icons(),
            _ => Vec::new(),
        }
    }

    /// What's done in the picker; its edge dragged is the root's, which
    /// knows the room it has (`picker::picker_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let tab = self.tab;
        // A click anywhere in the picker leaves the keys with its search,
        // so typing goes on searching; a pick that closes it gives them
        // back after. Pressed with a key, a section of the rail keeps them;
        // what goes with its press, or with the grid laid out anew, gives
        // them to the search, as the arrows do that go on to the tiles.
        let by_key = press::held().is_some();
        let to_search = match event {
            Event::Pick(_)
            | Event::Star(_)
            | Event::Fold(_)
            | Event::Back
            | Event::Term(_)
            | Event::Pressed => true,
            Event::Jump(_) => !by_key,
            Event::Step(_) | Event::Collect(_) => by_key,
            _ => false,
        };
        if to_search {
            cx.request(Request::Focus(Focus::Id(FIELD)));
        }
        match event {
            Event::Tab(tab) => self.switch_tab(tab, cx),
            Event::Tones => {
                self.tones = !self.tones;
                Task::none()
            }
            Event::SuperReactions => {
                self.super_react = !self.super_react;
                Task::none()
            }
            Event::Tone(tone) => {
                self.tones = false;
                let tone = tone.min(5);
                cx.layout.prefs.skin_tone = tone;
                cx.keep("skin_tone", tone);
                self.build_emoji(cx);
                Task::none()
            }
            Event::Scrolled(viewport) => {
                self.scroll = Scroll {
                    top: viewport.absolute_offset().y,
                    height: viewport.bounds().height,
                };
                match tab {
                    Tab::Gifs => self.ask_gifs(cx),
                    Tab::Stickers => self.ask_stickers(cx),
                    Tab::Emoji => self.emoji_reach(cx),
                }
                Task::none()
            }
            // From one of its controls any arrow goes to the first tile in
            // view while none is chosen.
            Event::Step(_) if by_key && self.keyed.is_none() => self.step(kit::Way::Down, cx),
            Event::Step(way) => self.step(way, cx),
            Event::Hover(index) => {
                self.hover = Some(index);
                // Nor while the keys are on its star or its heading, which
                // Tab may have scrolled to.
                if !by_key && self.keyed_at.is_none_or(|at| at.elapsed() > KEYS_HOLD) {
                    self.keyed = None;
                }
                Task::none()
            }
            Event::Left(index) => {
                if self.hover == Some(index) {
                    self.hover = None;
                }
                Task::none()
            }
            Event::Jump(index) => {
                // The sticker picker's foot names the collection again only
                // once the pointer comes back onto it.
                if tab == Tab::Stickers {
                    self.rail_hover = None;
                }
                self.jump(index, cx)
            }
            Event::Fold(index) => self.fold(index, cx),
            Event::RailHover(index) => {
                self.rail_hover = Some(index);
                Task::none()
            }
            Event::RailLeft(index) => {
                if self.rail_hover == Some(index) {
                    self.rail_hover = None;
                }
                Task::none()
            }
            Event::Pressed => Task::none(),
            Event::Field(field::Event::Escape) => match tab {
                Tab::Gifs => self.gifs_escape(cx),
                _ => self.ask_close(cx),
            },
            Event::Field(field::Event::Edited(text, _)) => {
                self.keyed = None;
                match tab {
                    Tab::Emoji => self.emoji_search(cx),
                    Tab::Gifs => self.gifs_typed(text, cx),
                    Tab::Stickers => self.stickers_search(text, cx),
                }
            }
            Event::Field(field::Event::Send) => match tab {
                Tab::Emoji => self.emoji_first(cx),
                Tab::Gifs => self.gifs_search_now(cx),
                Tab::Stickers => self.sticker_first(cx),
            },
            Event::Field(_) => Task::none(),
            Event::Pick(index) => match tab {
                Tab::Emoji => self.emoji_pick(index, cx),
                Tab::Gifs => self.gif_pick(index, cx),
                Tab::Stickers => self.sticker_pick(index, cx),
            },
            Event::Star(index) => {
                if by_key {
                    // Its star goes with the layout: what it did is said.
                    let was = match tab {
                        Tab::Emoji => self.emoji.as_ref().map(|tab| tab.favorite(index)),
                        Tab::Gifs => self.gifs.as_ref().map(|tab| tab.favorite(index)),
                        Tab::Stickers => self.stickers.as_ref().map(|tab| tab.favorite(index)),
                    };
                    crate::app::focus::tell_lit(|| {
                        backcord_iced_kit::i18n::tr(if was == Some(true) {
                            "Removed from Favorites"
                        } else {
                            "Added to Favorites"
                        })
                        .to_owned()
                    });
                }
                match tab {
                    Tab::Emoji => self.emoji_star(index, cx),
                    Tab::Gifs => self.gif_star(index, cx),
                    Tab::Stickers => self.sticker_star(index, cx),
                }
                cx.touch();
                Task::none()
            }
            Event::Collection(at) => {
                if let Some(tab) = &mut self.gifs {
                    tab.collection = at;
                    if at.is_some() {
                        tab.last_collection = at;
                    }
                }
                self.built = 0;
                cx.touch();
                self.scroll_grid(0.0)
            }
            Event::NewCollection => {
                let named = self.field.text().trim().to_owned();
                let collections = &mut cx.layout.prefs.gif_collections;
                let name = if named.is_empty() {
                    format!(
                        "{} {}",
                        backcord_iced_kit::i18n::tr("Collection"),
                        collections.len() + 1
                    )
                } else {
                    named
                };
                if collections.len() < 30 && !collections.iter().any(|(kept, _)| *kept == name) {
                    collections.push((name, Vec::new()));
                    let at = collections.len() - 1;
                    let kept = collections.clone();
                    cx.keep("gif_collections", kept);
                    if let Some(tab) = &mut self.gifs {
                        tab.collection = Some(at);
                        tab.last_collection = Some(at);
                    }
                }
                self.built = 0;
                cx.touch();
                self.scroll_grid(0.0)
            }
            Event::DeleteCollection(at) => {
                let collections = &mut cx.layout.prefs.gif_collections;
                if at < collections.len() {
                    collections.remove(at);
                }
                let kept = collections.clone();
                cx.keep("gif_collections", kept);
                if let Some(tab) = &mut self.gifs {
                    tab.collection = None;
                    tab.last_collection = None;
                }
                self.built = 0;
                cx.touch();
                self.scroll_grid(0.0)
            }
            Event::Collect(index) => {
                self.gif_collect(index, cx);
                self.built = 0;
                cx.touch();
                Task::none()
            }
            Event::Back => self.gifs_back(cx),
            Event::Close => self.ask_close(cx),
            Event::Term(term) => self.gif_term(term, cx),
            Event::SearchDue(typed) => self.gifs_due(typed, cx),
            Event::Widened => {
                // Kept for the next start, if the drag changed it.
                if self.widen_from.take() != Some(self.width) {
                    cx.layout.picker_width = Some(self.width);
                    cx.keep("picker_width", self.width);
                }
                Task::none()
            }
            Event::ResetWidth => {
                self.widen_from = None;
                self.width = WIDTH;
                self.built = 0;
                cx.layout.picker_width = Some(WIDTH);
                cx.keep("picker_width", WIDTH);
                self.sync(cx);
                Task::none()
            }
            Event::Widen(_) => Task::none(),
        }
    }

    /// The tile the arrows chose, else the one the pointer is on: what the
    /// foot names and whose star shows.
    pub fn pointed(&self) -> Option<usize> {
        self.keyed.or(self.hover)
    }

    /// An arrow key goes to the next tile that way, which scrolls into
    /// sight; Up from the top row goes back to the search.
    fn step(&mut self, way: kit::Way, cx: &mut Cx<'_>) -> Task<Message> {
        let (from, scroll) = (self.keyed, self.scroll);
        let (to, top) = match self.tab {
            Tab::Emoji => self.emoji.as_ref().map(|tab| tab.step(from, way, scroll)),
            Tab::Gifs => self.gifs.as_ref().map(|tab| tab.step(from, way, scroll)),
            Tab::Stickers => self
                .stickers
                .as_ref()
                .map(|tab| tab.step(from, way, scroll)),
        }
        .unwrap_or_default();
        if to.is_none() {
            if way == kit::Way::Up {
                self.keyed = None;
            }
            return Task::none();
        }
        self.keyed = to;
        self.keyed_at = Some(Instant::now());
        crate::app::focus::tell_lit(|| to.and_then(|to| self.named(to)).unwrap_or_default());
        let Some(top) = top else {
            return Task::none();
        };
        let task = self.scroll_grid(top);
        match self.tab {
            Tab::Gifs => self.ask_gifs(cx),
            Tab::Stickers => self.ask_stickers(cx),
            Tab::Emoji => self.emoji_reach(cx),
        }
        task
    }

    /// Its left edge dragged `by` since the press, in `room`.
    pub fn widen(&mut self, by: f32, room: f32, cx: &mut Cx<'_>) {
        let from = *self.widen_from.get_or_insert(self.width);
        self.width = (from - by).clamp(WIDTH, room);
        self.built = 0;
        self.sync(cx);
    }

    /// The section at `index`: what it's kept folded by, and whether it is.
    fn section_fold(&self, index: usize) -> Option<(String, bool)> {
        match self.tab {
            Tab::Emoji => self.emoji.as_ref()?.fold_of(index),
            Tab::Stickers => self.stickers.as_ref()?.fold_of(index),
            Tab::Gifs => None,
        }
    }

    /// Folds the section at `index` to its heading, or opens it, kept for
    /// the next time; the grid stays where it is, or at its new end.
    fn fold(&mut self, index: usize, cx: &mut Cx<'_>) -> Task<Message> {
        let Some((key, folded)) = self.section_fold(index) else {
            return Task::none();
        };
        let kept = &mut cx.layout.prefs.folded_picker;
        kept.retain(|one| *one != key);
        if !folded {
            kept.push(key);
        }
        let kept = kept.clone();
        cx.keep("folded_picker", kept);
        let height = match self.tab {
            Tab::Emoji => {
                self.build_emoji(cx);
                self.emoji.as_ref().map(emoji::Emoji::height)
            }
            Tab::Stickers => {
                self.build_stickers(cx);
                self.stickers.as_ref().map(stickers::Stickers::height)
            }
            Tab::Gifs => None,
        };
        let last = (height.unwrap_or_default() - self.scroll.height).max(0.0);
        let task = if self.scroll.top > last {
            self.scroll_grid(last)
        } else {
            Task::none()
        };
        match self.tab {
            Tab::Emoji => self.emoji_reach(cx),
            Tab::Stickers => self.ask_stickers(cx),
            Tab::Gifs => {}
        }
        cx.touch();
        task
    }

    /// The rail's section, by its place: the grid jumps to its top,
    /// leaving a search first, and opening it if it's folded.
    fn jump(&mut self, index: usize, cx: &mut Cx<'_>) -> Task<Message> {
        let mut tasks = Vec::new();
        // The rail drew the searched grid's sections, so the clicked
        // collection is found again by its id once the search is gone.
        let sticker_id = self
            .stickers
            .as_ref()
            .and_then(|tab| tab.section_id(index))
            .map(str::to_owned);
        let mut searched = false;
        if !self.field.text().is_empty() {
            self.field.reset("");
            searched = true;
            match self.tab {
                Tab::Emoji => tasks.push(self.emoji_search(cx)),
                Tab::Stickers => {
                    tasks.push(self.stickers_search(String::new(), cx));
                    self.build_stickers(cx);
                }
                Tab::Gifs => {}
            }
        }
        let at = match (&sticker_id, &self.stickers) {
            (Some(id), Some(tab)) if searched => tab.index_of(id),
            _ => Some(index),
        };
        if let Some(at) = at
            && self.section_fold(at).is_some_and(|(_, folded)| folded)
        {
            tasks.push(self.fold(at, cx));
        }
        let top = match self.tab {
            Tab::Emoji => self.emoji.as_ref().and_then(|tab| tab.section_top(index)),
            Tab::Stickers => self.stickers.as_ref().and_then(|tab| match &sticker_id {
                Some(id) if searched => tab.top_of(id),
                _ => tab.section_top(index),
            }),
            Tab::Gifs => None,
        };
        tasks.push(self.scroll_grid(top.unwrap_or(0.0)));
        if self.tab == Tab::Emoji {
            self.emoji_reach(cx);
        }
        Task::batch(tasks)
    }

    /// An emoji goes where the picker was opened for, which the root
    /// places. Writing a message or an edit, the picker stays open for
    /// the next one; a reaction, a status or a poll's answer closes it.
    fn place_emoji(&self, key: String, cx: &mut Cx<'_>) -> Task<Message> {
        cx.request(Request::PlaceEmoji {
            target: self.target.clone(),
            key,
            burst: self.super_react,
        });
        if matches!(self.target, Target::Composer | Target::Edit) {
            return Task::none();
        }
        // Keep Picker Open, in Plugins: open for the next reaction.
        if matches!(self.target, Target::React(..))
            && cx.layout.prefs.keep_picker_open.unwrap_or(true)
        {
            return Task::none();
        }
        self.ask_close(cx)
    }
}

impl Closes for Picker {
    /// The core lets go of what its tab showed, the heap its pictures took
    /// goes back, and the keys go back unless the window went.
    fn close(&mut self, cx: &mut Cx<'_>, why: Why) {
        if why == Why::Window && self.tab == Tab::Emoji {
            // No settle follows the window going: the core lets go itself.
            cx.dispatch(Action::UnloadEmojiPictures);
        } else {
            close_tab(self.tab, cx);
        }
        // What its tabs held goes before the heap is given back.
        self.emoji = None;
        self.gifs = None;
        self.stickers = None;
        crate::control_file::trim();
        if why != Why::Window {
            cx.request(Request::Focus(Focus::Default));
        }
        cx.touch();
    }
}

/// The core opens what a tab shows, and says what its search is. The
/// emoji's: the account's custom emoji pictures go to the disk cache,
/// once a session, behind those the grid asks for, so a scroll reads them
/// from there.
fn open_tab(tab: Tab, cx: &mut Cx<'_>) -> String {
    match tab {
        Tab::Gifs => {
            cx.dispatch(Action::OpenGifs);
            cx.state().gifs.query.clone()
        }
        Tab::Stickers => {
            cx.dispatch(Action::OpenStickers);
            cx.state().stickers.query.clone()
        }
        Tab::Emoji => {
            cx.dispatch(Action::CacheEmojiPictures);
            String::new()
        }
    }
}

/// The core lets go of what a tab showed: the emoji's custom pictures go
/// but those the window shows elsewhere, as the disk cache keeps them.
fn close_tab(tab: Tab, cx: &mut Cx<'_>) {
    match tab {
        Tab::Gifs => cx.dispatch(Action::CloseGifs),
        Tab::Stickers => cx.dispatch(Action::CloseStickers),
        Tab::Emoji => cx.request(Request::KeepEmoji {
            near: Vec::new(),
            first: Vec::new(),
        }),
    }
}

/// Of the custom emoji pictures in memory, those `near` what the emoji
/// picker shows stay, with those the rest of the window shows (a status's
/// emoji, a profile's), which would otherwise go and be read again at
/// once; the core keeps the messages' own. Of the near ones still to
/// come, those not asked for yet are, `first` in its order, ahead of
/// what was asked for before.
///
/// This runs for each row the grid scrolls into. Only the pictures the
/// core holds change, which the views read as they draw, so the window's
/// own images of those let go go here and nothing else is made again.
pub fn keep_emoji(app: &mut App, mut near: Vec<String>, mut first: Vec<String>) {
    // A picker opened in the closed one's place keeps what's near with
    // its own first reach, where letting go now would read it all again.
    let closing = near.is_empty() && first.is_empty();
    if closing
        && app
            .win
            .picker
            .get()
            .is_some_and(|picker| picker.tab == Tab::Emoji)
    {
        return;
    }
    first.retain(|url| !app.client.app.picture_requested(url));
    if !first.is_empty() {
        app.client.dispatch(Action::LoadPicturesFirst(first));
    }
    near.extend(app.pictures_shown(false));
    app.client.dispatch(Action::KeepEmojiPictures(near));
    app.win.pictures.prune();
}

/// Lets go of the custom emoji pictures nothing shows once they take much,
/// as closing the picker does: those of messages long scrolled past would
/// stay for as long as no picker was opened and closed.
pub fn thin_emoji(app: &mut App) {
    if app.client.app.emoji_crowded() {
        keep_emoji(app, Vec::new(), Vec::new());
    }
}

/// Opens the picker for the composer, the edit or a reaction, on a tab;
/// the same again closes it.
pub fn open_picker(app: &mut App, target: Target, tab: Tab) -> Task<Message> {
    app.win.menu = None;
    let tabs = target == Target::Composer && app.client.state().can_pick_gifs();
    let tab = if tabs { tab } else { Tab::Emoji };
    let width = if tabs {
        app.layout
            .picker_width
            .unwrap_or(WIDTH)
            .clamp(WIDTH, picker_room(app))
    } else {
        WIDTH
    };
    let mut cx = cx!(app);
    let task = match app.win.picker.get_mut() {
        Some(picker) if picker.target == target && picker.tab == tab => {
            app.win.picker.close(&mut cx, Why::User);
            Task::none()
        }
        Some(picker) if picker.target == target => picker.switch_tab(tab, &mut cx),
        _ => {
            app.win.picker.close(&mut cx, Why::User);
            app.win
                .picker
                .open(|| Picker::open(target, tab, tabs, width, &mut cx));
            cx.touch();
            // After the keys the closed one gave back.
            cx.request(Request::Focus(Focus::Id(FIELD)));
            Task::none()
        }
    };
    Task::batch([task, app.settle()])
}

/// The picker closes, if it's open.
pub fn close_picker(app: &mut App) -> Task<Message> {
    let mut cx = cx!(app);
    app.win.picker.close(&mut cx, Why::User);
    app.settle()
}

/// Ctrl+G with the GIFs showing closes the picker, as it opened it; the
/// one-line search passes the key on to the window, whose keys come here
/// first.
pub fn gifs_key(
    app: &mut App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Task<Message>> {
    let gifs = app
        .win
        .picker
        .get()
        .is_some_and(|picker| picker.tab == Tab::Gifs);
    let ctrl_g = modifiers.command()
        && !modifiers.shift()
        && !modifiers.alt()
        && matches!(key.as_ref(), iced::keyboard::Key::Character(g) if g.eq_ignore_ascii_case("g"));
    (gifs && ctrl_g).then(|| close_picker(app))
}

/// An arrow key goes among the open picker's tiles; any other key, or one
/// with a modifier held, isn't the picker's.
pub fn step_key(
    app: &mut App,
    named: Option<iced::keyboard::key::Named>,
    modifiers: iced::keyboard::Modifiers,
) -> Option<Task<Message>> {
    let way = kit::Way::of(named?)?;
    (modifiers.is_empty() && app.win.picker.is_open()).then(|| picker_event(app, Event::Step(way)))
}

/// A key while one of the picker's controls has the keys, that the control
/// left: what it writes goes on in the search, which has the keys again, and
/// Escape does what it does from there. None for any other key.
pub fn control_key(
    app: &mut App,
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    text: Option<&str>,
) -> Option<Task<Message>> {
    press::held()?;
    if *key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
        return Some(picker_event(app, Event::Field(field::Event::Escape)));
    }
    let typed = field::Typed::of(key, modifiers, text)?;
    let picker = app.win.picker.get_mut()?;
    picker.field.type_at_end(&typed);
    let (text, caret) = (picker.field.text(), picker.field.caret());
    let edited = picker_event(app, Event::Field(field::Event::Edited(text, caret)));
    Some(Task::batch([edited, operation::focus(FIELD)]))
}

/// The picker's: its edge dragged widens it in the room it has.
pub fn picker_event(app: &mut App, event: Event) -> Task<Message> {
    // Enter picks the tile the arrows chose, as a click on it would.
    let event = match event {
        Event::Field(field::Event::Send) => {
            match app.win.picker.get().and_then(|picker| picker.keyed) {
                Some(index) => Event::Pick(index),
                None => event,
            }
        }
        event => event,
    };
    // Sticker Preview, in Plugins: a sticker picked waits over the composer.
    if let Event::Pick(index) = event
        && let Some(staged) = crate::chat_extras::stage_sticker(app, index)
    {
        return staged;
    }
    let room = picker_room(app);
    let mut cx = cx!(app);
    let Some(picker) = app.win.picker.get_mut() else {
        return Task::none();
    };
    match event {
        Event::Widen(by) => {
            picker.widen(by, room, &mut cx);
            Task::none()
        }
        event => picker.update(event, &mut cx),
    }
}

/// What an emoji puts in a field: a custom one in Discord's form, which the
/// field shows as its picture.
pub fn emoji_text(app: &App, key: &str) -> String {
    // Twitch Emotes: an emote is written as its name.
    if let Some(name) = crate::emojiplus::written(key) {
        return name;
    }
    let id = key.split_once(':').map(|(_, id)| id);
    let custom = id.and_then(|id| {
        let ids = std::collections::HashSet::from([id]);
        app.client.app.emoji_by_id(&ids).into_iter().next()
    });
    match custom {
        Some(emoji) => backcord_core::emoji::tag(&emoji),
        None => backcord_core::emoji::composer_text(key),
    }
}

/// An emoji picked goes where the picker was opened for: the
/// composer's text, the edit's, a reaction, the custom status or a
/// poll's answer.
pub fn place_emoji(app: &mut App, target: Target, key: String, burst: bool) -> Task<Message> {
    let mut text = emoji_text(app, &key);
    // Twitch Emotes: an emote is only ever written, as its name, with a
    // space after it so the next word doesn't join it.
    if crate::emojiplus::written(&key).is_some() {
        if !matches!(
            target,
            Target::Composer | Target::Edit | Target::Bio(_) | Target::AutoStatus(_)
        ) {
            return Task::none();
        }
        text.push(' ');
    }
    match target {
        Target::Composer => crate::composer::insert(app, Writing::Draft, &text),
        Target::Edit => crate::composer::insert(app, Writing::Edit, &text),
        Target::React(item, _) => {
            app.client.dispatch(if burst {
                Action::SuperReact { item, key }
            } else {
                Action::React { item, key }
            });
            app.dirty = true;
        }
        Target::Status(_) => app.status.emoji(key),
        Target::Bio(_) => return app.update(crate::profile::editor::insert_in_bio(text)),
        Target::AutoStatus(_) => {
            return app.update(Message::Settings(crate::settings::Event::AutoStatusInsert(
                text,
            )));
        }
        Target::Poll(index, _) => {
            crate::switcher::poll_draft_emoji(app, index, key);
            app.dirty = true;
        }
        Target::VoiceEffect(_) => {
            app.client
                .dispatch(Action::Voice(backcord_core::voice::Command::React(key)));
            app.dirty = true;
        }
        Target::TypingStyle(_) => {
            return app.update(crate::profile::typing_style::picked(text));
        }
        Target::ServerTrait(index, _) => {
            return app.update(crate::server_settings::trait_emoji(index, key));
        }
        Target::RoleIcon(_) => {
            return app.update(crate::server_settings::roles::icon_emoji(key));
        }
        Target::Expression(_) => {
            return app.update(Message::ServerSettings(
                crate::server_settings::Event::EmojiPicked(key),
            ));
        }
        Target::PostReaction(_) => {
            return app.update(Message::ChannelSettings(
                crate::channel_settings::Event::Input(
                    backcord_core::application::ChannelInput::PostReaction(Some(key)),
                ),
            ));
        }
        Target::ForumTag(index, _) => {
            return app.update(Message::Forum(crate::forum::Event::Tags(
                backcord_core::application::ForumTagsInput::Pick(index, key),
            )));
        }
    }
    Task::none()
}

/// How wide the expression picker may grow: from its right edge, over
/// the emoji button, to 8 px right of the server rail, or 8 px from the
/// window's own edge if that comes first.
pub fn picker_room(app: &App) -> f32 {
    let right = crate::conversation::chat_right(app) - 8.0 - 4.0;
    (app.window.width - 88.0).min(right - 80.0).max(WIDTH)
}

/// The picker, framed, with its tabs when it has them.
pub fn view<'a>(picker: &'a Picker, cx: Ctx<'a>) -> Element<'a, Message> {
    let start = std::time::Instant::now();
    let view = View { s: picker, cx }.view();
    crate::perf::handled(Some("the picker's view".into()), start.elapsed());
    view
}

/// The picker's state and what it reads, as its tabs draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Picker,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn view(self) -> Element<'a, Message> {
        let picker = self.s;
        let body = match picker.tab {
            Tab::Emoji => self.emoji_view(picker),
            Tab::Gifs => self.gifs_view(picker),
            Tab::Stickers => self.stickers_view(picker),
        };
        let theme = self.cx.look.theme;
        let content: Element<'a, Message> = if picker.tabs {
            // Its left edge drags it wider, as Discord's: the right edge and
            // the height stay. A double click puts it back.
            let edge = crate::widgets::Splitter::new(
                Color::TRANSPARENT,
                theme.line,
                theme.faint,
                |by| Message::Picker(Event::Widen(by)),
                Message::Picker(Event::Widened),
                Message::Picker(Event::ResetWidth),
            );
            iced::widget::stack![
                column![kit::tabs(theme, picker.tab), body].height(Length::Fill),
                container(edge)
                    .padding(Padding::ZERO.left(3))
                    .height(Length::Fill),
            ]
            .into()
        } else {
            body
        };
        // A press nothing in it took gives the keys back to the search.
        let size = picker.fitted(self.cx.look.window.height);
        iced::widget::mouse_area(kit::frame(content, size, theme))
            .on_press(Message::Picker(Event::Pressed))
            .into()
    }
}
