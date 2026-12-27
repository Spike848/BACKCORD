//! GIF Collections' tags: a favourite GIF can be in several collections, so
//! each is a tag. Here are the chips over Favorites (one or several chosen,
//! those without any, a new one, its name changed), the list of ticks a GIF's
//! right click or its tag button opens, the same in a message's picture's
//! menu, and what's shown for them. They stay in `layout.json` as they were
//! first kept: each a name and its GIFs' addresses. An attached file's
//! address is signed for a while, so two are compared without the signature.

use std::collections::HashSet;

use backcord_core::{
    application::{Action, AppState, gif_key},
    chat::{FavoriteGif, Gif},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, column, container, operation, row, text},
};

use super::{Event, Picker, View, gifs::Gifs, kit::FIELD};
use crate::{
    app::{App, Message, NOBODY},
    controls::Check,
    ctx::{Cx, Focus, Request, cx},
    fonts::MEDIUM,
    menus::{Context, Menu, MenuAct, MenuRow},
    pictures::Icon,
    widgets::{press::key_button, scroll_view},
};

/// A tag: its name and its GIFs' addresses.
type Tag = (String, Vec<String>);

/// How many tags there can be.
const MOST: usize = 100;
/// Where a menu says it was opened from when it's the picker's list of tags.
const PICKER: &str = "GIF Picker";
/// The chips' height and the room between them; two rows show, and more
/// scroll.
const CHIP: f32 = 26.0;
const GAP: f32 = 6.0;
/// The key of the row that makes a new tag, in a tag's place.
const NEW: &str = "new";
/// What a list of tags says a tick does besides.
const STARS: &str = "A GIF with a tag is a favorite too";

/// Whether `url` is among a tag's `urls`.
pub(super) fn holds(urls: &[String], url: &str) -> bool {
    let key = gif_key(url);
    urls.iter().any(|kept| gif_key(kept) == key)
}

/// Puts `url` in the tag at `at`, or takes it out; whether that changed it.
pub(super) fn set(tags: &mut [Tag], at: usize, url: &str, inside: bool) -> bool {
    let Some((_, urls)) = tags.get_mut(at) else {
        return false;
    };
    let before = urls.len();
    if !inside {
        let key = gif_key(url);
        urls.retain(|kept| gif_key(kept) != key);
    } else if !holds(urls, url) {
        urls.push(url.to_owned());
    }
    urls.len() != before
}

/// Why a name isn't given.
const TAKEN: &str = "Another collection has this name.";
const FULL: &str = "There are 100 collections already.";
const NAMELESS: &str = "Write a name for the collection.";

/// Adds a tag called `named`, or numbered when that's empty: its place, or
/// why not, when the name is taken or there are [`MOST`].
fn add(tags: &mut Vec<Tag>, named: &str) -> Result<usize, &'static str> {
    if tags.len() >= MOST {
        return Err(FULL);
    }
    let taken = |name: &str| tags.iter().any(|(kept, _)| kept == name);
    let named = named.trim();
    let name = if named.is_empty() {
        (tags.len() + 1..)
            .map(|number| format!("{} {number}", tr("Collection")))
            .find(|name| !taken(name))
            .ok_or(FULL)?
    } else {
        named.to_owned()
    };
    if taken(&name) {
        return Err(TAKEN);
    }
    tags.push((name, Vec::new()));
    Ok(tags.len() - 1)
}

/// Calls the tag at `at` `named`, its GIFs kept; or says why not, for an
/// empty name or another tag's.
fn rename(tags: &mut [Tag], at: usize, named: &str) -> Result<(), &'static str> {
    let named = named.trim();
    if named.is_empty() {
        return Err(NAMELESS);
    }
    let mut others = tags.iter().enumerate().filter(|(place, _)| *place != at);
    if others.any(|(_, (kept, _))| kept == named) {
        return Err(TAKEN);
    }
    if let Some((name, _)) = tags.get_mut(at) {
        named.clone_into(name);
    }
    Ok(())
}

/// Leaves in `shown` the favourites that have every tag `chosen`, or with
/// `untagged` those that have none.
pub(super) fn keep(shown: &mut Vec<&FavoriteGif>, tags: &[Tag], chosen: &[usize], untagged: bool) {
    let keys = |urls: &[String]| {
        let keys = urls.iter().map(|url| gif_key(url));
        keys.collect::<HashSet<String>>()
    };
    if untagged {
        let tagged: HashSet<String> = tags.iter().flat_map(|(_, urls)| keys(urls)).collect();
        shown.retain(|favorite| !tagged.contains(&gif_key(&favorite.url)));
        return;
    }
    for (_, urls) in chosen.iter().filter_map(|at| tags.get(*at)) {
        let inside = keys(urls);
        shown.retain(|favorite| inside.contains(&gif_key(&favorite.url)));
    }
}

