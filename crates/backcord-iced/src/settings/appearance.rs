//! Appearance: the themes as small windows drawn in their own colours (a
//! click shows one at once and keeps it), New theme and each custom theme's
//! pencil opening the editor, whose changes show at once (Save keeps them
//! among the person's own themes, Cancel puts the theme from before back),
//! and the profile switches. See docs/themes.md.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use backcord_core::{
    application::Action,
    theme::{self as palette, Custom},
};
use iced::{
    Alignment, Border, Color, Element, Length, Rectangle, Size, Vector,
    advanced::{Layout, Widget, layout, renderer, widget::Tree},
    mouse,
    widget::{Space, button, column, container, row, stack, text},
};

use super::{
    Drop, Event as SettingsEvent, Page, Settings,
    theme_parts::{Area, PARTS, part},
    theme_preview::{self, Glimpse},
    theme_reads,
};
use crate::{
    app::Message,
    controls::{Kind, action, lights, placed},
    ctx::{Cx, Pref as Shown, Request},
    fonts::{BOLD, MEDIUM},
    form::{self, switch},
    pictures::Icon,
    themes::color,
    widgets::{ColourPad, Hsv, Renderer, hsv_rgb, rgb_hsv},
};

/// What's under More options, made only once it shows ([`folds`]).
type Folded<'r, 'a> = Box<dyn FnOnce() -> Vec<Element<'a, Message>> + 'r>;

/// What More options has of the section with this `bit`: `make` is asked for
/// it while it's open, and by the search, which lists it closed too.
fn folds<'r, 'a>(
    bit: u8,
    make: impl FnOnce() -> Vec<Element<'a, Message>> + 'r,
) -> (u8, Folded<'r, 'a>) {
    (bit, Box::new(make))
}

/// A theme's tile: at least this wide, this tall, this far apart.
const TILE: f32 = 150.0;
/// A theme card: 8 px in, its 78 px window, 6 px, its 24 px name, its
/// description's lines, 8 px in.
const TILE_HEIGHT: f32 = 8.0 + 78.0 + 6.0 + 24.0 + DESCRIPTION_LINE * DESCRIPTION_LINES + 8.0;
/// A line of a theme card's description, and how many it has room for:
/// enough for the longest built-in one, in English or Italian, in the
/// narrowest card ([`DESCRIPTION_WIDTH`]).
pub(crate) const DESCRIPTION_LINE: f32 = 14.0;
pub(crate) const DESCRIPTION_LINES: f32 = 4.0;
/// The room a description has in the narrowest card: the card less its
/// 8 px each side and the words' 2 px.
#[cfg(test)]
pub(crate) const DESCRIPTION_WIDTH: f32 = TILE - 2.0 * 8.0 - 2.0 * 2.0;
const TILE_GAP: f32 = 12.0;
/// The name field.
const NAME: &str = "theme-name";
/// The open palette's code field.
const THEME_HEX: &str = "theme-colour-code";

/// The theme editor while it's open: the theme as edited, each colour's
/// text and whether it's wrong, its name, and what it started from.
pub struct Editor {
    /// The custom theme edited, by id; none for a new one.
    pub editing: Option<String>,
    pub base: &'static str,
    pub theme: palette::Theme,
    pub name: String,
    /// Each colour's field, in `Theme::NAMES`' order: its name as
    /// `layout.json` has it, its text and whether it's a colour.
    pub fields: Vec<(String, String, bool)>,
    /// The theme a new one started as, among `palette::starts`.
    pub start: usize,
    /// Delete was pressed once; the next press deletes.
    pub confirming: bool,
    /// The colour whose palette is open under its swatch, and where its
    /// pad stands.
    pub picking: Option<usize>,
    pub hsv: Hsv,
    /// Where a new theme came from, if not from one of those there are.
    pub origin: Option<Origin>,
}

/// Where the editor's new theme came from.
#[derive(Clone, Debug)]
pub enum Origin {
    /// From a picture (`from_picture.rs`).
    Picture(super::from_picture::Made),
    /// Someone shared it (`share_theme.rs`): the look that Save sets.
    Shared(serde_json::Value),
}

/// The buttons over the themes that open more under them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ways {
    Picture,
    Share,
    Folder,
}

impl Editor {
    pub(super) fn new(
        editing: Option<String>,
        base: &'static str,
        theme: palette::Theme,
        name: String,
    ) -> Self {
        let mut editor = Self {
            editing,
            base,
            theme,
            name,
            fields: Vec::new(),
            start: 0,
            confirming: false,
            picking: None,
            hsv: [0.0; 3],
            origin: None,
        };
        editor.fill();
        editor
    }

    /// Every field's text from the theme's colours.
    pub(super) fn fill(&mut self) {
        self.fields = palette::Theme::NAMES
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                Some((
                    palette::token(name),
                    palette::hex(self.theme.colour(index)?),
                    false,
                ))
            })
            .collect();
    }

    /// Takes a colour's text as typed: the theme takes it if it's a colour.
    /// Returns whether the theme changed.
    fn edit(&mut self, index: usize, text: String) -> bool {
        let parsed = palette::parse(&text);
        let Some(field) = self.fields.get_mut(index) else {
            return false;
        };
        (field.1, field.2) = (text, parsed.is_none());
        match (parsed, self.theme.colour_mut(index)) {
            (Some(colour), Some(slot)) if *slot != colour => {
                *slot = colour;
                true
            }
            _ => false,
        }
    }

    fn valid(&self) -> bool {
        self.fields.iter().all(|(_, _, wrong)| !wrong)
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Choose(String),
    New,
    Edit(String),
    Start(usize),
    Colour(usize, String),
    /// A colour's swatch clicked: its palette opens, or, for none, closes.
    Pick(Option<usize>),
    /// Make it readable: a text's colour moved till it reads on every
    /// ground it's written on.
    Readable(usize),
    /// The open palette's pad moved.
    Hsv(Hsv),
    Dark(bool),
    Name(String),
    Save,
    Cancel,
    Delete,
    Profile(Cosmetic, bool),
    /// A theme file: picked to import, its text (none when no file was
    /// picked); the chosen theme to export, and what came of it.
    Import,
    /// A file to import: its name and its text; and one picked, read.
    Imported(Option<(String, String)>),
    Read(Option<Arc<ThemeFile>>),
    Export,
    Exported(Option<String>),
    /// From a picture's or Share's ways opened under the buttons, or closed.
    Ways(Ways),
    Picture(super::from_picture::Event),
    Share(super::share_theme::Event),
    /// Themes in a folder (`theme_gallery.rs`).
    Folder(super::theme_gallery::Event),
    /// Themes' colours: a swatch clicked (none closes its palette), the
    /// pad moved, the code typed.
    QuickPick(Option<usize>),
    QuickHsv(Hsv),
    QuickCode(String),
    /// Match Windows' light or dark, turned on or off.
    MatchSystem(bool),
    /// SPACING AND CORNERS: a preset, by its place (`shape_presets.rs`).
    Shape(usize),
    /// Color themes: a tile, or Customize your theme's.
    Blend(super::colour_themes::Event),
    /// A server's own theme removed, by the server's id, or all of them.
    ServerTheme(Option<String>),
    /// A section's More options opened or closed, by its bit.
    More(u8),
    /// A section's Reset: its settings as they first were.
    Reset(Part),
    /// A beat while the preview of what's changed shows: it goes once
    /// nothing has changed for `theme_preview::LINGER`.
    Linger,
}

/// Themes' sections that have a Reset of their own here; the background's
/// and the menus' are the backdrop's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The chosen theme back to the built-in one it was copied from.
    Colours,
    Shapes,
    Glow,
    /// The window's corners and the Dynamic Island's look.
    Window,
}

/// The sections' More options, a bit each, open while Settings is.
pub const MORE_COLOURS: u8 = 1;
pub const MORE_BACKGROUND: u8 = 2;
pub const MORE_ISLAND: u8 = 4;

/// Themes' colours, the parts of the window anyone can point at, by their
/// names in `Theme::NAMES`; what each is called and colours is its
/// [`part`]'s. The first [`QUICK_SHOWN`] show; the rest are under More
/// options.
const QUICK_SHOWN: usize = 6;
const QUICK: [&str; 15] = [
    "accent",
    "chat",
    "sidebar",
    "rail",
    "text",
    "muted",
    "panel",
    "raised",
    "field",
    "hover",
    "link",
    "mention_highlight",
    "live",
    "danger",
    "line",
];

/// Where `name` is among a theme's colours.
fn quick_index(name: &str) -> Option<usize> {
    palette::Theme::NAMES
        .iter()
        .position(|known| *known == name)
}

/// Sets the chosen theme's colour `index` and keeps it: a custom theme
/// changes; a built-in one is copied first as the person's own, named
/// after it, and that copy is chosen.
fn set_quick(cx: &mut Cx<'_>, index: usize, colour: palette::Colour, shown: Shown) {
    let (id, theme) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
    let id = id.to_owned();
    if theme.colour(index) == Some(colour) {
        return;
    }
    let target = if cx.themes.custom.iter().any(|custom| custom.id == id) {
        id
    } else {
        let built = palette::BUILT_IN
            .iter()
            .find(|built| built.id == id)
            .unwrap_or(&palette::BUILT_IN[0]);
        let new = palette::new_id(&cx.themes.custom);
        cx.themes.custom.push(Custom {
            id: new.clone(),
            name: format!("{} ({})", built.name, backcord_iced_kit::i18n::tr("mine")),
            base: built.id,
            theme,
        });
        new
    };
    if let Some(slot) = cx
        .themes
        .custom
        .iter_mut()
        .find(|custom| custom.id == target)
        .and_then(|custom| custom.theme.colour_mut(index))
    {
        *slot = colour;
    }
    cx.keep("custom_themes", &cx.themes.custom);
    choose_as(cx, &target, shown);
}

/// Appearance's profile switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cosmetic {
    Effects,
    Decorations,
    Nameplates,
    Moving,
    NameStyles,
    ServerTags,
    Frames,
}

/// A theme's tile in Themes: the theme, and what the tile shows of it.
struct Card {
    id: String,
    name: String,
    /// A built-in theme's line about it.
    description: Option<&'static str>,
    /// The person's own, with its pencil.
    custom: bool,
    palette: palette::Theme,
}

fn theme_message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Theme(event))
}

impl Settings {
    pub(super) fn theme_event(&mut self, event: Event, cx: &mut Cx<'_>) -> iced::Task<Message> {
        // A folder's theme being tried goes as anything else is done here.
        if !matches!(
            event,
            Event::Folder(_) | Event::Linger | Event::More(_) | Event::Exported(_)
        ) {
            self.stop_trying(cx);
        }
        match event {
            Event::Import => {
                let ask = self.new_ask();
                return import_theme(ask);
            }
            Event::Ways(ways) => {
                self.theme_ways = (self.theme_ways != Some(ways)).then_some(ways);
            }
            Event::Picture(event) => return self.picture_event(event, cx),
            Event::Share(event) => return self.share_event(event, cx),
            Event::Folder(event) => return self.folder_event(event, cx),
            Event::Export => return export_theme(cx),
            Event::Imported(text) => {
                let file = text.map(|(name, text)| ThemeFile::read(&name, &text));
                return self.imported_theme(file, cx);
            }
            Event::Read(file) => {
                return self.imported_theme(file.map(Arc::unwrap_or_clone), cx);
            }
            Event::Blend(event) => self.blend_event(event, cx),
            Event::ServerTheme(server) => {
                crate::server_themes::remove(cx, server.as_deref());
                if server.is_none() {
                    crate::server_wallpapers::clear(cx);
                }
            }
            // A built-in theme looks as it was made: the rest of Themes
            // goes back to how it first was, or to the theme's own look.
            Event::Choose(id) if palette::find(&id).is_some() => {
                // A colour palette left open belongs to the theme before.
                self.quick = None;
                self.neon_hex = None;
                choose_plain(cx, &id);
                reset_look(
                    cx,
                    palette::find(&id)
                        .map(|built| built.look)
                        .unwrap_or_default(),
                );
                return iced::Task::done(crate::backdrop::reset_look());
            }
            Event::Exported(note) => {
                if note.is_some() {
                    self.theme_note = note;
                }
            }
            event => {
                let had = cx.layout.prefs.defaults;
                let pictured = crate::backdrop::built_in(&cx.layout.prefs);
                let own = cx.themes.custom.len();
                let origin = match (&event, &self.editor) {
                    (Event::Save, Some(editor)) => editor.origin.clone(),
                    _ => None,
                };
                self.theme_change(event, cx);
                if cx.themes.custom.len() > own {
                    match origin {
                        // It brings a look of its own.
                        Some(Origin::Shared(look)) => return take_look(look, cx),
                        Some(Origin::Picture(made)) if made.background().is_some() => {
                            return under(&made, had, cx);
                        }
                        _ => {}
                    }
                }
                // A theme of the person's own made and chosen just now
                // looks as the one it was made in, which is let go of.
                if cx.themes.custom.len() > own && cx.layout.prefs.defaults != had {
                    return keep_look(cx, had, pictured);
                }
            }
        }
        iced::Task::none()
    }