/// The picker's GIF at `url`, whole: as it was found, or as it's kept.
pub(super) fn whole(state: &AppState, url: &str) -> Gif {
    if let Some(found) = state.gifs.results.iter().find(|gif| gif.url == url) {
        return found.clone();
    }
    let mut favorites = state.favorite_gifs.iter().flatten();
    let kept = favorites.find(|favorite| favorite.url == url);
    let mut gif = Gif {
        url: url.to_owned(),
        ..Gif::default()
    };
    if let Some(kept) = kept {
        gif.src.clone_from(&kept.src);
        (gif.width, gif.height) = (kept.width, kept.height);
    }
    gif
}

/// Puts `gif` in the tag at `at`, or takes it out. A GIF with a tag is a
/// favourite too, so one that can't be (it has no picture) gets none.
pub(super) fn tag(gif: Gif, at: usize, inside: bool, cx: &mut Cx<'_>) {
    if inside && gif.src.is_empty() && !cx.state().is_favorite_gif(&gif.url) {
        return;
    }
    if !set(&mut cx.layout.prefs.gif_collections, at, &gif.url, inside) {
        return;
    }
    cx.keep("gif_collections", &cx.layout.prefs.gif_collections);
    if inside {
        cx.dispatch(Action::KeepFavoriteGif(gif));
    }
}

/// What a row of the list is about: a tag's place or [`NEW`], and the GIF
/// whole, as what found it may be gone by the time the row is chosen.
fn row_key(at: &str, gif: &Gif) -> String {
    let Gif {
        url,
        src,
        gif_src,
        width,
        height,
        ..
    } = gif;
    format!("{at}\n{url}\n{src}\n{gif_src}\n{width}\n{height}")
}

/// [`row_key`] read back.
fn read_key(key: &str) -> Option<(&str, Gif)> {
    let mut parts = key.split('\n');
    let at = parts.next()?;
    let mut text = || parts.next().map(str::to_owned);
    let gif = Gif {
        id: None,
        url: text()?,
        src: text()?,
        gif_src: text()?,
        width: text()?.parse().ok()?,
        height: text()?.parse().ok()?,
    };
    Some((at, gif))
}

impl Gifs {
    /// The places of the tags chosen, the first one first.
    pub(super) fn chosen(&self) -> Vec<usize> {
        let also = self.also.iter().copied();
        self.collection.into_iter().chain(also).collect()
    }

    /// Shows the tag at `at` alone, or all with none; with `more`, adds it
    /// to those chosen or takes it from them.
    fn choose(&mut self, at: Option<usize>, more: bool) {
        self.untagged = false;
        self.refused = None;
        match at {
            Some(at) if more && self.collection.is_some() => {
                if self.collection == Some(at) {
                    self.collection = (!self.also.is_empty()).then(|| self.also.remove(0));
                } else if let Some(found) = self.also.iter().position(|kept| *kept == at) {
                    self.also.remove(found);
                } else {
                    self.also.push(at);
                }
            }
            at => {
                self.collection = at;
                self.also.clear();
            }
        }
        if self.collection.is_some() {
            self.last_collection = self.collection;
        }
    }
}

impl Picker {
    /// Whether the search field is writing a tag's new name.
    pub(super) fn renames_tag(&self) -> bool {
        self.gifs.as_ref().is_some_and(|tab| tab.renaming.is_some())
    }

    /// The grid is laid out again, from its top.
    fn tags_changed(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        self.built = 0;
        cx.touch();
        self.scroll_grid(0.0)
    }

    /// A chip: its tag alone, or with Ctrl or Shift held among those chosen.
    pub(super) fn tag_choose(&mut self, at: Option<usize>, cx: &mut Cx<'_>) -> Task<Message> {
        let more = cx.modifiers.command() || cx.modifiers.shift();
        if let Some(tab) = &mut self.gifs {
            tab.choose(at, more);
        }
        self.tags_changed(cx)
    }

    /// The favourites without a tag.
    pub(super) fn tag_none(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        if let Some(tab) = &mut self.gifs {
            tab.choose(None, false);
            tab.untagged = true;
        }
        self.tags_changed(cx)
    }