    /// What a change of Themes' previews, if it's one: the part of the
    /// window it changes.
    pub(super) fn glimpse_of(&self, event: &SettingsEvent) -> Option<Glimpse> {
        use super::pages::Pref;
        Some(match event {
            SettingsEvent::Pref(pref) => match pref {
                Pref::Corners(..) => Glimpse::Corners,
                Pref::Round(..) => Glimpse::Round,
                Pref::WindowCorners(..) => Glimpse::WindowCorners,
                Pref::NeonGlow(..) => Glimpse::Neon,
                Pref::IslandStyle(_) => Glimpse::Island(0),
                Pref::IslandOpacity(..) => Glimpse::Island(1),
                Pref::IslandGlow(..) => Glimpse::Island(2),
                Pref::IslandSpeed(..) => Glimpse::Island(3),
                Pref::IslandRadius(..) => Glimpse::Island(4),
                Pref::IslandBorder(..) => Glimpse::Island(5),
                Pref::IslandColor(_) => Glimpse::Island(6),
                Pref::IslandInk(_) => Glimpse::Island(7),
                _ => return None,
            },
            SettingsEvent::Theme(Event::Colour(index, _) | Event::Readable(index)) => {
                Glimpse::Colour(*index)
            }
            SettingsEvent::Theme(Event::Hsv(_)) => Glimpse::Colour(self.editor.as_ref()?.picking?),
            SettingsEvent::Theme(Event::QuickHsv(_) | Event::QuickCode(_)) => {
                Glimpse::Colour(self.quick.as_ref()?.0)
            }
            _ => return None,
        })
    }

    /// The background's and the menus' sliders moved: Themes' preview
    /// shows what they change.
    pub fn backdrop_changed(&mut self, event: &crate::backdrop::Event) {
        use crate::backdrop::Event as Backdrop;
        let glimpse = match event {
            Backdrop::MenuOpacity(..) => Glimpse::MenuOpacity,
            Backdrop::MenuBlur(..) => Glimpse::MenuBlur,
            Backdrop::ProfileBlur(..) => Glimpse::ProfileBlur,
            Backdrop::Blur(..) => Glimpse::BackgroundBlur,
            Backdrop::Opacity(..) => Glimpse::BackgroundOpacity,
            _ => return,
        };
        self.glimpse = Some((glimpse, std::time::Instant::now()));
    }

    /// Adds the themes in an imported file among the person's own, and
    /// chooses the last: one theme as Export writes it, a list of them, or
    /// a whole `layout.json`.
    pub(super) fn imported_theme(
        &mut self,
        file: Option<ThemeFile>,
        cx: &mut Cx<'_>,
    ) -> iced::Task<Message> {
        let Some(ThemeFile { themes, look }) = file else {
            return iced::Task::none();
        };
        if themes.is_empty() {
            self.theme_note =
                Some(backcord_iced_kit::i18n::tr("This file is not a BACKCORD theme.").to_owned());
            return iced::Task::none();
        }
        let mut names = Vec::new();
        let mut last = String::new();
        for mut theme in themes {
            theme.id = palette::new_id(&cx.themes.custom);
            theme.name = plain_name(&theme.name);
            names.push(theme.name.clone());
            last.clone_from(&theme.id);
            cx.themes.custom.push(theme);
        }
        cx.keep("custom_themes", &cx.themes.custom);
        choose_plain(cx, &last);
        self.theme_note = Some(format!(
            "{} {}",
            backcord_iced_kit::i18n::tr("Theme imported:"),
            names.join(", ")
        ));
        match look {
            Some(look) => take_look(look, cx),
            None => iced::Task::none(),
        }
    }

    /// The number of a new ask for a theme from a file or the clipboard:
    /// what an ask before it brings is let go of.
    pub(super) fn new_ask(&mut self) -> u64 {
        /// Never the same twice, though Settings closed meanwhile.
        static ASKS: AtomicU64 = AtomicU64::new(0);
        self.theme_ask = ASKS.fetch_add(1, Ordering::Relaxed) + 1;
        self.theme_ask
    }

    fn theme_change(&mut self, event: Event, cx: &mut Cx<'_>) {
        match event {
            Event::Import
            | Event::Imported(_)
            | Event::Read(_)
            | Event::Export
            | Event::Exported(_)
            | Event::Ways(_)
            | Event::Picture(_)
            | Event::Share(_)
            | Event::Folder(_)
            | Event::Blend(_)
            | Event::ServerTheme(_) => {}
            Event::Linger => {
                if self
                    .glimpse
                    .is_some_and(|(_, since)| since.elapsed() >= theme_preview::LINGER)
                {
                    self.glimpse = None;
                }
            }
            Event::MatchSystem(on) => {
                cx.layout.prefs.theme_system = Some(on);
                // Asked again from the start, so it shows at once.
                cx.layout.prefs.theme_system_dark = None;
                cx.keep("theme_system", on);
                let next = crate::desktop::desktop().dark_apps().and_then(|dark| {
                    crate::system_theme::turn(&mut cx.layout.prefs, cx.themes, dark)
                });
                for (key, value) in crate::system_theme::kept(&cx.layout.prefs) {
                    cx.keep(key, value);
                }
                if let Some(id) = next {
                    self.quick = None;
                    choose(cx, &id);
                }
            }
            Event::Shape(place) => super::shape_presets::choose(place, cx),
            Event::More(bit) => self.more ^= bit,
            Event::Reset(part) => self.reset(part, cx),
            Event::Choose(id) => {
                self.quick = None;
                choose_plain(cx, &id);
            }
            Event::New => self.new_theme(cx),
            Event::Edit(id) => {
                let Some(custom) = cx.themes.custom.iter().find(|custom| custom.id == id) else {
                    return;
                };
                let editor = Editor::new(
                    Some(custom.id.clone()),
                    custom.base,
                    custom.theme,
                    custom.name.clone(),
                );
                self.open_editor(editor, cx);
            }
            Event::Start(index) => {
                let starts: Vec<_> = palette::starts(&cx.themes.custom)
                    .map(|start| (start.base, start.theme, copy_name(start.name)))
                    .collect();
                let Some(editor) = self.editor.as_mut() else {
                    return;
                };
                let Some((base, theme, name)) = starts.get(index).cloned() else {
                    return;
                };
                // It takes the new start's name too, unless the person
                // named it.
                if starts
                    .get(editor.start)
                    .is_some_and(|before| before.2 == editor.name)
                {
                    editor.name = name;
                }
                editor.base = base;
                editor.theme = theme;
                editor.start = index;
                editor.fill();
                self.open = None;
                self.show_edited(cx);
            }
            Event::Colour(index, text) => {
                let changed = self.editor.as_mut().is_some_and(|editor| {
                    // A code typed for the open palette moves its pad there.
                    if editor.picking == Some(index)
                        && let Some(colour) = palette::parse(&text)
                    {
                        editor.hsv = rgb_hsv(colour.rgb_part());
                    }
                    editor.edit(index, text)
                });
                if changed {
                    self.show_edited(cx);
                }
            }
            Event::Readable(index) => {
                let changed = self.editor.as_mut().is_some_and(|editor| {
                    let readable = palette::Theme::NAMES
                        .get(index)
                        .and_then(|name| theme_reads::readable(&editor.theme, name));
                    let Some(colour) = readable else {
                        return false;
                    };
                    if editor.picking == Some(index) {
                        editor.hsv = rgb_hsv(colour.rgb_part());
                    }
                    editor.edit(index, palette::hex(colour))
                });
                if changed {
                    self.show_edited(cx);
                }
            }
            Event::QuickPick(index) => {
                let (_, chosen) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
                self.quick = index.and_then(|index| {
                    let colour = chosen.colour(index)?;
                    Some((index, rgb_hsv(colour.rgb_part()), palette::hex(colour)))
                });
                self.open = None;
            }
            Event::QuickHsv(hsv) => {
                if let Some((index, pad, code)) = self.quick.as_mut() {
                    let index = *index;
                    *pad = hsv;
                    let (_, chosen) =
                        palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
                    let alpha = chosen.colour(index).map_or(0xff, |colour| colour.alpha());
                    let colour = palette::Colour::rgba((hsv_rgb(hsv) << 8) | u32::from(alpha));
                    *code = palette::hex(colour);
                    set_quick(cx, index, colour, Shown::ThemeMoves);
                }
            }
            Event::QuickCode(text) => {
                if let Some((index, pad, code)) = self.quick.as_mut() {
                    let index = *index;
                    *code = text;
                    if let Some(colour) = palette::parse(code) {
                        *pad = rgb_hsv(colour.rgb_part());
                        set_quick(cx, index, colour, Shown::Theme);
                    }
                }
            }
            Event::Pick(index) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.picking = index;
                    if let Some(colour) = index.and_then(|index| editor.theme.colour(index)) {
                        editor.hsv = rgb_hsv(colour.rgb_part());
                    }
                }
                self.open = None;
            }
            Event::Hsv(hsv) => {
                let changed = self.editor.as_mut().is_some_and(|editor| {
                    let Some(index) = editor.picking else {
                        return false;
                    };
                    editor.hsv = hsv;
                    // The pad chooses the colour; its alpha stays.
                    let alpha = editor
                        .theme
                        .colour(index)
                        .map_or(0xff, |colour| colour.alpha());
                    let rgb = hsv_rgb(hsv);
                    let colour = palette::Colour::rgba((rgb << 8) | u32::from(alpha));
                    editor.edit(index, palette::hex(colour))
                });
                if changed {
                    self.show_edited_as(cx, Shown::ThemeMoves);
                }
            }
            Event::Dark(dark) => {
                if let Some(editor) = self.editor.as_mut()
                    && !super::from_picture::remake(editor, None, dark)
                {
                    // The colours that follow it, as they were, follow it.
                    palette::set_dark(&mut editor.theme, dark);
                    editor.fill();
                }
                self.show_edited(cx);
            }
            Event::Name(name) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.name = name;
                }
            }
            Event::Save => self.save_theme(cx),
            Event::Cancel => self.cancel_theme(cx),
            Event::Delete => self.delete_theme(cx),
            Event::Profile(cosmetic, on) => self::cosmetic(cx, cosmetic, on),
        }
    }

    /// A section's Reset.
    fn reset(&mut self, part: Part, cx: &mut Cx<'_>) {
        super::backup::copies::before_reset(cx.client.root());
        match part {
            // The theme it was copied from; the copy stays among the
            // person's own.
            Part::Colours => {
                let (id, _) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
                let base = cx
                    .themes
                    .custom
                    .iter()
                    .find(|custom| custom.id == id)
                    .map(|custom| custom.base);
                if let Some(base) = base {
                    self.quick = None;
                    choose(cx, base);
                }
            }
            Part::Shapes => reset_shapes(cx),
            Part::Glow => {
                let (id, _) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
                let look = palette::find(id)
                    .map(|built| built.look)
                    .unwrap_or_default();
                let prefs = &mut cx.layout.prefs;
                prefs.neon_glow = look.neon_glow;
                prefs.phoenix_animations = None;
                prefs.menu_motion = None;
                prefs.motion_speed = None;
                prefs.avatar_glow = None;
                self.neon_hex = None;
                backcord_iced_kit::style::set_glow(prefs.ring_glow());
                backcord_iced_kit::widgets::motion::set_phoenix(true);
                backcord_iced_kit::widgets::motion::set_menus(true);
                backcord_iced_kit::widgets::motion::set_speed(
                    backcord_iced_kit::widgets::motion::Speed::Normal,
                );
                cx.keep("neon_glow", look.neon_glow);
                cx.keep("phoenix_animations", serde_json::Value::Null);
                cx.keep("menu_motion", serde_json::Value::Null);
                cx.keep("motion_speed", serde_json::Value::Null);
                cx.keep("avatar_glow", serde_json::Value::Null);
                reset_lights(cx);
            }
            Part::Window => reset_window(cx),
        }
    }

    /// Opens the editor on a copy of the theme shown, which can start from
    /// any other.
    fn new_theme(&mut self, cx: &mut Cx<'_>) {
        let current = &cx.theme.id;
        let starts: Vec<_> = palette::starts(&cx.themes.custom)
            .map(|start| {
                (
                    start.id.to_owned(),
                    start.base,
                    start.theme,
                    copy_name(start.name),
                )
            })
            .collect();
        let start = starts
            .iter()
            .position(|(id, ..)| id == current)
            .unwrap_or(0);
        let (_, base, theme, name) = starts[start].clone();
        let mut editor = Editor::new(None, base, theme, name);
        editor.start = start;
        self.open_editor(editor, cx);
    }

    pub(super) fn open_editor(&mut self, editor: Editor, cx: &mut Cx<'_>) {
        self.new_ask();
        self.theme_ways = None;
        self.editor = Some(editor);
        self.show_edited(cx);
    }

    /// The window in the theme as edited, without keeping it.
    pub(super) fn show_edited(&mut self, cx: &mut Cx<'_>) {
        self.show_edited_as(cx, Shown::Theme);
    }

    /// [`Self::show_edited`], as `shown`: a pad's drag, or a change done.
    fn show_edited_as(&mut self, cx: &mut Cx<'_>, shown: Shown) {
        let Some(editor) = &self.editor else {
            return;
        };
        let id = editor.editing.as_deref().unwrap_or("editing");
        self.preview = Some(crate::themes::theme(id, &editor.theme));
        cx.request(Request::Changed(shown));
    }

    /// Closes the editor: the window shows the theme chosen again.
    fn close_editor(&mut self, cx: &mut Cx<'_>) -> Option<Editor> {
        let editor = self.editor.take()?;
        self.new_ask();
        if self.preview.take().is_some() {
            cx.request(Request::Changed(Shown::Theme));
        }
        Some(editor)
    }

    /// Keeps the theme as edited among the person's own, and chooses it.
    fn save_theme(&mut self, cx: &mut Cx<'_>) {
        if !self.editor.as_ref().is_some_and(Editor::valid) {
            return;
        }
        let Some(editor) = self.close_editor(cx) else {
            return;
        };
        let name = match editor.name.trim() {
            "" => backcord_iced_kit::i18n::tr("My theme").to_owned(),
            name => name.to_owned(),
        };
        let custom = &mut cx.themes.custom;
        let saved = editor
            .editing
            .as_ref()
            .and_then(|id| custom.iter_mut().find(|custom| custom.id == *id));
        let id = match saved {
            Some(saved) => {
                saved.name = name;
                saved.theme = editor.theme;
                saved.id.clone()
            }
            None => {
                let id = palette::new_id(custom);
                custom.push(Custom {
                    id: id.clone(),
                    name,
                    base: editor.base,
                    theme: editor.theme,
                });
                id
            }
        };
        cx.keep("custom_themes", &cx.themes.custom);
        choose_plain(cx, &id);
    }

    /// Closes the editor and shows the theme from before it opened.
    pub(super) fn cancel_theme(&mut self, cx: &mut Cx<'_>) {
        self.stop_trying(cx);
        // One still being read would open the editor on another page.
        self.new_ask();
        self.close_editor(cx);
    }

    /// Deletes the theme edited; if it was the chosen one, BACKDOOR shows.
    fn delete_theme(&mut self, cx: &mut Cx<'_>) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        if !editor.confirming {
            editor.confirming = true;
            return;
        }
        let Some(editor) = self.close_editor(cx) else {
            return;
        };
        if let Some(id) = editor.editing {
            cx.themes.custom.retain(|custom| custom.id != id);
            cx.keep("custom_themes", &cx.themes.custom);
            crate::server_themes::forget(cx, &id);
        }
        let (id, _) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
        let id = id.to_owned();
        choose(cx, &id);
    }
}

/// A theme file, read: the themes in it, and the look Export wrote beside
/// the colours, if it has it.
#[derive(Clone, Debug)]
pub struct ThemeFile {
    themes: Vec<Custom>,
    look: Option<serde_json::Value>,
}

impl ThemeFile {
    /// Reads `text`, a file's named `name`. With its pictures in it one may
    /// weigh dozens of MiB: a picked one is read off the window's thread.
    pub fn read(name: &str, text: &str) -> Self {
        let themes = palette::import(text, name);
        let look = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
            .ok()
            .and_then(|mut value| value.get_mut("appearance").map(serde_json::Value::take));
        Self { themes, look }
    }

    /// One theme with its look, if it has one.
    pub(super) fn one(theme: Custom, look: Option<serde_json::Value>) -> Self {
        Self {
            themes: vec![theme],
            look,
        }
    }

    pub(super) fn into_look(self) -> Option<serde_json::Value> {
        self.look
    }
}

/// A theme's name as a file gives it, without what can't be seen, cut at 64
/// letters.
pub(super) fn plain_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !backcord_core::links::hidden(*c))
        .take(64)
        .collect();
    if name.trim().is_empty() {
        return backcord_iced_kit::i18n::tr("Imported theme").to_owned();
    }
    name
}

/// Sets the look that came with a theme just added and chosen, Export's
/// `appearance`: what it doesn't say stays.
fn take_look(look: serde_json::Value, cx: &mut Cx<'_>) -> iced::Task<Message> {
    let number = |key: &str| look.get(key).and_then(serde_json::Value::as_u64);
    let prefs = &mut cx.layout.prefs;
    if let Some(value) = number("neon_glow") {
        let percent = value.min(100) as u8;
        prefs.neon_glow = Some(percent);
        backcord_iced_kit::style::set_glow(percent);
        cx.keep("neon_glow", percent);
    }
    let prefs = &mut cx.layout.prefs;
    if let Some(on) = look.get("neon_icons").and_then(serde_json::Value::as_bool) {
        prefs.neon_icons = Some(on);
        cx.keep("neon_icons", on);
    }
    let prefs = &mut cx.layout.prefs;
    if let Some(value) = number("neon_icons_glow") {
        let percent = value.min(100) as u8;
        prefs.neon_icons_glow = Some(percent);
        cx.keep("neon_icons_glow", percent);
    }
    let prefs = &mut cx.layout.prefs;
    if let Some(value) = number("corners") {
        let percent = value.min(200) as u8;
        prefs.corners = Some(percent);
        crate::set_corners(u32::from(percent));
        cx.keep("corners", percent);
    }
    let prefs = &mut cx.layout.prefs;
    if let Some(value) = number("round") {
        let percent = value.min(100) as u8;
        prefs.round = Some(percent);
        crate::set_rounds(u32::from(percent));
        cx.keep("round", percent);
    }
    crate::backdrop::look_import(cx.themes.chosen_id(), look)
}

/// The theme made from a picture was saved: the picture goes behind the
/// window, in place of the background of the theme left, `had`'s, whose
/// other lights stay.
fn under(
    made: &super::from_picture::Made,
    had: palette::Defaults,
    cx: &mut Cx<'_>,
) -> iced::Task<Message> {
    if cx.layout.prefs.defaults != had {
        // It brings no message without a background to keep.
        drop(keep_look(cx, had, false));
    }
    let Some(file) = made.background() else {
        return iced::Task::none();
    };
    crate::backdrop::put_under(cx.client.root(), cx.themes.chosen_id(), file.to_owned())
}

/// What the import dialog's file held.
enum Brought {
    File(Arc<ThemeFile>),
    /// A picture: the theme shared in it, if any.
    Shared(super::share_theme::Event),
}

/// Asks for a theme file to import, or a shared theme's picture; what it
/// holds follows, the picture's as what `ask` brought.
fn import_theme(ask: u64) -> iced::Task<Message> {
    use super::share_theme;
    iced::Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Import theme"))
                .add_filter("BACKCORD", &["json", "png", "jpg", "jpeg", "webp"])
                .pick_file()
                .await?;
            // A theme is a few kilobytes: a bigger file isn't one.
            // With its background and icon pictures in it, a few dozen MiB.
            const MOST: u64 = 160 << 20;
            let (name, path) = (file.file_name(), file.path().to_owned());
            tokio::task::spawn_blocking(move || {
                if crate::backdrop::picture_extension(&path).is_ok() {
                    let read = share_theme::in_file(&path);
                    return Brought::Shared(share_theme::Event::Brought(ask, read));
                }
                let size = std::fs::metadata(&path).map_or(0, |file| file.len());
                let bytes = if size > MOST {
                    Vec::new()
                } else {
                    std::fs::read(&path).unwrap_or_default()
                };
                let file = ThemeFile::read(&name, &String::from_utf8_lossy(&bytes));
                Brought::File(Arc::new(file))
            })
            .await
            .ok()
        },
        |brought| match brought {
            Some(Brought::Shared(event)) => share_theme::message(event),
            Some(Brought::File(file)) => theme_message(Event::Read(Some(file))),
            None => theme_message(Event::Read(None)),
        },
    )
}

/// The chosen theme, built-in or the person's own, as one of their own.
pub(super) fn chosen_custom(cx: &Cx<'_>) -> Custom {
    let (id, theme) = palette::chosen(cx.themes.chosen.as_deref(), &cx.themes.custom);
    match cx.themes.custom.iter().find(|custom| custom.id == id) {
        Some(custom) => custom.clone(),
        None => {
            let built_in = palette::find(id);
            Custom {
                id: "custom:1".to_owned(),
                name: built_in
                    .map_or("BACKDOOR", |built_in| built_in.name)
                    .to_owned(),
                base: built_in.map_or("backdoor", |built_in| built_in.id),
                theme,
            }
        }
    }
}

/// A theme's name as a file's, without its extension.
pub(super) fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    match stem.trim() {
        "" => "tema".to_owned(),
        stem => stem.to_owned(),
    }
}

/// Saves the chosen theme, built-in or the person's own, where they say:
/// its name, the theme it began as and every colour, as `layout.json`
/// keeps a custom theme.
fn export_theme(cx: &Cx<'_>) -> iced::Task<Message> {
    let custom = chosen_custom(cx);
    // The theme's colours, and the rest of how the window looks with it:
    // roundness, neon, menus, the background and DM icon pictures.
    let Ok(mut value) = serde_json::to_value(&custom) else {
        return iced::Task::none();
    };
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "appearance".to_owned(),
            crate::backdrop::look_export(&cx.layout.prefs),
        );
    }
    let pictures = crate::backdrop::LookPictures::of(&cx.layout.prefs);
    let stem = file_stem(&custom.name);
    iced::Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Export theme"))
                .set_file_name(format!("{stem}.json"))
                .add_filter("BACKCORD", &["json"])
                .save_file()
                .await?;
            // The background's picture may be large: read, and all of it
            // written, off the window's thread.
            let path = file.path().to_owned();
            let written = tokio::task::spawn_blocking(move || {
                let lacks = pictures.put_in(&mut value["appearance"]);
                let json = serde_json::to_string_pretty(&value).map_err(std::io::Error::other)?;
                crate::small_tools::write_whole(&path, json).map(|()| lacks)
            })
            .await
            .unwrap_or_else(|error| Err(std::io::Error::other(error)));
            Some(match written {
                Ok(lacks) => {
                    let mut note = format!(
                        "{} {}",
                        backcord_iced_kit::i18n::tr("Theme exported to"),
                        file.path().display()
                    );
                    // What the file goes without, which can't be seen in it.
                    if let Some(lacks) = lacks {
                        note.push_str(". ");
                        note.push_str(backcord_iced_kit::i18n::tr(lacks));
                    }
                    note
                }
                Err(error) => format!(
                    "{}: {error}",
                    backcord_iced_kit::i18n::tr("Could not export the theme")
                ),
            })
        },
        |note| theme_message(Event::Exported(note)),
    )
}

/// [`choose`] for a theme the person picked to look at: in a color theme's
/// place, which goes.
fn choose_plain(cx: &mut Cx<'_>, id: &str) {
    crate::colour_theme::clear(&mut cx.layout.prefs, cx.client.root());
    choose(cx, id);
}

/// Chooses the theme `id` and keeps the choice, if there's such a theme:
/// the window shows it.
fn choose(cx: &mut Cx<'_>, id: &str) {
    choose_as(cx, id, Shown::Theme);
}

/// [`choose`], shown as `shown`: a pad's drag, or a change done.
fn choose_as(cx: &mut Cx<'_>, id: &str, shown: Shown) {
    let Some(theme) = cx.themes.find(id) else {
        return;
    };
    cx.themes.choose(cx.client.root(), &theme.id);
    // At once, for what's put back after it.
    cx.layout.prefs.take_theme(cx.themes.chosen_id());
    cx.request(Request::Changed(shown));
}

/// Keeps what `had`, the look of the theme left, showed for the settings
/// never set as the person's own, its background (when `pictured`) as a
/// file of theirs.
fn keep_look(cx: &mut Cx<'_>, had: palette::Defaults, pictured: bool) -> iced::Task<Message> {
    let prefs = &mut cx.layout.prefs;
    prefs.neon_glow = prefs.neon_glow.or(had.neon_glow);
    prefs.neon_icons = prefs.neon_icons.or(had.neon_icons.then_some(true));
    prefs.neon_icons_glow = prefs.neon_icons_glow.or(had.neon_icons_glow);
    prefs.backdrop_opacity = prefs.backdrop_opacity.or(had.backdrop_opacity);
    backcord_iced_kit::style::set_glow(prefs.ring_glow());
    let prefs = &cx.layout.prefs;
    cx.keep("neon_glow", prefs.neon_glow);
    cx.keep("neon_icons", prefs.neon_icons);
    cx.keep("neon_icons_glow", prefs.neon_icons_glow);
    cx.keep("backdrop_opacity", prefs.backdrop_opacity);
    if pictured {
        return crate::backdrop::keep_built_in(
            cx.client.root(),
            cx.themes.chosen_id(),
            (prefs.backdrop_x, prefs.backdrop_y),
        );
    }
    iced::Task::none()
}