    /// A new tag, named as the search field reads.
    pub(super) fn tag_new(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        let named = self.field.text();
        let made = add(&mut cx.layout.prefs.gif_collections, &named);
        if made.is_ok() {
            cx.keep("gif_collections", &cx.layout.prefs.gif_collections);
        }
        if let Some(tab) = &mut self.gifs {
            match made {
                Ok(at) => tab.choose(Some(at), false),
                Err(why) => tab.refused = Some(why),
            }
        }
        self.tags_changed(cx)
    }

    pub(super) fn tag_delete(&mut self, at: usize, cx: &mut Cx<'_>) -> Task<Message> {
        let tags = &mut cx.layout.prefs.gif_collections;
        if at < tags.len() {
            tags.remove(at);
        }
        cx.keep("gif_collections", &cx.layout.prefs.gif_collections);
        // The places after it moved.
        if let Some(tab) = &mut self.gifs {
            tab.choose(None, false);
            tab.last_collection = None;
        }
        self.tags_changed(cx)
    }

    /// The search field takes the tag's name, to change it.
    pub(super) fn tag_rename(&mut self, at: usize, cx: &mut Cx<'_>) -> Task<Message> {
        if let Some(tab) = &mut self.gifs
            && let Some((name, _)) = cx.layout.prefs.gif_collections.get(at)
        {
            tab.renaming = Some(at);
            tab.refused = None;
            // Enter is the name's now, not the GIF's the arrows chose.
            self.keyed = None;
            self.field.reset(name);
            cx.request(Request::Focus(Focus::Id(FIELD)));
            cx.touch();
        }
        Task::none()
    }

    /// The name written is the tag's, or with `save` off the old one stays;
    /// the field is the search again. A name it can't have stays to be
    /// changed, and why is said.
    pub(super) fn tag_named(&mut self, save: bool, cx: &mut Cx<'_>) -> Task<Message> {
        let Some(tab) = &mut self.gifs else {
            return Task::none();
        };
        let Some(at) = tab.renaming else {
            return Task::none();
        };
        cx.request(Request::Focus(Focus::Id(FIELD)));
        if save {
            let named = self.field.text();
            if let Err(why) = rename(&mut cx.layout.prefs.gif_collections, at, &named) {
                tab.refused = Some(why);
                cx.touch();
                return Task::none();
            }
            cx.keep("gif_collections", &cx.layout.prefs.gif_collections);
        }
        tab.renaming = None;
        tab.refused = None;
        self.field.reset(&cx.state().gifs.query);
        self.built = 0;
        cx.touch();
        Task::none()
    }
}

/// The rows of ticks for `gif`, and the one that makes a new tag for it.
fn rows(tags: &[Tag], gif: &Gif) -> Vec<MenuRow> {
    let mut rows: Vec<MenuRow> = tags
        .iter()
        .enumerate()
        .map(|(at, (name, urls))| MenuRow {
            check: Check::Box(holds(urls, &gif.url)),
            ..MenuRow::plain(MenuAct::GifTag, name.clone()).key(row_key(&at.to_string(), gif))
        })
        .collect();
    let separated = !rows.is_empty();
    rows.push(MenuRow {
        separated,
        disabled: tags.len() >= MOST,
        ..MenuRow::plain(MenuAct::GifTag, tr("New Tag")).key(row_key(NEW, gif))
    });
    rows
}

/// The list of tags for the picker's GIF at `index`, over the picker.
pub(super) fn open_menu(app: &mut App, index: usize) -> Task<Message> {
    if !app.layout.prefs.gif_collections_on.unwrap_or(false) {
        return Task::none();
    }
    let picker = app.win.picker.get();
    let Some(url) = picker.and_then(|picker| picker.gif_url(index)) else {
        return Task::none();
    };
    let state = app.client.state();
    let mut rows = rows(&app.layout.prefs.gif_collections, &whole(state, url));
    // Said before a tick stars it.
    if !state.is_favorite_gif(url) {
        rows.insert(
            0,
            MenuRow {
                disabled: true,
                ..MenuRow::plain(MenuAct::GifTag, tr(STARS))
            },
        );
    }
    app.win.menu = Some(Menu {
        location: PICKER,
        ..Menu::new(app.pressed.get(), rows)
    });
    operation::focus(NOBODY)
}

/// The keys go back to the picker's search as its list of tags closes; none
/// for any other menu.
pub(crate) fn keys_back(app: &App) -> Option<Task<Message>> {
    let menu = app.win.menu.as_ref()?;
    (menu.location == PICKER).then(|| operation::focus(FIELD))
}