/// Themes' sliders and the Dynamic Island's look back to how they first
/// were, or to how `look`, a built-in theme's, sets them; whether the
/// island shows stays. The background's part is
/// [`crate::backdrop::reset_look`].
fn reset_look(cx: &mut Cx<'_>, look: palette::Look) {
    reset_shapes(cx);
    reset_window(cx);
    reset_lights(cx);
    cx.layout.prefs.neon_glow = look.neon_glow;
    backcord_iced_kit::style::set_glow(cx.layout.prefs.ring_glow());
    cx.keep("neon_glow", look.neon_glow);
    let prefs = &mut cx.layout.prefs;
    if let Some(percent) = look.corners {
        prefs.corners = Some(percent);
        crate::set_corners(u32::from(percent));
        cx.keep("corners", percent);
    }
    let prefs = &mut cx.layout.prefs;
    if let Some(percent) = look.round {
        prefs.round = Some(percent);
        crate::set_rounds(u32::from(percent));
        cx.keep("round", percent);
    }
}

/// Flaming buttons, Neon icons and text and Avatar neon as they first
/// were, or as the theme chosen has them.
fn reset_lights(cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    prefs.flaming_buttons = None;
    prefs.neon_icons = None;
    prefs.neon_icons_glow = None;
    prefs.neon_icons_mono = None;
    prefs.neon_icons_colour = None;
    prefs.avatar_neon = None;
    prefs.avatar_neon_glow = None;
    prefs.avatar_neon_mono = None;
    prefs.avatar_neon_colour = None;
    for key in [
        "flaming_buttons",
        "neon_icons",
        "neon_icons_glow",
        "neon_icons_mono",
        "neon_icons_colour",
        "avatar_neon",
        "avatar_neon_glow",
        "avatar_neon_mono",
        "avatar_neon_colour",
    ] {
        cx.keep(key, serde_json::Value::Null);
    }
}

/// Corner roundness and Roundness of avatars and icons as they first were.
fn reset_shapes(cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    prefs.corners = None;
    prefs.round = None;
    crate::set_corners(u32::from(crate::layout::CORNERS));
    crate::set_rounds(100);
    for key in ["corners", "round"] {
        cx.keep(key, serde_json::Value::Null);
    }
}

/// The window's corners back to Windows' own, and the Dynamic Island's
/// style, sliders and colours as they first were; whether it shows stays.
fn reset_window(cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    if prefs.window_corners.take().is_some() {
        cx.request(Request::WindowCorners);
    }
    let prefs = &mut cx.layout.prefs;
    prefs.island_style = None;
    prefs.island_opacity = None;
    prefs.island_glow = None;
    prefs.island_speed = None;
    prefs.island_radius = None;
    prefs.island_border = None;
    prefs.island_color = None;
    prefs.island_ink = None;
    for key in [
        "window_corners",
        "island_style",
        "island_opacity",
        "island_glow",
        "island_speed",
        "island_radius",
        "island_border",
        "island_color",
        "island_ink",
    ] {
        cx.keep(key, serde_json::Value::Null);
    }
}

/// A profile switch: kept, and the core told what may now show.
fn cosmetic(cx: &mut Cx<'_>, cosmetic: Cosmetic, on: bool) {
    let prefs = &mut cx.layout.prefs;
    let (slot, key) = match cosmetic {
        Cosmetic::Effects => (&mut prefs.profile_effects, "profile_effects"),
        Cosmetic::Decorations => (&mut prefs.decorations, "decorations"),
        Cosmetic::Nameplates => (&mut prefs.nameplates, "nameplates"),
        Cosmetic::Moving => (&mut prefs.moving_cosmetics, "moving_cosmetics"),
        Cosmetic::NameStyles => (&mut prefs.name_styles, "name_styles"),
        Cosmetic::ServerTags => (&mut prefs.server_tags, "server_tags"),
        Cosmetic::Frames => (&mut prefs.profile_frames, "profile_frames"),
    };
    *slot = Some(on);
    cx.keep(key, on);
    if cosmetic == Cosmetic::Nameplates {
        cx.dispatch(Action::HideNameplates(!on));
    } else {
        let cosmetics = cx.layout.prefs.cosmetics();
        cx.dispatch(Action::SetCosmetics(cosmetics));
    }
    cx.request(Request::Changed(Shown::Roster));
}

impl<'a> Page<'a> {
    pub(super) fn appearance_page(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        if let Some(editor) = &settings.editor {
            return self.editor_view(editor, settings.open == Some(Drop::Start));
        }
        let prefs = &self.cx.layout.prefs;
        let cosmetics = prefs.cosmetics();
        let profile = |label, description, on: bool, which| {
            switch(label, on, Some(theme_message(Event::Profile(which, !on))))
                .description(description)
                .view(self.cx.look)
        };
        if settings.section() == super::Section::Appearance {
            // The tiles and their buttons: Appearance only, not Performance,
            // which shares the rest of this page.
            let tiles = self.theme_tiles(false);
            let tiles: Element<'a, Message> = match &settings.theme_note {
                Some(note) => column![
                    tiles,
                    text(backcord_iced_kit::i18n::t(note))
                        .size(14)
                        .color(Color {
                            a: 0.7,
                            ..theme.text
                        }),
                ]
                .spacing(8)
                .into(),
                None => tiles,
            };
            let ink = crate::theme::rgb(theme.text);
            let theme_buttons = row![
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Import"),
                    Kind::Plain,
                    Some(theme_message(Event::Import))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Download, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Export"),
                    Kind::Plain,
                    Some(theme_message(Event::Export))
                )
                .small()
                .icon(self.cx.look.icon(Icon::File, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("New theme"),
                    Kind::Plain,
                    Some(theme_message(Event::New))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Plus, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("From a picture"),
                    Kind::Plain,
                    Some(theme_message(Event::Ways(Ways::Picture)))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Image, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Share theme"),
                    Kind::Plain,
                    Some(theme_message(Event::Ways(Ways::Share)))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Link, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Paste a theme"),
                    Kind::Plain,
                    Some(super::share_theme::message(
                        super::share_theme::Event::Paste
                    ))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Paste, 16, ink)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Themes in a folder"),
                    Kind::Plain,
                    Some(theme_message(Event::Ways(Ways::Folder)))
                )
                .small()
                .icon(self.cx.look.icon(Icon::Folder, 16, ink)),
            ]
            .spacing(8);
            // What From a picture and Share open unrolls under them.
            let ways = |ways: Ways, name: &str, shown: Element<'a, Message>| {
                crate::widgets::unroll::fold(
                    container(shown).padding(iced::Padding::ZERO.top(12)),
                    settings.theme_ways == Some(ways),
                    crate::app::key(name),
                )
            };
            let mut theme_buttons = column![theme_buttons.wrap()];
            // Closed, they aren't on the page: the search has nothing there.
            if !form::is_listing() {
                theme_buttons = theme_buttons
                    .push(ways(
                        Ways::Picture,
                        "theme-from-picture",
                        self.picture_ways(),
                    ))
                    .push(ways(Ways::Share, "theme-share", self.share_ways()))
                    .push(ways(Ways::Folder, "theme-folder", self.folder_ways()));
            }
            let tr = backcord_iced_kit::i18n::tr;
            let mut chooser: Vec<Element<'a, Message>> = vec![theme_buttons.into()];
            chooser.extend(crate::server_themes::note(self.cx));
            chooser.push(tiles);
            if crate::system_theme::offered() {
                let on = prefs.theme_system == Some(true);
                chooser.push(
                    switch(
                        tr("Match Windows' light or dark"),
                        on,
                        Some(theme_message(Event::MatchSystem(!on))),
                    )
                    .description(tr("When Windows turns light or dark, BACKCORD shows the light or the dark theme you last used. Auto Theme Switcher goes before it."))
                    .view(self.cx.look),
                );
            }
            // Black Glass chosen in a window made solid: drawn solid until
            // a restart makes the window see-through (`look_extras.rs`).
            // Black Glass's own glass, while it's the theme (or a copy).
            if crate::look_extras::glass_theme(self.cx.themes, self.cx.themes.chosen_id()) {
                chooser.push(self.glass_controls());
            }
            if crate::look_extras::glass_needs_gpu(self.cx.themes) {
                chooser.push(form::note(
                    theme,
                    tr("Black Glass shows your desktop only while BACKCORD renders with the GPU (Advanced); on the processor it's drawn solid."),
                ));
            }
            if crate::look_extras::glass_needs_restart(self.cx.themes) {
                chooser.push(form::note(
                    theme,
                    tr("Black Glass lets your desktop show through once BACKCORD restarts; until then it's drawn solid."),
                ));
                chooser.push(form::buttons([action(
                    theme,
                    tr(crate::updates::restart_backcord(self.cx.state)),
                    Kind::Plain,
                    Some(Message::Settings(SettingsEvent::Restart)),
                )
                .small()
                .into()]));
            }
            let mut parts = vec![form::title(theme, tr("Themes"))];
            parts.extend([
                self.section(
                    tr("Theme"),
                    tr("Choose a look. A built-in theme also puts the settings below back as it was made."),
                    None,
                    chooser,
                    None,
                ),
                self.section(
                    tr("Default Discord themes"),
                    tr("The looks Discord itself comes with."),
                    None,
                    vec![self.theme_tiles(true)],
                    None,
                ),
                self.section(
                    tr("Color themes"),
                    tr("A blend of colors under the whole window, over the theme you chose. Only here: Discord isn't told."),
                    Some((
                        theme_message(Event::Blend(super::colour_themes::Event::Clear)),
                        crate::colour_theme::on(prefs),
                    )),
                    vec![self.blend_tiles()],
                    None,
                ),
                self.section(
                    tr("Server themes"),
                    tr("Right-click a server and choose Theme here: its colors and icons show while you're in that server, over the theme you chose. The background and the shapes stay. Wallpaper here gives it a background of its own."),
                    Some((
                        theme_message(Event::ServerTheme(None)),
                        !self.cx.layout.server_themes.is_empty()
                            || !self.cx.layout.server_wallpapers.is_empty(),
                    )),
                    crate::server_themes::list(self.cx)
                        .into_iter()
                        .chain(crate::server_wallpapers::list(self.cx))
                        .collect(),
                    None,
                ),
                self.quick_colours(),
                self.section(
                    tr("Shapes and rounding"),
                    tr("How square or round the window's parts are."),
                    Some((
                        theme_message(Event::Reset(Part::Shapes)),
                        prefs.corners.is_some() || prefs.round.is_some(),
                    )),
                    vec![
                        super::shape_presets::row(theme, prefs, |place| {
                            theme_message(Event::Shape(place))
                        }),
                        self.glimpsed(Glimpse::Corners, self.corners_slider()),
                        self.glimpsed(Glimpse::Round, self.round_slider()),
                    ],
                    None,
                ),
                self.section(
                    tr("Transparency and blur"),
                    tr("Menus, dialogs and profile cards over the window."),
                    Some((
                        crate::backdrop::reset_menus(),
                        !crate::backdrop::menus_unset(prefs),
                    )),
                    // Menu opacity and blur, then the profile cards' blur.
                    crate::backdrop::menu_sliders(self.cx)
                        .into_iter()
                        .zip([Glimpse::MenuOpacity, Glimpse::MenuBlur, Glimpse::ProfileBlur])
                        .map(|(slider, glimpse)| self.glimpsed(glimpse, slider))
                        .collect(),
                    None,
                ),
                self.section(
                    tr("Background"),
                    tr("A picture of your own behind the window."),
                    Some((
                        crate::backdrop::reset_background(),
                        !crate::backdrop::background_unset(prefs),
                    )),
                    // The buttons (and an era theme's note), then with a
                    // picture its preview and the blur's, opacity's and
                    // panels' sliders: counted from the end, as the note
                    // comes and goes with the theme.
                    {
                        let parts = crate::backdrop::background_settings(self.cx);
                        let count = parts.len();
                        let sliders = count >= 5;
                        parts
                            .into_iter()
                            .enumerate()
                            .map(|(at, part)| {
                                if sliders && at + 3 == count {
                                    self.glimpsed(Glimpse::BackgroundBlur, part)
                                } else if sliders && at + 2 == count {
                                    self.glimpsed(Glimpse::BackgroundOpacity, part)
                                } else {
                                    part
                                }
                            })
                            .collect()
                    },
                    Some(folds(MORE_BACKGROUND, || {
                        vec![crate::backdrop::icon_settings(self.cx)]
                    })),
                ),
                self.glow_section(),
                self.window_section(),
                self.layout_section(),
                self.section(
                    tr("Icons"),
                    tr("Every icon from a preset, and a picture of your own in place of any icon, one by one."),
                    Some((
                        Message::IconSkins(crate::icon_skins::Event::ResetAll),
                        !prefs.custom_icons.is_empty(),
                    )),
                    crate::icon_skins::settings(self.cx),
                    None,
                ),
            ]);
            parts.extend(self.homed_plugins(crate::settings::Section::Appearance));
            return form::page(parts);
        }
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Performance")),
            self.title_bar_switch(),
        ];
        parts.extend(self.performance_tweaks());
        parts.push(form::rule(theme));
        parts.push(column![
                form::heading(theme, backcord_iced_kit::i18n::tr("PROFILES")),
                profile(
                    backcord_iced_kit::i18n::tr("Play profile effects"),
                    backcord_iced_kit::i18n::tr("The animations some people put over their profile cards."),
                    cosmetics.effects,
                    Cosmetic::Effects,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Show avatar decorations"),
                    backcord_iced_kit::i18n::tr("The pictures around people's avatars."),
                    cosmetics.decorations,
                    Cosmetic::Decorations,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Show nameplates"),
                    backcord_iced_kit::i18n::tr("The pictures Discord members equip behind their rows in the member list and on your account card."),
                    prefs.nameplates.unwrap_or(true),
                    Cosmetic::Nameplates,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Animate decorations and nameplates"),
                    backcord_iced_kit::i18n::tr("They play for as long as they're in sight. Off, they hold still."),
                    cosmetics.moving,
                    Cosmetic::Moving,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Show name styles"),
                    backcord_iced_kit::i18n::tr("The fonts and colours people give their display names."),
                    cosmetics.name_styles,
                    Cosmetic::NameStyles,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Show server tags"),
                    backcord_iced_kit::i18n::tr("The tag and its badge beside people's names."),
                    cosmetics.server_tags,
                    Cosmetic::ServerTags,
                ),
                profile(
                    backcord_iced_kit::i18n::tr("Show profile frames"),
                    backcord_iced_kit::i18n::tr("The frames some people put around their profile cards."),
                    cosmetics.frames,
                    Cosmetic::Frames,
                ),
            ]
            .spacing(12)
            .into());
        parts.push(form::rule(theme));
        parts.push(self.start_report());
        parts.push(form::rule(theme));
        parts.push(self.moves());
        parts.push(form::rule(theme));
        parts.push(self.memory_usage());
        parts.push(form::rule(theme));
        parts.push(self.slow_frames());
        parts.push(form::rule(theme));
        parts.push(self.hangs());
        form::page(parts)
    }

    /// One of Themes' sections, on its card: its title and what it's for,
    /// its Reset (lit while there's something to put back), its settings,
    /// and the rarer ones folded under More options, by their bit.
    fn section(
        self,
        title: &'a str,
        about: &'a str,
        reset: Option<(Message, bool)>,
        parts: Vec<Element<'a, Message>>,
        more: Option<(u8, Folded<'_, 'a>)>,
    ) -> Element<'a, Message> {
        let more = more.map(|(bit, make)| {
            let open = self.s.more & bit != 0;
            // Closed, only the search asks what's in it.
            let rarer = if open || form::is_listing() {
                make()
            } else {
                Vec::new()
            };
            (bit, open, rarer)
        });
        form::note_name(title);
        let theme = self.cx.look.theme;
        let words = column![
            text(title).size(16).font(BOLD).color(theme.text),
            text(about).size(14).color(theme.secondary),
        ]
        .spacing(2);
        let head: Element<'a, Message> = match reset {
            Some((message, changed)) => form::beside(
                words,
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Reset"),
                    Kind::Plain,
                    changed.then_some(message),
                )
                .small()
                .icon(self.cx.look.icon(
                    Icon::Refresh,
                    14,
                    crate::theme::rgb(theme.text),
                )),
            ),
            None => words.into(),
        };
        let mut body = column![head].spacing(16);
        for part in parts {
            body = body.push(part);
        }
        if let Some((bit, open, rarer)) = more {
            body = body.push(self.more_toggle(bit, open));
            if open {
                for part in rarer {
                    body = body.push(part);
                }
            }
        }
        let (ground, edge) = (theme.sidebar, theme.line);
        container(body)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(ground.into()),
                border: Border {
                    color: edge,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    /// A section's More options: a chevron and the words, lit under the
    /// pointer; a click opens or closes them.
    fn more_toggle(self, bit: u8, open: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ink, hover) = (theme.secondary, theme.hover);
        crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr(if open {
                "Fewer options"
            } else {
                "More options"
            }),
            theme.text,
            6.0,
            Some(theme_message(Event::More(bit))),
            button(
                row![
                    self.cx.look.glyph(
                        if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        16,
                        ink
                    ),
                    text(if open {
                        backcord_iced_kit::i18n::tr("Fewer options")
                    } else {
                        backcord_iced_kit::i18n::tr("More options")
                    })
                    .size(14)
                    .font(MEDIUM)
                    .color(ink),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .on_press(theme_message(Event::More(bit)))
            .style(move |_, status| button::Style {
                background: lights(status).then(|| hover.into()),
                border: Border::default().rounded(6),
                ..Default::default()
            }),
        )
    }

    /// `base`, a row of Themes' that changes `glimpse`, with the preview of
    /// what it changes over it while it's being changed and for a moment
    /// after. Always the same widget, open or not, so a slider being
    /// dragged keeps its drag as the preview opens.
    pub(super) fn glimpsed(
        self,
        glimpse: Glimpse,
        base: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let shown = self
            .s
            .glimpse
            .filter(|(now, since)| *now == glimpse && since.elapsed() < theme_preview::LINGER)
            .map(|_| {
                let theme = match &self.s.editor {
                    Some(editor) => editor.theme,
                    None => {
                        palette::chosen(self.cx.themes.chosen.as_deref(), &self.cx.themes.custom).1
                    }
                };
                theme_preview::view(self.cx, &theme, glimpse)
            });
        backcord_iced_kit::popover::Popover::new(
            base,
            shown,
            backcord_iced_kit::popover::Side::Above,
        )
        .width(backcord_iced_kit::popover::Width::Own(
            theme_preview::WIDTH + 22.0,
        ))
        // It's to look at: what's under it, such as the slider above, can
        // still be taken.
        .passive()
        .into()
    }

    /// Glow and motion: Phoenix animations, Animate menus and pages,
    /// Animation speed, the neon rings' intensity,
    /// Speaking lights in profile colours and Flaming buttons.
    fn glow_section(self) -> Element<'a, Message> {
        let prefs = &self.cx.layout.prefs;
        let (id, _) = palette::chosen(self.cx.themes.chosen.as_deref(), &self.cx.themes.custom);
        let look = palette::find(id)
            .map(|built| built.look)
            .unwrap_or_default();
        let changed = prefs.neon_glow != look.neon_glow
            || prefs.phoenix_animations.is_some()
            || prefs.menu_motion.is_some()
            || prefs.motion_speed.is_some()
            || prefs.avatar_glow.is_some()
            || prefs.flaming_buttons.is_some()
            || prefs.neon_icons.is_some()
            || prefs.neon_icons_glow.is_some()
            || prefs.avatar_neon.is_some()
            || prefs.avatar_neon_mono.is_some()
            || prefs.avatar_neon_glow.is_some()
            || prefs.avatar_neon_colour.is_some()
            || prefs.neon_icons_mono.is_some()
            || prefs.neon_icons_colour.is_some();
        self.section(
            backcord_iced_kit::i18n::tr("Glow and motion"),
            backcord_iced_kit::i18n::tr(
                "The glow around those speaking, and how the window moves.",
            ),
            Some((theme_message(Event::Reset(Part::Glow)), changed)),
            vec![
                self.phoenix_switch(),
                self.menu_motion_switch(),
                self.motion_speed_choice(),
                self.glimpsed(Glimpse::Neon, self.neon_glow_slider()),
                self.avatar_glow_switch(),
                self.flaming_switch(),
                self.neon_icons_switch(),
                self.avatar_neon_switch(),
                self.reduce_motion_switch(),
            ],
            None,
        )
    }

    /// Window: Windows' own corners and the Dynamic Island, its look under
    /// More options while it's on.
    /// Free Layout: where the server list, the channel list, the account
    /// panel and the voice panel go, and Arrange mode to move them while
    /// looking.
    fn layout_section(self) -> Element<'a, Message> {
        let tr = backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let layout = self.cx.layout;
        let ink = crate::theme::rgb(theme.text);
        let mut parts = vec![
            row![
                action(
                    theme,
                    tr("Arrange the window"),
                    Kind::Primary,
                    Some(Message::FreeLayout(crate::free_layout::Event::Arrange(
                        true
                    ))),
                )
                .small()
                .icon(self.cx.look.icon(Icon::ArrowsUpDown, 16, ink)),
            ]
            .into(),
        ];
        parts.extend(crate::free_layout::choices(theme, layout));
        self.section(
            tr("Layout"),
            tr("Where the server list, the channel list, the account panel and the voice panel go. Arrange the window moves them while you look."),
            Some((
                Message::FreeLayout(crate::free_layout::Event::Reset),
                crate::free_layout::moved(layout),
            )),
            parts,
            None,
        )
    }

    fn window_section(self) -> Element<'a, Message> {
        let prefs = &self.cx.layout.prefs;
        let changed = prefs.window_corners.is_some()
            || prefs.island_style.is_some()
            || prefs.island_opacity.is_some()
            || prefs.island_glow.is_some()
            || prefs.island_speed.is_some()
            || prefs.island_radius.is_some()
            || prefs.island_border.is_some()
            || prefs.island_color.is_some()
            || prefs.island_ink.is_some();
        let mut parts = Vec::new();
        if cfg!(windows) {
            parts.push(self.glimpsed(Glimpse::WindowCorners, self.window_corners_slider()));
        }
        parts.push(self.island_switch());
        parts.push(self.perf_switch());
        let more =
            (prefs.island == Some(true)).then(|| folds(MORE_ISLAND, move || self.island_look()));
        self.section(
            backcord_iced_kit::i18n::tr("Window"),
            if cfg!(windows) {
                backcord_iced_kit::i18n::tr("The window's own corners and the Dynamic Island.")
            } else {
                backcord_iced_kit::i18n::tr("The Dynamic Island at the top of the window.")
            },
            Some((theme_message(Event::Reset(Part::Window)), changed)),
            parts,
            more,
        )
    }

    /// The themes as tiles, as many 150 px or wider across as fit:
    /// Discord's own, or the others with the person's.
    fn theme_tiles(self, discords: bool) -> Element<'a, Message> {
        iced::widget::responsive(move |size| {
            let columns = ((size.width + TILE_GAP) / (TILE + TILE_GAP))
                .floor()
                .max(1.0) as usize;
            let width = (size.width - (columns - 1) as f32 * TILE_GAP) / columns as f32;
            let own: &[Custom] = if discords {
                &[]
            } else {
                &self.cx.themes.custom
            };
            let cards: Vec<Card> = palette::BUILT_IN
                .iter()
                .filter(|built_in| palette::DISCORDS.contains(&built_in.id) == discords)
                .map(|built_in| Card {
                    id: built_in.id.to_owned(),
                    name: built_in.name.to_owned(),
                    description: Some(built_in.description),
                    custom: false,
                    palette: built_in.theme,
                })
                // The person's own after them, each with its pencil.
                .chain(own.iter().map(|custom| Card {
                    id: custom.id.clone(),
                    name: custom.name.clone(),
                    description: None,
                    custom: true,
                    palette: custom.theme,
                }))
                .collect();
            let mut rows = column![].spacing(TILE_GAP);
            for chunk in cards.chunks(columns) {
                let mut line = row![].spacing(TILE_GAP);
                for card in chunk {
                    line = line.push(self.theme_tile(card, width));
                }
                rows = rows.push(line);
            }
            rows.into()
        })
        .height(Length::Shrink)
        .into()
    }

    /// A theme to choose: a small window in its colours, its name under it
    /// (a built-in one's line about it under that), an accent ring and a
    /// tick on the one shown, and a pencil on the person's own.
    fn theme_tile(self, card: &Card, width: f32) -> Element<'a, Message> {
        let Card {
            id,
            name,
            description,
            custom,
            palette,
        } = card;
        let (id, custom) = (id.as_str(), *custom);
        let theme = self.cx.look.theme;
        let current = self.cx.themes.chosen_id() == id;
        let preview = preview(palette, width - 16.0);
        let mut label = row![
            container(
                crate::elide::elide(name.to_owned())
                    .size(14)
                    .font(if current { BOLD } else { MEDIUM })
                    .color(if current { theme.text } else { theme.secondary })
            )
            .width(Length::Fill)
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .height(24);
        if current {
            label = label.push(self.cx.look.glyph(Icon::Check, 16, theme.accent));
        }
        let (accent, faint, line, hover) = (theme.accent, theme.faint, theme.line, theme.hover);
        let mut words = column![label];
        if let Some(description) = description {
            // Within the card's own room, [`DESCRIPTION_LINES`] lines; a
            // longer one (another language's) is cut at the card's bottom
            // rather than spilling past its border.
            words = words.push(
                container(
                    text(backcord_iced_kit::i18n::tr(description))
                        .size(12)
                        .line_height(iced::Pixels(DESCRIPTION_LINE))
                        .color(theme.muted)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .width(Length::Fill),
                )
                .width(Length::Fill)
                .height(DESCRIPTION_LINE * DESCRIPTION_LINES)
                .clip(true),
            );
        }
        let face = crate::widgets::press::press(
            name.to_owned(),
            crate::widgets::press::Role::Option { chosen: current },
            theme.text,
            Some(theme_message(Event::Choose(id.to_owned()))),
        )
        .round(10.0, -1.0)
        .wrap(
            button(
                column![
                    preview,
                    container(words).padding([0, 2]).width(Length::Fill)
                ]
                .spacing(6)
                .padding(8),
            )
            .padding(0)
            .width(width)
            .height(TILE_HEIGHT)
            .on_press(theme_message(Event::Choose(id.to_owned())))
            .style(move |_, status| {
                let lit = lights(status);
                button::Style {
                    background: lit.then(|| hover.into()),
                    border: Border {
                        color: if current {
                            accent
                        } else if lit {
                            faint
                        } else {
                            line
                        },
                        width: if current { 2.0 } else { 1.0 },
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                }
            }),
        );
        if !custom {
            return face;
        }
        let pencil = self
            .cx
            .look
            .icon_button(
                Icon::Pencil,
                backcord_iced_kit::i18n::tr("Edit"),
                theme_message(Event::Edit(id.to_owned())),
            )
            .size(24.0, 14);
        stack![face, placed(pencil, width - 8.0 - 24.0, 8.0 + 78.0 + 6.0)].into()
    }

    /// Themes' colours: each part of the window by a name anyone knows,
    /// with what it colours and its swatch, whose palette opens under it;
    /// a change shows at once and is kept. The most used show; the rest
    /// are under More options.
    fn quick_colours(self) -> Element<'a, Message> {
        let (id, chosen) =
            palette::chosen(self.cx.themes.chosen.as_deref(), &self.cx.themes.custom);
        let custom = self.cx.themes.custom.iter().any(|custom| custom.id == id);
        let (shown, rarer): (Vec<_>, Vec<_>) = QUICK
            .iter()
            .enumerate()
            .partition(|(at, _)| *at < QUICK_SHOWN);
        let rows = |quick: Vec<(usize, &&str)>| {
            quick
                .into_iter()
                .filter_map(|(_, name)| {
                    let part = part(name)?;
                    Some(self.quick_colour(&chosen, quick_index(name)?, part.label, part.about))
                })
                .collect::<Vec<_>>()
        };
        self.section(
            backcord_iced_kit::i18n::tr("Colours"),
            backcord_iced_kit::i18n::tr(
                "Click a colour to change it. A built-in theme is copied as your own first.",
            ),
            Some((theme_message(Event::Reset(Part::Colours)), custom)),
            rows(shown),
            Some(folds(MORE_COLOURS, || rows(rarer))),
        )
    }

    /// A colour of Themes': its swatch, name and what it colours, and its
    /// palette under them while open.
    fn quick_colour(
        self,
        chosen: &palette::Theme,
        index: usize,
        label: &'static str,
        about: &'static str,
    ) -> Element<'a, Message> {
        form::note_name(backcord_iced_kit::i18n::tr(label));
        let theme = self.cx.look.theme;
        let shown = chosen.colour(index).map_or(Color::TRANSPARENT, color);
        let open = self.s.quick.as_ref().filter(|(at, _, _)| *at == index);
        let edge = theme.edge;
        let swatch = crate::widgets::press::press(
            backcord_iced_kit::i18n::tr(label),
            crate::widgets::press::Role::List {
                open: open.is_some(),
            },
            theme.text,
            Some(theme_message(Event::QuickPick(
                open.is_none().then_some(index),
            ))),
        )
        .round(8.0, -1.0)
        .closes(
            open.is_some()
                .then(|| theme_message(Event::QuickPick(None))),
        )
        .wrap(
            button(Space::new())
                .width(32)
                .height(32)
                .padding(0)
                .on_press(theme_message(Event::QuickPick(
                    open.is_none().then_some(index),
                )))
                .style(move |_, _| button::Style {
                    background: Some(shown.into()),
                    border: Border {
                        color: edge,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
        let line = row![
            swatch,
            column![
                text(backcord_iced_kit::i18n::tr(label))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
                text(backcord_iced_kit::i18n::tr(about))
                    .size(13)
                    .color(theme.secondary),
            ]
            .spacing(2)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let row: Element<'a, Message> = match open {
            Some((_, pad, code)) => column![
                line,
                form::colour_card(
                    theme,
                    ColourPad::new(*pad, |hsv| theme_message(Event::QuickHsv(hsv))),
                    form::field(theme, THEME_HEX, "#rrggbb", code)
                        .on_input(|text| theme_message(Event::QuickCode(text)))
                        .on_submit(theme_message(Event::QuickPick(None))),
                ),
            ]
            .spacing(10)
            .into(),
            None => line.into(),
        };
        self.glimpsed(Glimpse::Colour(index), row)
    }

    /// Settings' Performance: the title bar and the profiles' extras.
    pub(super) fn performance_page(self) -> Element<'a, Message> {
        self.appearance_page()
    }

    /// The editor: the name with Save and Cancel, what a new theme starts
    /// from, Dark, each colour's field, and Delete for a saved one.
    fn editor_view(self, editor: &'a Editor, starts_open: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::title(theme, backcord_iced_kit::i18n::tr("Themes"))];
        parts.extend([form::group([
            form::heading(
                theme,
                if editor.editing.is_some() {
                    backcord_iced_kit::i18n::tr("EDIT THEME")
                } else {
                    backcord_iced_kit::i18n::tr("NEW THEME")
                },
            ),
            row![
                form::field(
                    theme,
                    NAME,
                    backcord_iced_kit::i18n::tr("Name"),
                    &editor.name
                )
                .on_input(|name| theme_message(Event::Name(name)))
                .on_submit(theme_message(Event::Save)),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Save"),
                    Kind::Primary,
                    editor.valid().then(|| theme_message(Event::Save))
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Plain,
                    Some(theme_message(Event::Cancel))
                )
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        ])]);
        // Deleting a saved one stays at hand over its long list of colours.
        if editor.editing.is_some() {
            parts.push(form::buttons([action(
                theme,
                if editor.confirming {
                    backcord_iced_kit::i18n::tr("Delete it for good")
                } else {
                    backcord_iced_kit::i18n::tr("Delete theme")
                },
                Kind::Danger,
                Some(theme_message(Event::Delete)),
            )
            .small()
            .icon(
                self.cx
                    .look
                    .icon(Icon::Trash, 16, crate::theme::rgb(theme.on_danger)),
            )
            .into()]));
        }
        if let Some(origin) = &editor.origin {
            parts.push(match origin {
                Origin::Picture(made) => self.picture_made(made),
                Origin::Shared(_) => self.shared_note(),
            });
        } else if editor.editing.is_none() {
            let names: Vec<String> = palette::starts(&self.cx.themes.custom)
                .map(|start| start.name.to_owned())
                .collect();
            parts.push(form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("START FROM")),
                form::dropdown(
                    names,
                    Some(editor.start),
                    starts_open,
                    Message::Settings(SettingsEvent::Drop(Drop::Start)),
                    |index| theme_message(Event::Start(index)),
                )
                .view(self.cx.look),
            ]));
        }
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Dark"),
                editor.theme.dark,
                Some(theme_message(Event::Dark(!editor.theme.dark))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Drop-down lists draw dark to match.",
            ))
            .view(self.cx.look),
        );
        parts.push(form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("COLOURS")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Click a swatch to pick its colour, or type it as #rgb, #rrggbb or #rrggbbaa. The window shows a change as you make it.",
                ),
            ),
        ]));
        // Each part of the window with its colours: what each is called,
        // where it shows, its swatch and its code.
        for area in Area::ALL {
            let mut group = vec![form::heading(
                theme,
                backcord_iced_kit::i18n::tr(area.title()),
            )];
            for part in PARTS.iter().filter(|part| part.area == area) {
                let Some(index) = quick_index(part.name) else {
                    continue;
                };
                let Some((_, hex, wrong)) = editor.fields.get(index) else {
                    continue;
                };
                let shown = editor.theme.colour(index).map_or(Color::TRANSPARENT, color);
                let open = editor.picking == Some(index);
                let card = open.then(|| {
                    form::colour_card(
                        theme,
                        ColourPad::new(editor.hsv, |hsv| theme_message(Event::Hsv(hsv))),
                        form::field(theme, THEME_HEX, "#rrggbb", hex)
                            .on_input(move |text| theme_message(Event::Colour(index, text)))
                            .on_submit(theme_message(Event::Pick(None))),
                    )
                });
                let row = form::colour_row(
                    theme,
                    backcord_iced_kit::i18n::tr(part.label),
                    backcord_iced_kit::i18n::tr(part.about),
                    shown,
                    hex,
                    *wrong,
                    move |text| theme_message(Event::Colour(index, text)),
                    theme_message(Event::Pick((!open).then_some(index))),
                    card,
                    theme_message(Event::Pick(None)),
                );
                group.push(self.glimpsed(Glimpse::Colour(index), row));
                group.extend(self.reads(editor, part.name, index));
            }
            parts.push(form::group(group));
        }
        form::page(parts)
    }

    /// Under a text's colour in the editor, how well it reads where it does
    /// worst; too faint there, Make it readable.
    fn reads(self, editor: &Editor, name: &str, index: usize) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let (ground, ratio) = theme_reads::worst(&editor.theme, name)?;
        let ground = part(ground)?.label;
        // Rounded down, so one that isn't enough never says 4.5.
        let ratio = (ratio * 10.0).floor() / 10.0;
        if theme_reads::reads(ratio) {
            return Some(form::note(
                theme,
                backcord_iced_kit::i18n::t(format!("Contrast {ratio:.1}:1 at least.")),
            ));
        }
        Some(form::beside(
            form::note_in(
                backcord_iced_kit::i18n::t(format!(
                    "Hard to read on “{ground}”: contrast {ratio:.1}:1, where 4.5:1 reads well."
                )),
                theme.danger_text,
            ),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Make it readable"),
                Kind::Plain,
                Some(theme_message(Event::Readable(index))),
            )
            .small(),
        ))
    }
}