/// The GIF of a message's attachment, or with Favorite Media any picture or
/// video of it: what its star keeps.
fn gif_of(state: &AppState, item: &str, index: usize) -> Option<Gif> {
    let message = state.message(item)?;
    let attachment = message.attachments.get(index)?;
    if backcord_core::extras::favorite_media() {
        attachment.as_gif()
    } else {
        attachment.gif.clone()
    }
}

/// Tags, in the menu of a message's GIF that can be a favourite, with GIF
/// Collections on.
pub(crate) fn media_row(app: &mut App, menu: &mut Vec<MenuRow>, item: &str, index: usize) {
    if !app.layout.prefs.gif_collections_on.unwrap_or(false) {
        return;
    }
    let Some(gif) = gif_of(app.client.state(), item, index) else {
        return;
    };
    // A tag stars it, which needs to know whether it's starred.
    if app.client.state().favorite_gifs.is_none() {
        app.client.dispatch(Action::LoadFavoriteGifs);
    }
    menu.push(MenuRow {
        submenu: rows(&app.layout.prefs.gif_collections, &gif),
        subtitle: Some(tr(STARS).into()),
        ..MenuRow::new(MenuAct::GifTag, tr("Tags"), Icon::Tag)
    });
}

/// A row of the list was chosen: `ticked` is its tick now, none for New Tag,
/// which closes the menu; `focus` gives the keys back as other menus do.
pub(crate) fn menu_act(
    app: &mut App,
    menu: &Context,
    row: &MenuRow,
    ticked: Option<bool>,
    focus: Task<Message>,
) -> Task<Message> {
    let focus = if menu.location == PICKER && ticked.is_none() {
        operation::focus(FIELD)
    } else {
        focus
    };
    let Some((at, gif)) = read_key(&row.key) else {
        return focus;
    };
    let mut cx = cx!(app);
    let place = if at == NEW {
        add(&mut cx.layout.prefs.gif_collections, "").ok()
    } else {
        at.parse().ok()
    };
    if let Some(at) = place {
        tag(gif, at, ticked.unwrap_or(true), &mut cx);
    }
    cx.touch();
    Task::batch([focus, app.sync()])
}