/// What a theme copied from another is called until it's named.
fn copy_name(name: &str) -> String {
    backcord_iced_kit::i18n::t(format!("{name} copy"))
}

/// How tall a theme's small window is.
const SMALL: f32 = 78.0;

/// A theme's small window, 78 px tall: the rail with three servers, the
/// sidebar's channels, two messages and the composer, in its colours.
pub(crate) fn preview<'a>(palette: &palette::Theme, width: f32) -> Element<'a, Message> {
    Element::new(SmallWindow {
        palette: *palette,
        width,
    })
}

/// [`preview`]'s boxes, drawn by one widget in one layer over the chat's
/// ground: each in a layer of its own, a page of tiles had over a hundred.
struct SmallWindow {
    palette: palette::Theme,
    width: f32,
}

impl SmallWindow {
    /// What it's made of, from its corner, each over those before it: where,
    /// in which colour, how round.
    fn boxes(&self) -> Vec<(Rectangle, Color, f32)> {
        let palette = &self.palette;
        let [rail, sidebar, chat, raised, accent, ink, muted] = [
            palette.rail,
            palette.sidebar,
            palette.chat,
            palette.raised,
            palette.accent,
            palette.text,
            palette.muted,
        ]
        .map(color);
        let at = |x: f32, y: f32, width: f32, height: f32| Rectangle {
            x,
            y,
            width,
            height,
        };
        let mut boxes = vec![
            (at(0.0, 0.0, self.width, SMALL), chat, 6.0),
            (at(0.0, 0.0, 16.0, SMALL), rail, 0.0),
        ];
        for index in 0..3 {
            let (colour, radius) = if index == 0 {
                (accent, 3.0)
            } else {
                (raised, 5.0)
            };
            let y = 6.0 + index as f32 * 13.0;
            boxes.push((at(3.0, y, 10.0, 10.0), colour, radius));
        }
        boxes.push((at(16.0, 0.0, 38.0, SMALL), sidebar, 0.0));
        for index in 0..4 {
            let long = if index == 1 {
                24.0
            } else {
                18.0 + (index % 2) as f32 * 4.0
            };
            let colour = if index == 1 { ink } else { muted };
            let y = 8.0 + index as f32 * 11.0;
            boxes.push((at(22.0, y, long, 4.0), colour, 2.0));
        }
        let room = self.width - 66.0;
        for index in 0..2 {
            let y = 8.0 + index as f32 * 22.0;
            let first = index == 0;
            let avatar = if first { accent } else { muted };
            boxes.push((at(60.0, y, 10.0, 10.0), avatar, 5.0));
            let name = if first { 22.0 } else { 16.0 };
            boxes.push((at(74.0, y + 1.0, name, 4.0), ink, 2.0));
            let words = (room - 14.0).min(if first { 52.0 } else { 40.0 });
            boxes.push((at(74.0, y + 8.0, words, 3.0), muted, 1.5));
        }
        boxes.push((at(60.0, SMALL - 18.0, room, 12.0), raised, 4.0));
        let send = 60.0 + room - 10.0;
        boxes.push((at(send, SMALL - 18.0, 6.0, 6.0), accent, 3.0));
        boxes
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for SmallWindow {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(SMALL))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, SMALL)
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        let fill = |renderer: &mut Renderer, (at, colour, radius): (Rectangle, Color, f32)| {
            let at = at + Vector::new(bounds.x, bounds.y);
            if at.intersects(&seen) {
                let quad = renderer::Quad {
                    bounds: at,
                    border: crate::style::round(radius),
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad, colour);
            }
        };
        let mut boxes = self.boxes().into_iter();
        if let Some(ground) = boxes.next() {
            fill(renderer, ground);
        }
        renderer.with_layer(seen, |renderer| {
            for each in boxes {
                fill(renderer, each);
            }
        });
    }
}

impl<'a> Page<'a> {
    /// Appearance's corner roundness: every window's corners, from square
    /// to rounder than drawn; circles and pills have `round_slider`.
    pub(super) fn corners_slider(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let value = u32::from(
            self.cx
                .layout
                .prefs
                .corners
                .unwrap_or(crate::layout::CORNERS),
        );
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::Corners(
                value, done,
            )))
        };
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Corner roundness"),
                value,
                200,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Panels, cards, buttons and menus: 0 square, 100 as drawn, 200 rounder.",
                ),
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Appearance's roundness of what's round: avatars, status dots, pills,
    /// server icons in the list and in folders, from square to round.
    pub(super) fn round_slider(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let value = u32::from(self.cx.layout.prefs.round.unwrap_or(100));
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::Round(value, done)))
        };
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Roundness of avatars and icons"),
                value,
                100,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Avatars, server icons, status dots and switches: 0 square, 100 round.",
                ),
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Appearance's window corners: their radius, cut by the desktop while
    /// BACKCORD draws its own title bar, and as the nearest of Windows 11's
    /// square, small and round with Windows' frame. Unset, as Windows draws
    /// them: round with its title bar, square without.
    pub(super) fn window_corners_slider(self) -> Element<'a, Message> {
        if !cfg!(windows) {
            return Space::new().into();
        }
        let theme = self.cx.look.theme;
        let drawn = if self.cx.own_title_bar { 0 } else { 8 };
        let value = u32::from(self.cx.layout.prefs.window_corners.unwrap_or(drawn));
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::WindowCorners(
                value, done,
            )))
        };
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Window corner roundness"),
                value,
                crate::window_bar::WINDOW_CORNERS,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .unit("px")
            .view(theme),
            form::note(
                theme,
                if self.cx.own_title_bar {
                    backcord_iced_kit::i18n::tr(
                        "0 square, 16 roundest. Square while the window is maximized or full screen.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "As Windows 11 draws them: 0 square, 4 a little round, 8 round.",
                    )
                },
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Black Glass's "Glass opacity" and "Blur" sliders: how dark its glass
    /// is over the desktop, and how the desktop is blurred under it.
    fn glass_controls(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        // As it's typed, which may be under the least it draws at.
        let value = u32::from(
            prefs
                .glass_opacity
                .unwrap_or_else(|| crate::look_extras::glass_opacity(prefs)),
        );
        let blur = u32::from(crate::look_extras::glass_blur(prefs));
        let blur_pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::GlassBlur(
                value, done,
            )))
        };
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::GlassOpacity(
                value, done,
            )))
        };
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Glass opacity"),
                value,
                u32::from(crate::look_extras::GLASS_MOST),
                move |value| pref(value, false),
            )
            .on_release(pref(
                value.max(u32::from(crate::look_extras::GLASS_LEAST)),
                true,
            ))
            .typed(move |value| pref(value, true))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "How solid Black Glass's grounds are over your desktop. Menus and dialogs stay solid.",
                ),
            ),
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Glass blur"),
                blur,
                100,
                move |value| blur_pref(value, false),
            )
            .on_release(blur_pref(blur, true))
            .typed(move |value| blur_pref(value, true))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "0 shows the desktop sharp. Above 0, Windows' Acrylic blurs it, always at the same strength (Windows lets no app change it); the slider sets how much of that blur shows through the glass, from barely at 1 to a light, frosted look at 100.",
                ),
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Appearance's "Neon ring intensity": how strong the soft glow around
    /// the speaking rings and the call's speaking tiles is, 0 for none.
    pub(super) fn neon_glow_slider(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let value = u32::from(self.cx.layout.prefs.ring_glow());
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::NeonGlow(
                value, done,
            )))
        };
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Neon ring intensity"),
                value,
                100,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Around the rings of those speaking and their tiles in a call.",
                ),
            ),
        ]
        .spacing(8)
        .into()
    }

    /// Themes' Dynamic Island switch.
    fn island_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.island == Some(true);
        switch(
            backcord_iced_kit::i18n::tr("Dynamic Island"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::Island(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr(
            "A pill at the top with the call's buttons and Spotify's player, while you're in a call or Spotify plays.",
        ))
        .view(self.cx.look)
    }

    /// The title bar's performance readout switch.
    fn perf_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.perf_bar != Some(false);
        switch(
            backcord_iced_kit::i18n::tr("Performance in the Title Bar"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::PerfBar(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr(
            "Shows how much processor, memory and graphics card BACKCORD itself is using, updated every second.",
        ))
        .view(self.cx.look)
    }

    /// The Dynamic Island's look, while it's on: its style, sliders and
    /// colours.
    fn island_look(self) -> Vec<Element<'a, Message>> {
        use super::pages::Pref;
        use crate::island;
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let pref = |pref| Message::Settings(SettingsEvent::Pref(pref));
        let mut group: Vec<Element<'a, Message>> = Vec::new();
        let slider = |label: &'static str,
                      value: Option<u8>,
                      default: u8,
                      most: u32,
                      make: fn(u32, bool) -> Pref| {
            let value = u32::from(value.unwrap_or(default));
            crate::controls::slider(label, value, most, move |value| pref(make(value, false)))
                .on_release(pref(make(value, true)))
                .typed(move |value| pref(make(value, true)))
                // Few pixels go one by one: by five, the border's four had
                // only its ends.
                .step(if most < 100 { 1 } else { 5 })
                // The pill's corners and border are in pixels.
                .unit(if most < 100 { "px" } else { "%" })
                .view(theme)
        };
        let style = usize::from(prefs.island_style.unwrap_or(0).min(1));
        group.push(crate::controls::choices(
            theme,
            &[
                backcord_iced_kit::i18n::tr("Glass"),
                backcord_iced_kit::i18n::tr("OLED"),
            ],
            style,
            move |style| pref(Pref::IslandStyle(style)),
        ));
        if style == 0 {
            group.push(slider(
                backcord_iced_kit::i18n::tr("Glass opacity"),
                prefs.island_opacity,
                island::OPACITY,
                100,
                Pref::IslandOpacity,
            ));
        }
        group.extend([
            slider(
                backcord_iced_kit::i18n::tr("Glow intensity"),
                prefs.island_glow,
                island::GLOW,
                100,
                Pref::IslandGlow,
            ),
            column![
                slider(
                    backcord_iced_kit::i18n::tr("Glow speed"),
                    prefs.island_speed,
                    island::SPEED,
                    100,
                    Pref::IslandSpeed,
                ),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "How fast the glow goes round the island. It moves on the island itself, not in the preview.",
                    ),
                ),
            ]
            .spacing(6)
            .into(),
            slider(
                backcord_iced_kit::i18n::tr("Corner radius (px)"),
                prefs.island_radius,
                island::RADIUS,
                22,
                Pref::IslandRadius,
            ),
            slider(
                backcord_iced_kit::i18n::tr("Border thickness (px)"),
                prefs.island_border,
                island::BORDER,
                4,
                Pref::IslandBorder,
            ),
            swatches(
                theme,
                backcord_iced_kit::i18n::tr("Glow colour"),
                theme.accent,
                &island::GLOWS,
                prefs.island_color,
                |colour| pref(Pref::IslandColor(colour)),
            ),
            swatches(
                theme,
                backcord_iced_kit::i18n::tr("Text and icon colour"),
                Color::WHITE,
                &island::INKS,
                prefs.island_ink,
                |colour| pref(Pref::IslandInk(colour)),
            ),
        ]);
        // Each row with the preview of the island while it changes: the
        // style, the glass's opacity while it's glass, then the rest.
        let rows = [0, 1, 2, 3, 4, 5, 6, 7]
            .into_iter()
            .filter(|row| *row != 1 || style == 0);
        group
            .into_iter()
            .zip(rows)
            .map(|(part, row)| self.glimpsed(Glimpse::Island(row), part))
            .collect()
    }

    /// Appearance's "Use the system title bar", where BACKCORD can draw its
    /// own: the desktop's way until it's chosen.
    /// Themes' "Phoenix animations", above the neon rings: the window's animations on
    /// the timings of Discord's Phoenix client (`widgets::motion::Kind`).
    fn phoenix_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.phoenix_animations.unwrap_or(true);
        switch(
            backcord_iced_kit::i18n::tr("Phoenix animations"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::PhoenixAnimations(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("Popups and Settings move with the timings of Discord's Phoenix client, and the server list as its own does. Off, BACKCORD's own. Not shown in the preview."))
        .view(self.cx.look)
    }

    /// Glow and motion's "Animate menus and pages", on unless turned off.
    fn menu_motion_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.menu_motion.unwrap_or(true);
        switch(
            backcord_iced_kit::i18n::tr("Animate menus and pages"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::MenuMotion(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("Right-click menus, dropdown lists, tooltips and Settings' pages come in with a move of about a tenth of a second. They can be clicked from the first frame."))
        .view(self.cx.look)
    }

    /// Glow and motion's "Animation speed": Calm, Normal or Quick.
    fn motion_speed_choice(self) -> Element<'a, Message> {
        use backcord_iced_kit::{i18n::tr, widgets::motion::Speed};
        let theme = self.cx.look.theme;
        let speed = Speed::at(self.cx.layout.prefs.motion_speed);
        let place = Speed::ALL.iter().position(|each| *each == speed);
        // With Reduce motion nothing moves, at any speed.
        let still = self.cx.layout.prefs.reduce_motion == Some(true);
        let names = [tr("Calm"), tr("Normal"), tr("Quick")];
        let place = place.unwrap_or(1);
        let choices = if still {
            crate::controls::choices_off(theme, &names, place)
        } else {
            crate::controls::choices(theme, &names, place, |place| {
                Message::Settings(SettingsEvent::Pref(super::pages::Pref::MotionSpeed(
                    place as u8,
                )))
            })
        };
        form::note_name(tr("Animation speed"));
        column![
            text(tr("Animation speed"))
                .size(16)
                .color(if still { theme.muted } else { theme.text }),
            choices,
            text(tr("How long popups, menus, lists and pages take to move. Scrolling keeps its own speed, and Reduce motion goes before it."))
                .size(13)
                .color(theme.muted),
        ]
        .spacing(8)
        .into()
    }

    /// Glow and motion's "Reduce motion": every animation shows at once.
    fn reduce_motion_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.reduce_motion == Some(true);
        switch(
            backcord_iced_kit::i18n::tr("Reduce motion"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::ReduceMotion(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("Popups, Settings, panels and scrolling show at once, with no animation. It goes before Phoenix animations."))
        .view(self.cx.look)
    }

    /// Themes' "Speaking lights in profile colours", under the neon rings:
    /// the ring and glow of those speaking, in voice channels and calls, in
    /// each one's profile colours rather than green (`call::lights`).
    fn avatar_glow_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.avatar_glow == Some(true);
        switch(
            backcord_iced_kit::i18n::tr("Speaking lights in profile colours"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::AvatarGlow(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("The ring and edge of those speaking take their profile's gradient or colour, with neon light."))
        .view(self.cx.look)
    }

    /// Themes' "Flaming buttons", last in Glow and motion: the call dock's
    /// and the account's buttons in pixel-art fire (`widgets::flames`).
    fn flaming_switch(self) -> Element<'a, Message> {
        let on = self.cx.layout.prefs.flaming_buttons.unwrap_or(false);
        switch(
            backcord_iced_kit::i18n::tr("Flaming buttons"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::FlamingButtons(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("The buttons of the call and of your account, at the bottom left, burn in pixel-art flames, taller under the pointer, and Backy, our mascot, burns beside the call's noise suppression. They hold still while animations don't play or BACKCORD is minimized."))
        .view(self.cx.look)
    }

    /// Themes' "Neon icons and text", after Flaming buttons: the account
    /// card's and the call bar's icons and the call's status in a soft,
    /// still neon glow of their own colours, its strength under it while
    /// it's on.
    fn neon_icons_switch(self) -> Element<'a, Message> {
        let prefs = &self.cx.layout.prefs;
        let on = prefs.neon_icons_on();
        let toggle = switch(
            backcord_iced_kit::i18n::tr("Neon icons and text"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::NeonIcons(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("The icons of the call and of your account at the bottom left, the call's status and the call's buttons glow softly in their own colours, like neon. The glow is still."))
        .view(self.cx.look);
        if !on {
            return toggle;
        }
        let value = u32::from(prefs.neon_icons_level());
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::NeonIconsGlow(
                value, done,
            )))
        };
        let mono = prefs.neon_icons_mono.unwrap_or(false);
        let mut rows = column![
            toggle,
            crate::controls::choices(
                self.cx.look.theme,
                &[
                    backcord_iced_kit::i18n::tr("Own colours"),
                    backcord_iced_kit::i18n::tr("One colour"),
                ],
                usize::from(mono),
                |chosen| {
                    Message::Settings(SettingsEvent::Pref(super::pages::Pref::NeonIconsMono(
                        chosen == 1,
                    )))
                },
            ),
        ]
        .spacing(12);
        if mono {
            rows = rows.push(self.neon_colour(false, prefs.neon_icons_colour));
        }
        rows.push(
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Neon icon intensity"),
                value,
                100,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .view(self.cx.look.theme),
        )
        .into()
    }

    /// A neon glow's colour, under its Monochrome or One colour: the
    /// theme's accent, then each of [`NEON_COLOURS`], the one chosen
    /// ringed, and its hex, which takes any colour. Avatar neon's (`avatar`)
    /// or Neon icons and text's.
    fn neon_colour(self, avatar: bool, chosen: Option<u32>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let pick = move |colour| {
            Message::Settings(SettingsEvent::Pref(if avatar {
                super::pages::Pref::AvatarNeonColour(colour)
            } else {
                super::pages::Pref::NeonIconsColour(colour)
            }))
        };
        let shown = match &self.s.neon_hex {
            Some((which, typed)) if *which == avatar => typed.clone(),
            _ => format!(
                "#{:06X}",
                chosen.unwrap_or_else(|| crate::theme::rgb(theme.accent))
            ),
        };
        let wrong = hex_colour(&shown).is_none();
        let ground = if wrong {
            Color {
                a: 0.16,
                ..theme.danger
            }
        } else {
            theme.sunken
        };
        let field = iced::widget::text_input("#RRGGBB", &shown)
            .on_input(move |typed| {
                Message::Settings(SettingsEvent::Pref(super::pages::Pref::NeonHex(
                    avatar, typed,
                )))
            })
            .size(14)
            .padding(8)
            .width(116)
            .style(crate::controls::field_style(theme, ground, true));
        column![
            swatches(
                theme,
                backcord_iced_kit::i18n::tr(if avatar {
                    "Avatar neon colour"
                } else {
                    "Neon icon colour"
                }),
                theme.accent,
                &NEON_COLOURS,
                // A colour typed that's also a swatch rings it.
                chosen,
                pick,
            ),
            row![
                text(backcord_iced_kit::i18n::tr("Hex colour"))
                    .size(14)
                    .color(theme.secondary),
                field
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(8)
        .into()
    }

    /// Themes' "Avatar neon", after Neon icons and text: a soft still halo
    /// round the call tiles' avatars; while it's on, its colour (the
    /// theme's accent, or the avatar's own round its edge) and its own
    /// intensity under it.
    fn avatar_neon_switch(self) -> Element<'a, Message> {
        let prefs = &self.cx.layout.prefs;
        let on = prefs.avatar_neon.unwrap_or(false);
        let toggle = switch(
            backcord_iced_kit::i18n::tr("Avatar neon"),
            on,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::AvatarNeon(!on),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("A soft neon glow round the avatars on the call's tiles, in one colour or in the avatar's own, each side as that side of the picture. The glow is still."))
        .view(self.cx.look);
        if !on {
            return toggle;
        }
        let theme = self.cx.look.theme;
        let mono = prefs.avatar_neon_mono.unwrap_or(false);
        let value = u32::from(
            prefs
                .avatar_neon_glow
                .unwrap_or(crate::avatar_neon::DEFAULT),
        );
        let pref = |value, done| {
            Message::Settings(SettingsEvent::Pref(super::pages::Pref::AvatarNeonGlow(
                value, done,
            )))
        };
        let mut rows = column![
            toggle,
            crate::controls::choices(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("From the avatar"),
                    backcord_iced_kit::i18n::tr("Monochrome"),
                ],
                usize::from(mono),
                |chosen| {
                    Message::Settings(SettingsEvent::Pref(super::pages::Pref::AvatarNeonMono(
                        chosen == 1,
                    )))
                },
            ),
        ]
        .spacing(12);
        if mono {
            rows = rows.push(self.neon_colour(true, prefs.avatar_neon_colour));
        }
        rows.push(
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Avatar neon intensity"),
                value,
                100,
                move |value| pref(value, false),
            )
            .on_release(pref(value, true))
            .typed(move |value| pref(value, true))
            .view(theme),
        )
        .into()
    }

    pub(super) fn title_bar_switch(self) -> Element<'a, Message> {
        if !crate::window_bar::offered() {
            return Space::new().into();
        }
        let system = !self.cx.own_title_bar;
        switch(
            backcord_iced_kit::i18n::tr("Use the system title bar"),
            system,
            Some(Message::Settings(SettingsEvent::Pref(
                super::pages::Pref::SystemTitleBar(!system),
            ))),
        )
        .description(backcord_iced_kit::i18n::tr("Your desktop draws the window's title bar and buttons, as on its other windows. Off, BACKCORD draws its own."))
        .view(self.cx.look)
    }
}