impl<'a> View<'a> {
    /// The chips over Favorites: All, each tag, those without one, and what
    /// makes, renames and deletes one; while one is renamed, Save and Cancel
    /// alone, as the field over them holds its name.
    pub(super) fn tag_chips(self, tab: &'a Gifs) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let chip = |label: String, on: bool, event: Event| {
            let press = Message::Picker(event);
            let (rest, lit) = if on {
                (theme.accent, theme.accent)
            } else {
                (theme.sunken, theme.hover)
            };
            let ink = if on { theme.accent_ink() } else { theme.text };
            let words = label.clone();
            let chip = button(
                container(text(label).size(13).font(MEDIUM).color(ink))
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .padding([0, 10])
            .height(CHIP)
            .on_press(press.clone())
            .style(crate::controls::lit_style(Some(rest), lit, 4.0));
            key_button(words, theme.text, 4.0, Some(press), chip)
        };
        let act = |label: &'static str, event: Event| chip(tr(label).to_owned(), false, event);
        let mut chips = row![].spacing(GAP);
        if tab.renaming.is_some() {
            chips = chips
                .push(act("Save", Event::NameCollection(true)))
                .push(act("Cancel", Event::NameCollection(false)));
        } else {
            let tags = &self.cx.layout.prefs.gif_collections;
            let chosen = tab.chosen();
            chips = chips.push(chip(
                tr("All").to_owned(),
                chosen.is_empty() && !tab.untagged,
                Event::Collection(None),
            ));
            for (at, (name, urls)) in tags.iter().enumerate() {
                chips = chips.push(chip(
                    format!("{name} ({})", urls.len()),
                    chosen.contains(&at),
                    Event::Collection(Some(at)),
                ));
            }
            if !tags.is_empty() {
                chips = chips.push(chip(
                    tr("Untagged").to_owned(),
                    tab.untagged,
                    Event::Untagged,
                ));
            }
            chips = chips.push(act("+ New", Event::NewCollection));
            if let [at] = chosen[..] {
                chips = chips
                    .push(act("Rename", Event::RenameCollection(at)))
                    .push(act("Delete", Event::DeleteCollection(at)));
            }
        }
        let chips =
            container(scroll_view(chips.wrap().vertical_spacing(GAP))).max_height(2.0 * CHIP + GAP);
        let mut parts = column![chips].spacing(GAP);
        if let Some(why) = tab.refused {
            parts = parts.push(text(tr(why)).size(13).color(theme.secondary));
        }
        container(parts)
            .padding(Padding::ZERO.left(16).right(16))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAT: &str = "https://klipy.com/gifs/cat";
    const DOG: &str = "https://klipy.com/gifs/dog";
    const FILE: &str = "https://cdn.discordapp.com/attachments/1/2/a.gif";

    fn tags() -> Vec<Tag> {
        vec![
            ("Animals".into(), vec![CAT.into(), DOG.into()]),
            (
                "Sleepy".into(),
                vec![CAT.into(), format!("{FILE}?ex=1&is=2&hm=3")],
            ),
        ]
    }

    fn favorite(url: &str) -> FavoriteGif {
        let gif = Gif {
            url: url.into(),
            src: url.into(),
            ..Gif::default()
        };
        FavoriteGif::of(&gif, &[])
    }

    #[test]
    fn a_gif_shows_with_every_tag_chosen_or_with_none_at_all() {
        let all = [CAT, DOG, FILE, "https://klipy.com/gifs/lone"].map(favorite);
        let shown = |chosen: &[usize], untagged| {
            let mut shown: Vec<&FavoriteGif> = all.iter().collect();
            keep(&mut shown, &tags(), chosen, untagged);
            shown.iter().map(|one| one.url.clone()).collect::<Vec<_>>()
        };
        assert_eq!(shown(&[], false).len(), 4);
        assert_eq!(shown(&[0], false), [CAT, DOG]);
        assert_eq!(shown(&[1], false), [CAT, FILE], "signed or not");
        assert_eq!(shown(&[0, 1], false), [CAT]);
        assert_eq!(shown(&[], true), ["https://klipy.com/gifs/lone"]);
        assert_eq!(shown(&[7], false).len(), 4, "a tag gone filters nothing");
    }

    #[test]
    fn a_signed_address_is_the_same_gif_and_a_renamed_tag_keeps_its_gifs() {
        let mut tags = tags();
        let again = format!("{FILE}?ex=9&is=8&hm=7");
        assert!(holds(&tags[1].1, &again));
        assert!(!set(&mut tags, 1, &again, true), "it's there already");
        assert_eq!(rename(&mut tags, 1, "  Tired "), Ok(()));
        assert_eq!((tags[1].0.as_str(), tags[1].1.len()), ("Tired", 2));
        assert_eq!(rename(&mut tags, 1, "Animals"), Err(TAKEN));
        assert_eq!(rename(&mut tags, 1, " "), Err(NAMELESS));
        assert_eq!(rename(&mut tags, 1, "Tired"), Ok(()), "its own name");
        assert!(set(&mut tags, 1, &again, false));
        assert_eq!(tags[1].1, [CAT]);
        assert!(!set(&mut tags, 9, CAT, true));
    }

    #[test]
    fn a_new_tag_has_a_name_of_its_own() {
        let mut tags = tags();
        assert_eq!(add(&mut tags, "Animals"), Err(TAKEN));
        assert_eq!(add(&mut tags, "Fish"), Ok(2));
        let fourth = add(&mut tags, "").expect("numbered");
        tags.remove(0);
        let next = add(&mut tags, "").expect("another number");
        assert_ne!(tags[fourth - 1].0, tags[next].0);
        while add(&mut tags, "").is_ok() {}
        assert_eq!(tags.len(), MOST);
        assert_eq!(add(&mut tags, "One more"), Err(FULL));
        assert!(FULL.contains(&MOST.to_string()));
    }

    #[test]
    fn a_row_holds_its_gif_whole() {
        let gif = Gif {
            id: None,
            url: CAT.into(),
            src: format!("{CAT}.mp4"),
            gif_src: String::new(),
            width: 320,
            height: 200,
        };
        assert_eq!(read_key(&row_key(NEW, &gif)), Some((NEW, gif)));
        assert_eq!(read_key(""), None);
    }

    #[test]
    fn several_tags_are_chosen_and_left_one_at_a_time() {
        let mut tab = Gifs::default();
        tab.choose(Some(0), true);
        tab.choose(Some(2), true);
        tab.choose(Some(1), true);
        assert_eq!(tab.chosen(), [0, 2, 1]);
        tab.choose(Some(0), true);
        assert_eq!(tab.chosen(), [2, 1]);
        tab.choose(Some(1), true);
        assert_eq!(tab.chosen(), [2]);
        tab.choose(Some(1), false);
        assert_eq!(tab.chosen(), [1], "a plain click shows one alone");
        tab.choose(None, false);
        assert!(tab.chosen().is_empty());
        assert_eq!(tab.last_collection, Some(1));
    }
}