/// The colours a neon glow offers after the theme's accent: red, orange,
/// yellow, green, cyan, blue, purple, pink and white (0xRRGGBB).
pub(super) const NEON_COLOURS: [u32; 9] = [
    0xFF3B3B, 0xFF8A1F, 0xFFE01F, 0x39FF6A, 0x1FE8FF, 0x2F7BFF, 0xA83BFF, 0xFF3BC4, 0xFFFFFF,
];

/// A colour as a hex field has it, `#RRGGBB` or `RRGGBB`; none for
/// anything else.
pub(super) fn hex_colour(typed: &str) -> Option<u32> {
    let digits = typed.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

/// A row of colours to choose from, under its label: `first`, which is none
/// chosen, then each of `colours` (0xRRGGBB); the one chosen ringed.
fn swatches<'a>(
    theme: &backcord_iced_kit::theme::Theme,
    label: &'a str,
    first: Color,
    colours: &[u32],
    chosen: Option<u32>,
    choose: impl Fn(Option<u32>) -> Message,
) -> Element<'a, Message> {
    let ring = theme.text;
    let swatch = |words: String, fill: Color, lit: bool, message: Message| {
        crate::widgets::press::press(
            words,
            crate::widgets::press::Role::Option { chosen: lit },
            theme.text,
            Some(message.clone()),
        )
        .round(11.0, -1.0)
        .wrap(
            button(Space::new().width(22).height(22))
                .padding(0)
                .on_press(message)
                .style(move |_, _| iced::widget::button::Style {
                    background: Some(fill.into()),
                    border: Border {
                        color: if lit {
                            ring
                        } else {
                            Color::from_rgba(0.5, 0.5, 0.5, 0.4)
                        },
                        width: if lit { 2.0 } else { 1.0 },
                        radius: 11.0.into(),
                    },
                    ..Default::default()
                }),
        )
    };
    let mut row = row![swatch(
        format!("{label}: {}", backcord_iced_kit::i18n::tr("Default")),
        first,
        chosen.is_none(),
        choose(None)
    )]
    .spacing(8);
    for colour in colours {
        let fill = Color::from_rgb8((colour >> 16) as u8, (colour >> 8) as u8, *colour as u8);
        row = row.push(swatch(
            format!("{label}: #{colour:06x}"),
            fill,
            chosen == Some(*colour),
            choose(Some(*colour)),
        ));
    }
    column![
        text(label).size(14).font(MEDIUM).color(theme.secondary),
        row
    ]
    .spacing(8)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The small window as it was once made: each box a widget, in a layer of
    /// its own.
    fn preview_in_layers<'a>(palette: &palette::Theme, width: f32) -> Element<'a, Message> {
        let c = |colour| color(colour);
        let (rail, sidebar, chat, raised, accent, ink, muted) = (
            c(palette.rail),
            c(palette.sidebar),
            c(palette.chat),
            c(palette.raised),
            c(palette.accent),
            c(palette.text),
            c(palette.muted),
        );
        let blob = |w: f32, h: f32, colour: Color, radius: f32| -> Element<'a, Message> {
            container(Space::new())
                .width(w)
                .height(h)
                .style(move |_| crate::style::rounded(colour, radius))
                .into()
        };
        let mut layers = stack![blob(width, 78.0, chat, 6.0)];
        layers = layers.push(blob(16.0, 78.0, rail, 0.0));
        for index in 0..3 {
            let (colour, radius) = if index == 0 {
                (accent, 3.0)
            } else {
                (raised, 5.0)
            };
            layers = layers.push(placed(
                blob(10.0, 10.0, colour, radius),
                3.0,
                6.0 + index as f32 * 13.0,
            ));
        }
        layers = layers.push(placed(blob(38.0, 78.0, sidebar, 0.0), 16.0, 0.0));
        for index in 0..4 {
            let w = if index == 1 {
                24.0
            } else {
                18.0 + (index % 2) as f32 * 4.0
            };
            let colour = if index == 1 { ink } else { muted };
            layers = layers.push(placed(
                blob(w, 4.0, colour, 2.0),
                22.0,
                8.0 + index as f32 * 11.0,
            ));
        }
        let room = width - 66.0;
        for index in 0..2 {
            let y = 8.0 + index as f32 * 22.0;
            let first = index == 0;
            layers = layers
                .push(placed(
                    blob(10.0, 10.0, if first { accent } else { muted }, 5.0),
                    60.0,
                    y,
                ))
                .push(placed(
                    blob(if first { 22.0 } else { 16.0 }, 4.0, ink, 2.0),
                    74.0,
                    y + 1.0,
                ))
                .push(placed(
                    blob(
                        (room - 14.0).min(if first { 52.0 } else { 40.0 }),
                        3.0,
                        muted,
                        1.5,
                    ),
                    74.0,
                    y + 8.0,
                ));
        }
        layers = layers
            .push(placed(blob(room, 12.0, raised, 4.0), 60.0, 78.0 - 18.0))
            .push(placed(
                blob(6.0, 6.0, accent, 3.0),
                60.0 + room - 10.0,
                78.0 - 18.0,
            ));
        container(layers.width(width).height(78))
            .clip(true)
            .style(|_| iced::widget::container::Style {
                border: crate::style::round(6),
                ..Default::default()
            })
            .into()
    }

    /// The one widget draws the very pixels its boxes drew in their layers,
    /// between whole pixels too and cut by a page's edge.
    #[test]
    fn a_themes_small_window_is_the_same_pixel_for_pixel() {
        let drawn = |shown: Element<'static, Message>, cut: f32| {
            let placed = container(shown).padding(iced::Padding {
                top: 5.6,
                left: 7.3,
                ..iced::Padding::ZERO
            });
            // As in a page: it cuts what it shows, and leaves it its height.
            let page = iced::widget::scrollable(placed).height(cut).direction(
                iced::widget::scrollable::Direction::Vertical(crate::widgets::no_bar()),
            );
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                Size::new(260.0, 100.0),
                page,
            );
            crate::tests::drawn(&mut ui)
        };
        for built_in in palette::BUILT_IN.iter().step_by(4) {
            for (width, cut) in [(134.0, 100.0), (171.4, 41.3), (230.0, 72.0)] {
                let now = drawn(preview(&built_in.theme, width), cut);
                let once = drawn(preview_in_layers(&built_in.theme, width), cut);
                assert!(now == once, "{} at {width}, cut at {cut}", built_in.id);
                let first = &now.2[..4];
                assert!(
                    now.2.chunks_exact(4).any(|pixel| pixel != first),
                    "{} draws nothing",
                    built_in.id
                );
            }
        }
    }
}
