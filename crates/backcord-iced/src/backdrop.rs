//! Appearance's custom background: a picture chosen from disk, copied
//! into BACKCORD's data folder, drawn under the whole window, whose grounds
//! (rail, lists, panels, chat, stage) let it through as its opacity says
//! while text, menus and controls stay solid. It takes no clicks. Its blur is made once, off the UI
//! thread, as the picture loads or the blur's slider is let go of; where
//! it's cut to fill the window is a point dragged in its preview in
//! Appearance. BACKDOOR brings one of its own, built in, until the person
//! chooses another or removes it. See "Custom background" in
//! docs/themes.md.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use backcord_iced_kit::widgets::frost::Glass;
use iced_wgpu::glass::Taken;

use iced::{
    Alignment, Border, ContentFit, Element, Length, Point, Rectangle, Size, Task,
    advanced::image::Handle,
    mouse,
    widget::{column, container, image, mouse_area, responsive, row, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    form,
    moving::Moving,
    pictures::Icon,
};

/// Its defaults: the grounds a third see-through, no blur, cut at its
/// middle.
pub const OPACITY: u8 = 35;
pub const BLUR: u8 = 0;
pub const FOCUS: u8 = 50;
/// The preview's width in Appearance; its height has the window's shape.
pub const PREVIEW: f32 = 420.0;
/// The largest it's decoded at, and at with a blur, which hides detail.
const SHARP: (u32, u32) = (2560, 1440);
const BLURRED: (u32, u32) = (1280, 720);
/// The file's name in the data folder, before its extension.
pub(crate) const FILE: &str = "backdrop";
/// BACKDOOR's own background, and what stands for its file: no path of a
/// picture has a colon there.
const BUILT_IN: &str = "built-in:backdoor";
static BUILT_IN_PICTURE: &[u8] =
    include_bytes!("../../../packaging/themes/backdoor-background.png");

/// The picture as made, and the drag in its preview.
#[derive(Default)]
pub struct Backdrop {
    shown: Option<Shown>,
    /// The file that couldn't be read as a picture, so its preview says so
    /// instead of loading for ever.
    unreadable: Option<String>,
    /// The theme's own picture is being made.
    asked: bool,
    /// The pointer over the preview, and where a drag started with the
    /// focus then.
    pointer: Option<Point>,
    grab: Option<(Point, (f32, f32))>,
    /// The blurred copy frosted menus show, and how many were made.
    glass: Option<Arc<Glass>>,
    /// The copy profile cards show, blurred as their own slider says.
    profile_glass: Option<Arc<Glass>>,
    /// The background blurred for the window's own panels, with the file
    /// and blur it was made for.
    panel_glass: Option<(String, u8, Arc<Glass>)>,
    /// The window was taken anew: profile cards' glass is made from it too.
    retaken: bool,
    made_glass: u64,
    /// The window's size the glass was taken at, in the window's units.
    glass_window: Size,
    /// The window taken, small and sharp, so a new blur is made from it
    /// without taking it again: its size and pixels.
    sample: Option<(u32, u32, Arc<Vec<u8>>)>,
    /// The window is being drawn without what's over it, for the glass.
    pub capturing: bool,
    /// Something was open over the window at the last message.
    pub covered: bool,
    /// The color theme under the window, while one is on: the background
    /// gives way to it, and is let go of meanwhile.
    pub blend: Option<crate::colour_theme::Painted>,
    /// A color theme took the background's place: it's made again once
    /// that goes.
    veiled: bool,
    /// Which of the person's own is being made to move, counted, so one
    /// replaced meanwhile isn't taken; the DM home's icon's, and it.
    moves: u64,
    icon_moves: u64,
    icon: Option<Moving>,
    /// How many times a background or an icon was chosen or taken away, or a
    /// look imported: an import begun before gives way to it. Counted as the file is chosen,
    /// before it's copied, off the window's thread.
    choices: Arc<AtomicU64>,
    /// The wallpaper of the server entered (`server_wallpapers.rs`), or none
    /// for the usual background, whose picture is being made, and which ask
    /// of those it is; then it made, until the veil is down.
    going: Option<Option<String>>,
    heres: u64,
    next: Option<Next>,
    /// The server's own that couldn't be read: the usual one shows there.
    bad_here: Option<String>,
}

/// A background made before it shows: the server's own it is, if it's one,
/// its picture, if there's any, and the panels' blurred copy with its blur.
#[derive(Debug)]
struct Next {
    here: Option<String>,
    shown: Option<Shown>,
    panel: Option<Panel>,
}

/// The background blurred for the panels: the blur, its size and pixels.
type Panel = (u8, (u32, u32, Vec<u8>));

/// The picture as made: its file and blur, and its size.
#[derive(Clone, Debug)]
pub struct Shown {
    file: String,
    blur: u8,
    width: u32,
    height: u32,
    /// Its still; none once it moves, which shows its own pictures from
    /// then on ([`Shown::let_go_of_still`]).
    handle: Option<Handle>,
    /// Its pictures played forth and back, once they're made, for a GIF or
    /// a video.
    moving: Option<Moving>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Choose image, and the file chosen copied in, or why it wasn't.
    Pick,
    Picked(Option<Result<String, String>>),
    /// The theme's own background written as a file of the person's, for
    /// their theme of this id, and its point ([`keep_built_in`]).
    Kept(String, Result<String, String>, (Option<u8>, Option<u8>)),
    Remove,
    /// The era themes' wallpapers' folder opened, made if it isn't there.
    EraWallpapers,
    /// The picture made for a file and blur, or none when it can't be read.
    Made(String, u8, Option<Shown>),
    /// The background's pictures ready to play, or none for a still; and
    /// the DM home's icon's.
    Moves(u64, Option<Moving>),
    IconMoves(u64, Option<Moving>),
    /// The sliders, and whether let go of.
    Blur(u32, bool),
    Opacity(u32, bool),
    /// The pointer over the preview, pressed on it, let go or gone.
    Move(Point),
    Press,
    Release,
    /// Menus' and dialogs' opacity and blur, and whether let go of; the
    /// frosted copy made for a file and blur.
    MenuOpacity(u32, bool),
    MenuBlur(u32, bool),
    Glassed(u8, Option<Made>, Size),
    /// Profile cards' blur, and whether let go of; their copy made for a
    /// blur, its size and pixels.
    ProfileBlur(u32, bool),
    ProfileGlassed(u8, Option<(u32, u32, Vec<u8>)>),
    /// The panels' blur, and whether let go of; the background made for a
    /// file and that blur, its size and pixels.
    PanelBlur(u32, bool),
    PanelMade(String, u8, Option<(u32, u32, Vec<u8>)>),
    /// The window as drawn without what's over it, for the glass, when the
    /// CPU draws.
    Shot(iced::window::Screenshot),
    /// The frame without what's over the window was drawn, and its small
    /// copy, if it could be read.
    Drawn,
    Taken(Option<Taken>),
    /// The DM home's picture: Choose image, the file copied in, Reset.
    /// A server's own wallpaper: Choose image for the server of this id, the
    /// file copied in, its Remove, and the background made for the place
    /// just entered, with the panels' copy.
    PickHere(String),
    HerePicked(String, Option<Result<String, String>>),
    RemoveHere(String),
    HereMade(u64, Option<Shown>, Option<Panel>),
    PickIcon,
    IconPicked(Option<Result<String, String>>),
    ResetIcon,
    /// An imported look's background point, after its picture.
    Focus(Option<u8>, Option<u8>),
    /// An imported look's color theme, after its picture.
    ColourTheme(backcord_core::theme::blend::Blend),
    /// A look imported with the theme of this id: its pictures decoded, then
    /// written beside where they go, each if there was one.
    LookImport(String, Arc<serde_json::Value>),
    LookRead(Import, Arc<LookBytes>),
    LookPlaced(Import, Arc<LookFiles>),
    /// Performance's "Blur effects": every blur off, or each on again.
    BlurEffects(bool),
    /// Back on a built-in theme: no background but the theme's own, the
    /// menus' glass and the DM home's picture as they first were.
    ResetLook,
    /// Themes' Reset of its transparency and blur: the menus' and profile
    /// cards' sliders as they first were.
    ResetMenus,
    /// Themes' Reset of the background: its sliders and the part of the
    /// picture shown as they first were; the person's picture stays, and
    /// the theme's own comes back if it was removed.
    ResetBackground,
}

fn message(event: Event) -> Message {
    Message::Backdrop(event)
}

/// What choosing a built-in theme sends: the look it came with.
pub fn reset_look() -> Message {
    message(Event::ResetLook)
}

/// What Appearance chose: the file, its focus (0 to 1 across and down),
/// blur and opacity (0 to 100).
struct Chosen<'a> {
    file: &'a str,
    focus: (f32, f32),
    blur: u8,
    opacity: u8,
}

/// Whether the theme's own background is the one to show: the theme has
/// one, the person removed none and chose none, and nothing they turned on
/// (a color theme, Animated Background, Nitro Client Themes, Window
/// Material) goes there.
pub fn built_in(prefs: &crate::layout::Prefs) -> bool {
    prefs.defaults.backdrop
        && prefs.backdrop_off != Some(true)
        && prefs.backdrop.as_deref().is_none_or(str::is_empty)
        && !crate::colour_theme::on(prefs)
        && !crate::shader_background::on(prefs)
        && crate::look_extras::nitro(prefs).is_none()
        && crate::look_extras::material(prefs).is_none()
}

/// How far the theme's own background shows through the grounds; a
/// picture of the person's own keeps [`OPACITY`].
fn built_in_opacity(prefs: &crate::layout::Prefs) -> Option<u8> {
    prefs.defaults.backdrop_opacity.filter(|_| built_in(prefs))
}

/// The background's file: that of the server open, else the person's own,
/// else the theme's.
fn shown_file(prefs: &crate::layout::Prefs) -> Option<&str> {
    if prefs.backdrop_here.is_some() {
        return prefs.backdrop_here.as_deref();
    }
    usual_file(prefs)
}

/// [`shown_file`] in a server with none of its own.
fn usual_file(prefs: &crate::layout::Prefs) -> Option<&str> {
    if built_in(prefs) {
        return Some(BUILT_IN);
    }
    prefs.backdrop.as_deref().filter(|file| !file.is_empty())
}

/// Whether Appearance has a background to set, with its sliders.
pub fn pictured(prefs: &crate::layout::Prefs) -> bool {
    chosen(prefs).is_some()
}

fn chosen(prefs: &crate::layout::Prefs) -> Option<Chosen<'_>> {
    if crate::colour_theme::on(prefs) {
        return None;
    }
    let file = shown_file(prefs)?;
    // The part dragged to and the theme's own opacity are the usual one's.
    let here = prefs.backdrop_here.is_some();
    let unit = |value: Option<u8>| {
        let value = value.filter(|_| !here).unwrap_or(FOCUS);
        f32::from(value.min(100)) / 100.0
    };
    Some(Chosen {
        file,
        focus: (unit(prefs.backdrop_x), unit(prefs.backdrop_y)),
        blur: prefs.backdrop_blur.unwrap_or(BLUR).min(100),
        opacity: prefs
            .backdrop_opacity
            .or(built_in_opacity(prefs).filter(|_| !here))
            .unwrap_or(OPACITY)
            .min(100),
    })
}

/// The background and the DM home's icon, made as BACKCORD starts.
pub fn start(app: &mut App) -> Task<Message> {
    let icon = move_icon(app);
    Task::batch([load(app), icon])
}

/// The picture chosen, made.
fn load(app: &mut App) -> Task<Message> {
    let Some((file, blur)) =
        chosen(&app.layout.prefs).map(|chosen| (chosen.file.to_owned(), chosen.blur))
    else {
        return Task::none();
    };
    app.backdrop.asked = file == BUILT_IN;
    Task::batch([make(file, blur), make_panel(app)])
}

/// Lets go of the theme's own picture once it isn't the one to show, and
/// of any while a color theme is on; whether it did.
fn release(app: &mut App) -> bool {
    let blended = crate::colour_theme::on(&app.layout.prefs);
    app.backdrop.veiled |= blended;
    let gone = app
        .backdrop
        .shown
        .as_ref()
        .is_some_and(|shown| blended || shown.file == BUILT_IN)
        && !built_in(&app.layout.prefs);
    if gone {
        app.backdrop.shown = None;
        app.backdrop.panel_glass = None;
    }
    gone
}

/// As the window shows a theme: the settings never set follow the one
/// chosen, and the background of the one before goes.
pub fn follow_theme(app: &mut App) {
    app.layout.prefs.take_theme(app.themes.chosen_id());
    release(app);
}

/// The theme's own background made once it's the one to show, and let go
/// of once it isn't.
fn follow_built_in(app: &mut App) -> Task<Message> {
    if release(app) {
        refresh(app);
    }
    if app.backdrop.veiled && !crate::colour_theme::on(&app.layout.prefs) {
        app.backdrop.veiled = false;
        return load(app);
    }
    let backdrop = &app.backdrop;
    if built_in(&app.layout.prefs)
        && app.layout.prefs.backdrop_here.is_none()
        && !backdrop.asked
        && backdrop
            .shown
            .as_ref()
            .is_none_or(|shown| shown.file != BUILT_IN)
        && backdrop.unreadable.as_deref() != Some(BUILT_IN)
    {
        return load(app);
    }
    Task::none()
}

/// The theme's own background as a file of the person's, in their data
/// folder, shown at `focus`: for a theme of theirs copied from it.
/// The theme of theirs, `theme`, still has to be the one chosen by then.
pub fn keep_built_in(root: &Path, theme: &str, focus: (Option<u8>, Option<u8>)) -> Task<Message> {
    let root = root.to_owned();
    let theme = theme.to_owned();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || put_as(&root, FILE, "png", BUILT_IN_PICTURE))
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
                .map_err(|error| unsaved(&error))
        },
        move |kept| message(Event::Kept(theme, kept, focus)),
    )
}

/// The picture at `path` as the background of the theme of theirs,
/// `theme`, copied in off the window's thread: nothing if another theme was
/// chosen by then.
pub fn put_under(root: &Path, theme: &str, path: PathBuf) -> Task<Message> {
    let root = root.to_owned();
    let theme = theme.to_owned();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || copy_in(&root, &path))
                .await
                .unwrap_or_else(|error| Err(unread(&error)))
        },
        move |put| message(Event::Kept(theme, put, (None, None))),
    )
}

/// Performance's "Blur effects" turned on: each blur, and the menus'
/// opacity when they were solid.
const EFFECTS_BLUR: u8 = 40;
const EFFECTS_OPACITY: u8 = 80;

/// Whether any blur is on, for Performance's "Blur effects".
pub fn blur_on(prefs: &crate::layout::Prefs) -> bool {
    menu_blur(prefs) > 0 || profile_blur(prefs) > 0 || panel_blur(prefs) > 0
}

/// What Performance's "Blur effects" sends.
pub fn blur_effects(on: bool) -> Message {
    message(Event::BlurEffects(on))
}

/// The panels' blur, 0 for none.
fn panel_blur(prefs: &crate::layout::Prefs) -> u8 {
    prefs.panel_blur.unwrap_or(0).min(100)
}

/// The background blurred for the panels, off the UI thread, unless it's
/// made already or there's no panel blur.
fn make_panel(app: &App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    let blur = panel_blur(prefs);
    let Some(file) = chosen(prefs).map(|chosen| chosen.file.to_owned()) else {
        return Task::none();
    };
    if blur == 0
        || app
            .backdrop
            .panel_glass
            .as_ref()
            .is_some_and(|(made, at, _)| *made == file && *at == blur)
    {
        return Task::none();
    }
    Task::perform(
        async move {
            let path = PathBuf::from(&file);
            let made = tokio::task::spawn_blocking(move || picture(&path, blur))
                .await
                .ok()
                .flatten();
            (file, made)
        },
        move |(file, made)| message(Event::PanelMade(file, blur, made)),
    )
}

/// One of the window's own panels, with the background blurred under it
/// while Themes' panel blur is on; as it is otherwise.
pub fn panel_frost<'a>(app: &App, panel: Element<'a, Message>) -> Element<'a, Message> {
    let prefs = &app.layout.prefs;
    if panel_blur(prefs) > 0 && chosen(prefs).is_some() {
        backcord_iced_kit::widgets::frost::Frost::panel(panel).into()
    } else {
        panel
    }
}

/// The window taken again for the menus' glass while something's open
/// over it, after what's under that changed (the background, its veil, the
/// panels' blur): so the glass shows the window as it is now.
fn retake(app: &mut App) -> Task<Message> {
    if app.backdrop.covered && wants_glass(app) {
        return capture(app);
    }
    Task::none()
}

/// The menus' blur, 0 for none.
fn menu_blur(prefs: &crate::layout::Prefs) -> u8 {
    prefs.menu_blur.unwrap_or(0).min(100)
}

/// Whether menus show the window frosted under them: a blur, and menus
/// not fully opaque; never on a see-through window (Black Glass, Window
/// Material), where what's under a menu is the desktop, not the window
/// taken (which would come out opaque), so the menu's own see-through
/// ground shows it as it is.
fn frosted(prefs: &crate::layout::Prefs) -> bool {
    menu_blur(prefs) > 0
        && prefs.menu_opacity.unwrap_or(100) < 100
        && !crate::look_extras::made_clear()
}

/// Profile cards' blur, 0 for none.
fn profile_blur(prefs: &crate::layout::Prefs) -> u8 {
    prefs.profile_blur.unwrap_or(0).min(100)
}

/// Whether profile cards show the window frosted under them: their blur,
/// and grounds not fully opaque (they're as see-through as the menus).
fn profile_frosted(prefs: &crate::layout::Prefs) -> bool {
    profile_blur(prefs) > 0
        && prefs.menu_opacity.unwrap_or(100) < 100
        && !crate::look_extras::made_clear()
}

/// A profile card, its corners `radius`, on its frosted glass while
/// Appearance's profile blur shows; as it is otherwise.
pub fn profile_frost<'a>(
    ctx: crate::ctx::Ctx<'_>,
    radius: f32,
    card: Element<'a, Message>,
) -> Element<'a, Message> {
    if profile_frosted(&ctx.layout.prefs) {
        backcord_iced_kit::widgets::frost::Frost::profile([radius; 4], card).into()
    } else {
        card
    }
}

/// The kept sample blurred anew for profile cards, off the UI thread.
fn profile_reblur(app: &App) -> Task<Message> {
    let blur = profile_blur(&app.layout.prefs);
    let Some((width, height, sample)) = app.backdrop.sample.clone() else {
        return Task::none();
    };
    if !profile_frosted(&app.layout.prefs) {
        return Task::none();
    }
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                (width, height, blurred(width, height, &sample, blur))
            })
            .await
            .ok()
        },
        move |made| message(Event::ProfileGlassed(blur, made)),
    )
}

/// After each message: as something first opens over the window (a menu,
/// Settings, a popup), the window under it is taken, without it, and
/// blurred, for the glass menus show under their see-through grounds.
pub fn follow_layers(app: &mut App) -> Task<Message> {
    let picture = follow_built_in(app);
    if let Some(shown) = &mut app.backdrop.shown {
        shown.let_go_of_still();
    }
    // The format panel opens over the window too, though it's no layer.
    let covered = app.layers().any(crate::app::layers::Layer::floats) || app.format.is_some();
    let opened = covered && !app.backdrop.covered;
    app.backdrop.covered = covered;
    if !covered {
        app.backdrop.glass = None;
        app.backdrop.profile_glass = None;
        app.backdrop.sample = None;
    }
    if opened && wants_glass(app) {
        return Task::batch([picture, capture(app)]);
    }
    picture
}

/// Whether anything over the window shows it frosted.
fn wants_glass(app: &App) -> bool {
    let prefs = &app.layout.prefs;
    frosted(prefs) || profile_frosted(prefs)
}

/// After a slider of the glass: the window taken for it if it wasn't when
/// this opened over it, as no glass was wanted then; else what `made` does
/// with the copy there is.
fn taken_or(app: &mut App, made: impl FnOnce(&App) -> Task<Message>) -> Task<Message> {
    if app.backdrop.sample.is_none() && wants_glass(app) {
        capture(app)
    } else {
        made(app)
    }
}

/// A window taken: its size, then its small sharp copy and the copy
/// blurred.
type Made = (u32, u32, Arc<Vec<u8>>, Vec<u8>);

/// `sample` blurred by `blur`.
fn blurred(width: u32, height: u32, sample: &[u8], blur: u8) -> Vec<u8> {
    let mut pixels = sample.to_vec();
    let radius = blur_radius(width, height, blur);
    if radius > 0 {
        box_blur(&mut pixels, width as usize, height as usize, radius);
    }
    pixels
}

/// The kept sample blurred anew, off the UI thread: the glass shown stays
/// until it's made, so nothing over the window flickers.
fn reblur(app: &App, blur: u8) -> Task<Message> {
    let Some((width, height, sample)) = app.backdrop.sample.clone() else {
        return Task::none();
    };
    let window = app.backdrop.glass_window;
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let pixels = blurred(width, height, &sample, blur);
                (width, height, sample, pixels)
            })
            .await
            .ok()
        },
        move |made| message(Event::Glassed(blur, made, window)),
    )
}

/// How long the window is given to draw itself without what's over it
/// before it's taken: a frame and a little.
const CAPTURE_AFTER: std::time::Duration = std::time::Duration::from_millis(24);

/// How long a copy of the window drawn with the GPU may take, after which
/// there's none: a window that isn't shown draws no frame to take.
const TAKEN_WITHIN: std::time::Duration = std::time::Duration::from_millis(1500);
const DRAWN_WITHIN: std::time::Duration = std::time::Duration::from_millis(500);

/// Takes the window without what's over it: one frame drawn without it.
fn capture(app: &mut App) -> Task<Message> {
    // A see-through window is never taken: its copy would be opaque, and
    // nothing frosts over it ([`frosted`]).
    if app.backdrop.capturing || crate::look_extras::made_clear() {
        return Task::none();
    }
    if backcord_iced_kit::renderer::gpu() {
        app.backdrop.capturing = true;
        return capture_frame(app.shell.frame);
    }
    // This one: the last opened may be a call's or a panel's.
    let Some(window) = app.shell.window else {
        return Task::none();
    };
    app.backdrop.capturing = true;
    // A frame later: the window drawn again without what's over it, or
    // something already open over it (Settings) would be taken in it.
    Task::perform(async { tokio::time::sleep(CAPTURE_AFTER).await }, |()| ())
        .then(move |()| iced::window::screenshot(window))
        .map(|shot| message(Event::Shot(shot)))
}

/// The `window`'s next frame, which is drawn without what's over it, copied
/// as it's shown: what's over it is back with the one after, and nothing
/// waits for the copy.
fn capture_frame(window: Size) -> Task<Message> {
    let (drawn, was_drawn) = tokio::sync::oneshot::channel();
    let (made, was_made) = tokio::sync::oneshot::channel();
    // One that nobody waits for any more is let go of.
    iced_wgpu::glass::ask(
        window,
        move || {
            drawn.send(()).ok();
        },
        move |taken| {
            made.send(taken).ok();
        },
    );
    Task::batch([
        Task::perform(
            async move {
                if tokio::time::timeout(DRAWN_WITHIN, was_drawn).await.is_err() {
                    iced_wgpu::glass::forget();
                }
            },
            |()| message(Event::Drawn),
        ),
        Task::perform(
            async move {
                tokio::time::timeout(TAKEN_WITHIN, was_made)
                    .await
                    .ok()?
                    .ok()?
            },
            |taken| message(Event::Taken(taken)),
        ),
    ])
}

/// The window taken, made small off the UI thread.
fn small(shot: iced::window::Screenshot) -> Task<Message> {
    let scale = shot.scale_factor.max(0.1);
    let window = Size::new(
        shot.size.width as f32 / scale,
        shot.size.height as f32 / scale,
    );
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let size = (shot.size.width as usize, shot.size.height as usize);
                let (width, height, pixels) =
                    iced_wgpu::glass::smaller(&shot.rgba, size, size.0 * 4, false)?;
                Some(Taken {
                    width,
                    height,
                    pixels: Arc::new(pixels),
                    window,
                })
            })
            .await
            .ok()
            .flatten()
        },
        |taken| message(Event::Taken(taken)),
    )
}

/// The window's small copy blurred, off the UI thread.
fn glass(taken: Taken, blur: u8) -> Task<Message> {
    let window = taken.window;
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let Taken {
                    width,
                    height,
                    pixels,
                    ..
                } = taken;
                let shown = blurred(width, height, &pixels, blur);
                (width, height, pixels, shown)
            })
            .await
            .ok()
        },
        move |made| message(Event::Glassed(blur, made, window)),
    )
}

/// `theme` as what opens over the window draws it: its grounds as
/// see-through as Appearance's menu opacity says; text and controls solid.
pub fn menus(
    app: &App,
    mut theme: backcord_iced_kit::theme::Theme,
) -> backcord_iced_kit::theme::Theme {
    let opacity = f32::from(app.layout.prefs.menu_opacity.unwrap_or(100).min(100)) / 100.0;
    if opacity >= 1.0 {
        return theme;
    }
    for ground in [
        &mut theme.menu,
        &mut theme.chat,
        &mut theme.panel,
        &mut theme.sidebar,
        &mut theme.rail,
        &mut theme.stage,
        &mut theme.raised,
    ] {
        ground.a *= opacity;
    }
    theme
}

/// Makes `file`'s picture with `blur`, off the UI thread.
fn make(file: String, blur: u8) -> Task<Message> {
    Task::perform(
        async move {
            let path = PathBuf::from(&file);
            let made = tokio::task::spawn_blocking(move || still(&path, blur))
                .await
                .ok()
                .flatten();
            (file, blur, made)
        },
        |(file, blur, made)| message(made_event(file, blur, made)),
    )
}

/// The largest a moving background is decoded at, and at with a blur.
const MOVING: (u32, u32) = (1280, 720);
const MOVING_BLURRED: (u32, u32) = (640, 360);
/// The largest a moving icon is.
const MOVING_ICON: u32 = 128;

/// Whether `file` is a video, by its name.
pub(crate) fn is_video(file: &str) -> bool {
    let extension = Path::new(file).extension().and_then(|it| it.to_str());
    extension.is_some_and(|extension| VIDEOS.contains(&extension))
}

/// Whether `file` may move, by its name.
fn may_move(file: &str) -> bool {
    file != BUILT_IN
        && Path::new(file)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| ["gif", "webp", "png"].contains(&extension))
        || is_video(file)
}

/// Makes `file`'s pictures ready to play forth and back, off the UI
/// thread; its first shows until then.
fn make_move(app: &mut App, file: String, blur: u8) -> Task<Message> {
    app.backdrop.moves += 1;
    let which = app.backdrop.moves;
    if !may_move(&file) || app.backdrop.shown.is_none() {
        return Task::none();
    }
    let within = if blur > 0 { MOVING_BLURRED } else { MOVING };
    let each = move |pixels: &mut Vec<u8>, width: u32, height: u32| {
        let radius = blur_radius(width, height, blur);
        if radius > 0 {
            box_blur(pixels, width as usize, height as usize, radius);
        }
    };
    Task::perform(Moving::read(file.into(), within, each), move |moving| {
        message(Event::Moves(which, moving))
    })
}

/// The DM home's icon made ready to play, when it's one that moves.
fn move_icon(app: &mut App) -> Task<Message> {
    app.backdrop.icon_moves += 1;
    app.backdrop.icon = None;
    let which = app.backdrop.icon_moves;
    let Some(file) = app
        .layout
        .prefs
        .home_icon
        .clone()
        .filter(|file| may_move(file))
    else {
        return Task::none();
    };
    let within = (MOVING_ICON, MOVING_ICON);
    Task::perform(
        Moving::read(file.into(), within, |_, _, _| {}),
        move |moving| message(Event::IconMoves(which, moving)),
    )
}

impl Backdrop {
    /// The bytes of the background's pictures and how many there are, then
    /// the same of the glass over it.
    pub fn held(&self) -> [(usize, usize); 2] {
        let still = self
            .shown
            .as_ref()
            .and_then(|shown| shown.handle.as_ref())
            .map(crate::canvas::pixels);
        let moving = self.shown.as_ref().and_then(|shown| shown.moving.as_ref());
        let pictures: Vec<usize> = still
            .into_iter()
            .chain(moving.into_iter().chain(&self.icon).map(Moving::held))
            .collect();
        let panel = self.panel_glass.as_ref().map(|(_, _, glass)| glass);
        let sample = self.sample.as_ref().map(|(_, _, pixels)| pixels.len());
        let glass: Vec<usize> = self
            .glass
            .iter()
            .chain(&self.profile_glass)
            .chain(panel)
            .map(|glass| glass.pixels.len())
            .chain(sample)
            .collect();
        [pictures, glass].map(|sizes| (sizes.iter().sum(), sizes.len()))
    }

    /// The DM home's own icon `side` pixels square, while it moves.
    pub fn moving_icon<'a>(&self, side: f32, plays: bool) -> Option<Element<'a, Message>> {
        let icon = self.icon.as_ref()?;
        Some(
            container(icon.view((0.5, 0.5), None, plays))
                .width(side)
                .height(side)
                .into(),
        )
    }
}

impl Shown {
    /// Once it moves, the sharp still it began with, up to 2560×1440,
    /// shows no more, held still or not, and goes.
    fn let_go_of_still(&mut self) {
        if self.moving.as_ref().is_some_and(Moving::begun) {
            self.handle = None;
        }
    }
}

/// A picture made for `file` and `blur`, as the window takes it.
fn made_event(file: String, blur: u8, made: Option<(u32, u32, Handle)>) -> Event {
    let made = made.map(|(width, height, handle)| Shown {
        file: file.clone(),
        blur,
        width,
        height,
        handle: Some(handle),
        moving: None,
    });
    Event::Made(file, blur, made)
}

/// The background for the place just entered: `here`, its server's own, or
/// with none the usual one. It's made first, the one before showing
/// meanwhile, then takes its place under a veil.
pub fn go_here(app: &mut App, here: Option<String>) -> Task<Message> {
    app.backdrop.heres += 1;
    app.backdrop.next = None;
    let which = app.backdrop.heres;
    // What there will be to show, once there.
    let prefs = &mut app.layout.prefs;
    let before = std::mem::replace(&mut prefs.backdrop_here, here.clone());
    let then = chosen(prefs).map(|chosen| (chosen.file.to_owned(), chosen.blur));
    prefs.backdrop_here = before;
    let panel = panel_blur(prefs);
    app.backdrop.going = Some(here);
    let Some((file, blur)) = then else {
        return update(app, Event::HereMade(which, None, None));
    };
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || made_here(&file, blur, panel))
                .await
                .unwrap_or_default()
        },
        move |(shown, panel)| message(Event::HereMade(which, shown, panel)),
    )
}

/// `file`'s picture with `blur`, and blurred by `panel` for the panels.
fn made_here(file: &str, blur: u8, panel: u8) -> (Option<Shown>, Option<Panel>) {
    let path = Path::new(file);
    let shown = still(path, blur).map(|(width, height, handle)| Shown {
        file: file.to_owned(),
        blur,
        width,
        height,
        handle: Some(handle),
        moving: None,
    });
    let panel = (shown.is_some() && panel > 0)
        .then(|| Some((panel, picture(path, panel)?)))
        .flatten();
    (shown, panel)
}

/// Whether the background of `here` is being made, or made and waits for
/// the veil.
pub fn going_to(app: &App, here: Option<&str>) -> bool {
    let next = app.backdrop.next.as_ref().map(|next| &next.here);
    let going = app.backdrop.going.as_ref().or(next);
    going.is_some_and(|going| going.as_deref() == here)
}

/// The place whose background was on its way was left for one whose own
/// shows already.
pub fn stay_here(app: &mut App) {
    app.backdrop.heres += 1;
    app.backdrop.going = None;
    app.backdrop.next = None;
}

/// A color theme took the place of the server's own, which it covers whole:
/// nothing to turn.
pub fn leave_here(app: &mut App) {
    stay_here(app);
    app.layout.prefs.backdrop_here = None;
}

/// Whether a background made waits for the veil.
pub fn waits(app: &App) -> bool {
    app.backdrop.next.is_some()
}

/// Whether `file`, a server's own, couldn't be read.
pub fn unreadable_here(app: &App, file: &str) -> bool {
    app.backdrop.bad_here.as_deref() == Some(file)
}

/// The background that waited shows, the window covered or nobody looking.
pub fn take_next(app: &mut App) -> Task<Message> {
    let Some(Next { here, shown, panel }) = app.backdrop.next.take() else {
        return Task::none();
    };
    app.layout.prefs.backdrop_here = here;
    let missing = chosen(&app.layout.prefs).filter(|_| shown.is_none());
    app.backdrop.unreadable = missing.map(|chosen| chosen.file.to_owned());
    app.backdrop.grab = None;
    let plays = shown.as_ref().map(|shown| (shown.file.clone(), shown.blur));
    app.backdrop.panel_glass = None;
    if let (Some(shown), Some((blur, (width, height, pixels)))) = (&shown, panel) {
        app.backdrop.made_glass += 1;
        let glass = Glass {
            pixels: Arc::new(pixels),
            width,
            height,
            generation: app.backdrop.made_glass,
        };
        app.backdrop.panel_glass = Some((shown.file.clone(), blur, Arc::new(glass)));
    }
    app.backdrop.shown = shown;
    refresh(app);
    // What played before stops, also where nothing does now.
    app.backdrop.moves += 1;
    let plays = plays.map_or_else(Task::none, |(file, blur)| make_move(app, file, blur));
    Task::batch([plays, make_panel(app), retake(app)])
}

/// The background for the place just entered made at once: for tests.
#[cfg(test)]
pub fn make_here_now(app: &mut App) -> Task<Message> {
    let Some(here) = app.backdrop.going.clone() else {
        return Task::none();
    };
    let prefs = &app.layout.prefs;
    let Some(file) = here.as_deref().or(usual_file(prefs)) else {
        return Task::none();
    };
    let blur = prefs.backdrop_blur.unwrap_or(BLUR).min(100);
    let (shown, panel) = made_here(file, blur, panel_blur(prefs));
    let which = app.backdrop.heres;
    update(app, Event::HereMade(which, shown, panel))
}

/// The file of the background shown: for tests.
#[cfg(test)]
pub fn file_shown(app: &App) -> Option<&str> {
    app.backdrop.shown.as_ref().map(|shown| shown.file.as_str())
}

/// The background made at once, on this thread: for tests, whose tasks
/// don't run.
#[cfg(test)]
pub fn make_now(app: &mut App) {
    if let Some((file, blur)) =
        chosen(&app.layout.prefs).map(|chosen| (chosen.file.to_owned(), chosen.blur))
    {
        let made = still(Path::new(&file), blur);
        let _ = update(app, made_event(file, blur, made));
    }
}

/// Whether the theme's own background is the one shown, and how much of
/// it shows through: for tests.
#[cfg(test)]
pub fn built_in_shown(app: &App) -> Option<u8> {
    let shown = app.backdrop.shown.as_ref()?;
    let chosen = chosen(&app.layout.prefs)?;
    (shown.file == BUILT_IN && chosen.file == BUILT_IN).then_some(chosen.opacity)
}

/// [`picture`] as the window draws it. Once it's uploaded only a new window,
/// or one back from the taskbar, wants its pixels again, so they're kept
/// packed.
fn still(path: &Path, blur: u8) -> Option<(u32, u32, Handle)> {
    let (width, height, pixels) = picture(path, blur)?;
    let handle = crate::pictures::packing::still(width, height, pixels);
    Some((width, height, handle))
}

/// `path`'s picture (an animation's first frame) in the renderer's
/// pixels, blurred: its size and pixels.
fn picture(path: &Path, blur: u8) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height) = if blur > 0 { BLURRED } else { SHARP };
    let picture = if path == Path::new(BUILT_IN) {
        backcord_core::chat::decode_picture(BUILT_IN_PICTURE, width, height)
    } else {
        backcord_core::chat::decode_picture_at(path, width, height)
    }?;
    let mut pixels = picture.rgba.to_vec();
    let radius = blur_radius(picture.width, picture.height, blur);
    if radius > 0 {
        box_blur(
            &mut pixels,
            picture.width as usize,
            picture.height as usize,
            radius,
        );
    }
    Some((picture.width, picture.height, pixels))
}

/// The blur's radius in pixels: up to a 24th of the picture's long side.
fn blur_radius(width: u32, height: u32, blur: u8) -> usize {
    (width.max(height) as f32 / 24.0 * f32::from(blur.min(100)) / 100.0).round() as usize
}

/// Three box blurs one way then the other, which come near a Gaussian.
/// Each channel alike, whatever their order.
fn box_blur(pixels: &mut [u8], width: usize, height: usize, radius: usize) {
    let radius = radius.max(1);
    let mut line = Vec::new();
    for _ in 0..3 {
        for y in 0..height {
            pass(pixels, y * width * 4, 4, width, radius, &mut line);
        }
        for x in 0..width {
            pass(pixels, x * 4, width * 4, height, radius, &mut line);
        }
    }
}

/// One box blur along `count` pixels from `start`, `step` bytes apart,
/// the edges held past the ends.
fn pass(
    pixels: &mut [u8],
    start: usize,
    step: usize,
    count: usize,
    radius: usize,
    line: &mut Vec<u8>,
) {
    // A picture with no rows or no columns has nothing to blur.
    if count == 0 {
        return;
    }
    line.clear();
    line.extend((0..count).flat_map(|i| {
        let at = start + i * step;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    }));
    let span = (2 * radius + 1) as u32;
    let get = |i: isize, channel: usize| {
        u32::from(line[(i.clamp(0, count as isize - 1) as usize) * 4 + channel])
    };
    for channel in 0..4 {
        let mut sum: u32 = (-(radius as isize)..=radius as isize)
            .map(|i| get(i, channel))
            .sum();
        for i in 0..count {
            pixels[start + i * step + channel] = (sum / span) as u8;
            let i = i as isize;
            sum = sum + get(i + radius as isize + 1, channel) - get(i - radius as isize, channel);
        }
    }
}

/// The part of a `width` by `height` picture that fills a box of `size`,
/// cut round `focus`.
fn crop(width: u32, height: u32, size: Size, focus: (f32, f32)) -> Rectangle<u32> {
    let (w, h) = (width as f32, height as f32);
    let shape = (size.width / size.height.max(1.0)).max(0.01);
    let (cut_w, cut_h) = if w / h > shape {
        (h * shape, h)
    } else {
        (w, w / shape)
    };
    let x = (w - cut_w) * focus.0.clamp(0.0, 1.0);
    let y = (h - cut_h) * focus.1.clamp(0.0, 1.0);
    Rectangle {
        x: x.round() as u32,
        y: y.round() as u32,
        width: (cut_w.round() as u32).clamp(1, width.max(1)),
        height: (cut_h.round() as u32).clamp(1, height.max(1)),
    }
}

/// The picture filling a box, cut round `focus`, as see-through as
/// `opacity` says.
fn drawn<'a>(shown: &Shown, focus: (f32, f32), plays: bool) -> Element<'a, Message> {
    if let Some(moving) = &shown.moving {
        return moving.view(focus, shown.handle.clone(), plays);
    }
    let Some(handle) = shown.handle.clone() else {
        return iced::widget::Space::new().into();
    };
    let shown = shown.clone();
    responsive(move |size| {
        image(handle.clone())
            .crop(crop(shown.width, shown.height, size, focus))
            .content_fit(ContentFit::Fill)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    })
    .into()
}

/// The picture over the main window, while one is chosen and made.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    // The frosted window, for what's open over it.
    backcord_iced_kit::widgets::frost::set_glass(
        app.backdrop
            .glass
            .clone()
            .filter(|_| !app.backdrop.capturing && frosted(&app.layout.prefs))
            .map(|glass| {
                let all = Rectangle::new(
                    Point::ORIGIN,
                    Size::new(glass.width as f32, glass.height as f32),
                );
                (glass, all, app.backdrop.glass_window)
            }),
    );
    let full = |glass: &Arc<Glass>| {
        Rectangle::new(
            Point::ORIGIN,
            Size::new(glass.width as f32, glass.height as f32),
        )
    };
    backcord_iced_kit::widgets::frost::set_profile_glass(
        app.backdrop
            .profile_glass
            .clone()
            .filter(|_| !app.backdrop.capturing && profile_frosted(&app.layout.prefs))
            .map(|glass| {
                let all = full(&glass);
                (glass, all, app.backdrop.glass_window)
            }),
    );
    let chosen = chosen(&app.layout.prefs);
    let shown = chosen.as_ref().and_then(|chosen| {
        app.backdrop
            .shown
            .as_ref()
            .filter(|shown| shown.file == chosen.file)
    });
    // One veil of the theme's chat ground over all of it, as the opacity
    // says: the chat itself has no ground of its own to dim it.
    let mut veil = app.theme_solid.chat;
    veil.a = 1.0
        - f32::from(
            chosen
                .as_ref()
                .map_or(100, |chosen| chosen.opacity)
                .min(100),
        ) / 100.0;
    // The panels' glass: the same picture, blurred more, the same veil.
    backcord_iced_kit::widgets::frost::set_panel_glass(
        chosen
            .as_ref()
            .filter(|_| shown.is_some() && panel_blur(&app.layout.prefs) > 0)
            .and_then(|chosen| {
                let (file, blur, glass) = app.backdrop.panel_glass.as_ref()?;
                (file == chosen.file && *blur == panel_blur(&app.layout.prefs))
                    .then(|| (glass.clone(), chosen.focus, veil))
            }),
    );
    let (chosen, shown) = (chosen?, shown?);
    // BACKDOOR's own has a glow on its eyes, over the veil.
    let focus = chosen.focus;
    let (width, height) = (shown.width, shown.height);
    // It goes with the picture under a thick veil, and rests out of sight.
    let strong = (f32::from(chosen.opacity) / 10.0).min(1.0);
    let plays =
        crate::pictures::plays(app) && app.window_shows() && !crate::call::dm::screen_over(app);
    let glow = (shown.file == BUILT_IN && strong > 0.0).then(|| {
        let cut = move |size| crop(width, height, size, focus);
        crate::eye_glow::view(width, cut, strong, plays)
    });
    let picture: Element<'_, Message> =
        backcord_iced_kit::widgets::frost::Frost::area(iced::widget::stack![
            drawn(shown, chosen.focus, crate::pictures::plays(app)),
            iced::widget::container(iced::widget::Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| iced::widget::container::Style {
                    background: Some(veil.into()),
                    ..Default::default()
                })
        ])
        .into();
    Some(stack![picture].extend(glow).into())
}

/// `theme` as the window shows it: with a custom background shown, the
/// grounds of the rail, the lists, the panels, the chat and the stage let
/// it through as its opacity says. Text, menus, fields and buttons stay
/// solid, so all over it reads as before.
/// Whether a background picture chosen here, or a color theme, is shown,
/// which other grounds (an era theme's wallpaper) give way to.
pub fn showing(app: &App) -> bool {
    app.backdrop.shown.is_some() || crate::colour_theme::on(&app.layout.prefs)
}

pub fn see_through(
    app: &App,
    mut theme: backcord_iced_kit::theme::Theme,
) -> backcord_iced_kit::theme::Theme {
    let shown = chosen(&app.layout.prefs).filter(|chosen| {
        app.backdrop
            .shown
            .as_ref()
            .is_some_and(|shown| shown.file == chosen.file)
    });
    let Some(chosen) = shown else {
        return theme;
    };
    // The veil under them already dims the picture as the opacity says;
    // the chat lets it all through, the other grounds dim it half again
    // so the window's parts still tell apart.
    let solid = 1.0 - f32::from(chosen.opacity.min(100)) / 100.0;
    theme.chat.a = 0.0;
    // A pointed or chosen row, a pressed button: a see-through wash, still
    // plain to see, rather than a solid block over the picture.
    for wash in [
        &mut theme.hover,
        &mut theme.active,
        &mut theme.row_hover,
        &mut theme.button_default_hover,
    ] {
        wash.a *= 0.45;
    }
    for ground in [
        &mut theme.rail,
        &mut theme.sidebar,
        &mut theme.panel,
        &mut theme.stage,
    ] {
        ground.a *= solid * 0.5;
    }
    theme
}

/// The window's theme again, after the background or its opacity changed.
fn refresh(app: &mut App) {
    let solid = under(app);
    app.show_theme(solid);
}

/// The theme the window's settings dress: the one under a color theme, or
/// under Nitro Client Themes' or Wallpaper Colours' tint, which is dressed
/// in it again: from what's already tinted it would drift at each step.
fn under(app: &App) -> crate::theme::Theme {
    app.backdrop
        .blend
        .as_ref()
        .map(|blend| blend.base())
        .or_else(|| crate::look_extras::base(app))
        .unwrap_or(&app.theme_solid)
        .clone()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let root = app.client.root().to_owned();
    let prefs = &mut app.layout.prefs;
    match event {
        Event::Pick => {
            let choices = app.backdrop.choices.clone();
            return Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(backcord_iced_kit::i18n::tr("Choose a background"))
                        .add_filter(
                            backcord_iced_kit::i18n::tr("Pictures and videos"),
                            &[&["png", "jpg", "jpeg", "webp", "gif"], &VIDEOS[..]].concat(),
                        )
                        .pick_file()
                        .await?;
                    let path = file.path().to_owned();
                    choices.fetch_add(1, Ordering::Relaxed);
                    Some(
                        tokio::task::spawn_blocking(move || copy_in(&root, &path))
                            .await
                            .unwrap_or_else(|error| Err(unread(&error))),
                    )
                },
                |picked| message(Event::Picked(picked)),
            );
        }
        Event::MenuOpacity(value, done) => {
            let opacity = value.min(100) as u8;
            prefs.menu_opacity = Some(opacity);
            if done {
                crate::layout::store(&root, "menu_opacity", opacity);
            }
            refresh(app);
            // See-through now, profile cards take their glass at once.
            if app.backdrop.covered && app.backdrop.profile_glass.is_none() {
                return taken_or(app, profile_reblur);
            }
        }
        Event::MenuBlur(value, done) => {
            let blur = value.min(100) as u8;
            prefs.menu_blur = Some(blur);
            if done {
                crate::layout::store(&root, "menu_blur", blur);
            }
            // Made again from what was taken, as the slider moves.
            if app.backdrop.covered && blur > 0 {
                return taken_or(app, |app| reblur(app, blur));
            }
        }
        Event::Shot(shot) => {
            app.backdrop.capturing = false;
            if app.backdrop.covered {
                return small(shot);
            }
        }
        Event::Drawn => app.backdrop.capturing = false,
        Event::Taken(taken) => {
            app.backdrop.retaken = true;
            if let Some(taken) = taken.filter(|_| app.backdrop.covered) {
                return glass(taken, menu_blur(prefs));
            }
        }
        Event::Glassed(blur, made, window) => {
            let Some((width, height, sample, pixels)) = made.filter(|_| app.backdrop.covered)
            else {
                return Task::none();
            };
            app.backdrop.sample = Some((width, height, sample));
            app.backdrop.glass_window = window;
            // Profile cards' own, from the same sample, once it's new.
            let retaken = std::mem::take(&mut app.backdrop.retaken);
            let profile = if app.backdrop.profile_glass.is_none() || retaken {
                profile_reblur(app)
            } else {
                Task::none()
            };
            // The slider moved on while it was made: made again for where
            // it is now, the glass shown kept till then.
            let now = menu_blur(&app.layout.prefs);
            if now != blur {
                return Task::batch([reblur(app, now), profile]);
            }
            app.backdrop.made_glass += 1;
            app.backdrop.glass = Some(Arc::new(Glass {
                pixels: Arc::new(pixels),
                width,
                height,
                generation: app.backdrop.made_glass,
            }));
            return profile;
        }
        Event::ProfileBlur(value, done) => {
            let blur = value.min(100) as u8;
            prefs.profile_blur = Some(blur);
            if done {
                crate::layout::store(&root, "profile_blur", blur);
            }
            if app.backdrop.covered && blur > 0 {
                return taken_or(app, profile_reblur);
            }
        }
        Event::ProfileGlassed(blur, made) => {
            let Some((width, height, pixels)) = made.filter(|_| app.backdrop.covered) else {
                return Task::none();
            };
            // As the menus': made again while the slider moved on.
            if profile_blur(prefs) != blur {
                return profile_reblur(app);
            }
            app.backdrop.made_glass += 1;
            app.backdrop.profile_glass = Some(Arc::new(Glass {
                pixels: Arc::new(pixels),
                width,
                height,
                generation: app.backdrop.made_glass,
            }));
        }
        Event::BlurEffects(on) => {
            // On again, each at a soft blur; the menus see-through enough
            // to show theirs.
            let blur = if on { EFFECTS_BLUR } else { 0 };
            if on && prefs.menu_opacity.unwrap_or(100) >= 100 {
                prefs.menu_opacity = Some(EFFECTS_OPACITY);
                crate::layout::store(&root, "menu_opacity", EFFECTS_OPACITY);
            }
            for (slot, key) in [
                (&mut prefs.menu_blur, "menu_blur"),
                (&mut prefs.profile_blur, "profile_blur"),
                (&mut prefs.panel_blur, "panel_blur"),
            ] {
                *slot = Some(blur);
                crate::layout::store(&root, key, blur);
            }
            refresh(app);
            if !on {
                app.backdrop.glass = None;
                app.backdrop.profile_glass = None;
                app.backdrop.panel_glass = None;
                return Task::none();
            }
            return Task::batch([make_panel(app), retake(app)]);
        }
        Event::PanelBlur(value, done) => {
            let blur = value.min(100) as u8;
            prefs.panel_blur = Some(blur);
            if done {
                crate::layout::store(&root, "panel_blur", blur);
                if blur == 0 {
                    app.backdrop.panel_glass = None;
                    return retake(app);
                }
                return make_panel(app);
            }
        }
        Event::PanelMade(file, blur, made) => {
            if shown_file(prefs) != Some(file.as_str()) || panel_blur(prefs) != blur {
                return Task::none();
            }
            let Some((width, height, pixels)) = made else {
                tracing::warn!("could not blur the background for the panels");
                return Task::none();
            };
            app.backdrop.made_glass += 1;
            app.backdrop.panel_glass = Some((
                file,
                blur,
                Arc::new(Glass {
                    pixels: Arc::new(pixels),
                    width,
                    height,
                    generation: app.backdrop.made_glass,
                }),
            ));
            return retake(app);
        }
        Event::PickIcon => {
            let choices = app.backdrop.choices.clone();
            return Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(backcord_iced_kit::i18n::tr("Choose an icon"))
                        .add_filter(
                            backcord_iced_kit::i18n::tr("Pictures and videos"),
                            &[&["png", "jpg", "jpeg", "webp", "gif"], &VIDEOS[..]].concat(),
                        )
                        .pick_file()
                        .await?;
                    let path = file.path().to_owned();
                    choices.fetch_add(1, Ordering::Relaxed);
                    Some(
                        tokio::task::spawn_blocking(move || {
                            let copied = copy_as(&root, &path, ICON_FILE);
                            if let Ok(file) = &copied {
                                crate::rail::read_home_icon(file);
                            }
                            copied
                        })
                        .await
                        .unwrap_or_else(|error| Err(unread(&error))),
                    )
                },
                |picked| message(Event::IconPicked(picked)),
            );
        }
        Event::Focus(x, y) => {
            prefs.backdrop_x = x.map(|x| x.min(100));
            prefs.backdrop_y = y.map(|y| y.min(100));
            crate::layout::store(&root, "backdrop_x", prefs.backdrop_x);
            crate::layout::store(&root, "backdrop_y", prefs.backdrop_y);
            refresh(app);
        }
        Event::IconPicked(None) => {}
        Event::IconPicked(Some(Err(why))) => {
            app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
        }
        Event::IconPicked(Some(Ok(file))) => {
            app.backdrop.choices.fetch_add(1, Ordering::Relaxed);
            crate::layout::store(&root, "home_icon", &file);
            prefs.home_icon = Some(file);
            crate::rail::forget_home_icon();
            return move_icon(app);
        }
        Event::ResetIcon => {
            app.backdrop.choices.fetch_add(1, Ordering::Relaxed);
            crate::settings::backup::copies::before_reset(&root);
            if let Some(file) = prefs.home_icon.take()
                && let Err(error) = std::fs::remove_file(file)
            {
                tracing::debug!(%error, "could not remove the icon");
            }
            crate::layout::store(&root, "home_icon", None::<String>);
            crate::rail::forget_home_icon();
            return move_icon(app);
        }
        Event::EraWallpapers => {
            let folder = root.join(crate::theme_kits::WALLPAPERS);
            if let Err(error) = std::fs::create_dir_all(&folder) {
                tracing::warn!(%error, "could not make the wallpapers' folder");
            }
            crate::browser::open_folder(&folder);
        }
        Event::Kept(theme, kept, (x, y)) => {
            // Another theme chosen meanwhile doesn't take it.
            if app.themes.chosen_id() != theme {
                if let Ok(file) = kept
                    && app.layout.prefs.backdrop.as_ref() != Some(&file)
                    && let Err(error) = std::fs::remove_file(file)
                {
                    tracing::debug!(%error, "could not remove the background");
                }
                return Task::none();
            }
            let taken = update(app, Event::Picked(Some(kept)));
            return Task::batch([taken, update(app, Event::Focus(x, y))]);
        }
        Event::Picked(None) => {}
        Event::Picked(Some(Err(why))) => {
            app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
        }
        Event::Picked(Some(Ok(file))) => {
            app.backdrop.choices.fetch_add(1, Ordering::Relaxed);
            // A picture takes a color theme's place.
            let blended = crate::colour_theme::clear(prefs, &root);
            prefs.backdrop = Some(file.clone());
            prefs.backdrop_off = None;
            prefs.backdrop_x = None;
            prefs.backdrop_y = None;
            crate::layout::store(&root, "backdrop", &file);
            crate::layout::store(&root, "backdrop_off", None::<bool>);
            crate::layout::store(&root, "backdrop_x", None::<u8>);
            crate::layout::store(&root, "backdrop_y", None::<u8>);
            // In a server with its own it's made as that's left.
            if prefs.backdrop_here.is_some() {
                return Task::none();
            }
            // The old picture goes: the new one has the same name.
            app.backdrop.shown = None;
            app.backdrop.unreadable = None;
            app.backdrop.panel_glass = None;
            let blur = prefs.backdrop_blur.unwrap_or(BLUR);
            if blended {
                app.backdrop.veiled = false;
                refresh(app);
            }
            return Task::batch([make(file, blur), make_panel(app)]);
        }
        Event::LookImport(theme, look) => {
            return read_look(Import {
                theme,
                // An import is a choice too: one begun before gives way.
                choices: app.backdrop.choices.fetch_add(1, Ordering::Relaxed) + 1,
                look,
            });
        }
        Event::LookRead(import, pictures) => {
            if import.newest(app) {
                return place_look(app, import, pictures);
            }
            tracing::info!("something newer was chosen: an imported theme's look stays out");
        }
        Event::LookPlaced(import, files) => {
            // What was chosen as they were written stays, and its files.
            if import.newest(app) {
                let [backdrop, home_icon] = files.place(&root);
                return look_shown(&import.look, backdrop, home_icon);
            }
            tracing::info!("something newer was chosen: an imported theme's look stays out");
        }
        Event::ColourTheme(blend) => {
            crate::layout::store(&root, "colour_theme", &blend);
            prefs.colour_theme = Some(blend);
            refresh(app);
        }
        Event::Remove => {
            app.backdrop.choices.fetch_add(1, Ordering::Relaxed);
            if let Some(file) = prefs.backdrop.take()
                && let Err(error) = std::fs::remove_file(file)
            {
                tracing::debug!(%error, "could not remove the background");
            }
            // For good: the theme's own doesn't come in its place.
            prefs.backdrop_off = Some(true);
            crate::layout::store(&root, "backdrop", None::<String>);
            crate::layout::store(&root, "backdrop_off", true);
            // A server's own stays there.
            if prefs.backdrop_here.is_some() {
                return Task::none();
            }
            app.backdrop.shown = None;
            app.backdrop.panel_glass = None;
            refresh(app);
            return retake(app);
        }
        Event::ResetLook => {
            app.backdrop.choices.fetch_add(1, Ordering::Relaxed);
            for file in [prefs.backdrop.take(), prefs.home_icon.take()]
                .into_iter()
                .flatten()
            {
                if let Err(error) = std::fs::remove_file(file) {
                    tracing::debug!(%error, "could not remove a picture of the look");
                }
            }
            prefs.backdrop_off = None;
            crate::layout::store(&root, "backdrop", None::<String>);
            crate::layout::store(&root, "backdrop_off", None::<bool>);
            crate::layout::store(&root, "home_icon", None::<String>);
            for (slot, key) in [
                (&mut prefs.backdrop_x, "backdrop_x"),
                (&mut prefs.backdrop_y, "backdrop_y"),
                (&mut prefs.backdrop_blur, "backdrop_blur"),
                (&mut prefs.backdrop_opacity, "backdrop_opacity"),
                (&mut prefs.panel_blur, "panel_blur"),
                (&mut prefs.menu_opacity, "menu_opacity"),
                (&mut prefs.menu_blur, "menu_blur"),
                (&mut prefs.profile_blur, "profile_blur"),
            ] {
                *slot = None;
                crate::layout::store(&root, key, None::<u8>);
            }
            // The theme's own, made already as it was chosen, stays.
            if app.backdrop.shown.as_ref().is_some_and(|shown| {
                shown.blur != BLUR || shown_file(prefs) != Some(shown.file.as_str())
            }) {
                app.backdrop.shown = None;
            }
            app.backdrop.panel_glass = None;
            crate::rail::forget_home_icon();
            // A server's own stays, sharp again.
            let here = prefs.backdrop_here.clone();
            let here = here.filter(|_| app.backdrop.shown.is_none());
            refresh(app);
            let again = here.map_or_else(Task::none, |file| make(file, BLUR));
            return Task::batch([move_icon(app), again]);
        }
        Event::ResetMenus => {
            crate::settings::backup::copies::before_reset(&root);
            for (slot, key) in [
                (&mut prefs.menu_opacity, "menu_opacity"),
                (&mut prefs.menu_blur, "menu_blur"),
                (&mut prefs.profile_blur, "profile_blur"),
            ] {
                *slot = None;
                crate::layout::store(&root, key, None::<u8>);
            }
            refresh(app);
        }
        Event::ResetBackground => {
            crate::settings::backup::copies::before_reset(&root);
            for (slot, key) in [
                (&mut prefs.backdrop_x, "backdrop_x"),
                (&mut prefs.backdrop_y, "backdrop_y"),
                (&mut prefs.backdrop_blur, "backdrop_blur"),
                (&mut prefs.backdrop_opacity, "backdrop_opacity"),
                (&mut prefs.panel_blur, "panel_blur"),
            ] {
                *slot = None;
                crate::layout::store(&root, key, None::<u8>);
            }
            // The theme's own comes back when it was removed.
            if prefs.defaults.backdrop && prefs.backdrop_off.take().is_some() {
                crate::layout::store(&root, "backdrop_off", None::<bool>);
            }
            app.backdrop.panel_glass = None;
            let remake = shown_file(prefs).map(str::to_owned).filter(|_| {
                app.backdrop
                    .shown
                    .as_ref()
                    // None while another blur of it is still being made,
                    // which won't be the one to show.
                    .is_none_or(|shown| shown.blur != BLUR)
            });
            refresh(app);
            let retaken = retake(app);
            if let Some(file) = remake {
                return Task::batch([make(file, BLUR), retaken]);
            }
            return retaken;
        }
        Event::Made(file, blur, made) => {
            if file == BUILT_IN {
                app.backdrop.asked = false;
            }
            if shown_file(prefs) == Some(file.as_str())
                && prefs.backdrop_blur.unwrap_or(BLUR) == blur
            {
                if made.is_none() {
                    tracing::warn!("could not read the background picture");
                }
                app.backdrop.unreadable = made.is_none().then(|| file.clone());
                app.backdrop.shown = made;
                refresh(app);
                return Task::batch([retake(app), make_move(app, file, blur)]);
            }
        }
        Event::PickHere(server) => {
            let name = crate::server_wallpapers::file_name(&server);
            return Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(backcord_iced_kit::i18n::tr("Choose a background"))
                        .add_filter(
                            backcord_iced_kit::i18n::tr("Pictures and videos"),
                            &[&["png", "jpg", "jpeg", "webp", "gif"], &VIDEOS[..]].concat(),
                        )
                        .pick_file()
                        .await?;
                    let path = file.path().to_owned();
                    Some(
                        tokio::task::spawn_blocking(move || copy_as(&root, &path, &name))
                            .await
                            .unwrap_or_else(|error| Err(unread(&error))),
                    )
                },
                move |picked| message(Event::HerePicked(server, picked)),
            );
        }
        Event::HerePicked(_, None) => {}
        Event::HerePicked(_, Some(Err(why))) => {
            app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
        }
        Event::HerePicked(server, Some(Ok(file))) => {
            app.backdrop.bad_here = None;
            // Under the name of the one before it shows anew all the same.
            let anew = prefs.backdrop_here.as_ref() == Some(&file);
            crate::server_wallpapers::keep(app, &server, &file);
            if anew {
                return go_here(app, Some(file));
            }
            return crate::server_wallpapers::follow(app);
        }
        Event::RemoveHere(server) => {
            crate::server_wallpapers::remove(app, &server);
            return crate::server_wallpapers::follow(app);
        }
        Event::HereMade(which, shown, panel) => {
            if which != app.backdrop.heres {
                return Task::none();
            }
            let Some(here) = app.backdrop.going.take() else {
                return Task::none();
            };
            if shown.is_none() && here.is_some() {
                tracing::warn!("could not read a server's wallpaper");
                app.backdrop.bad_here = here;
                return crate::server_wallpapers::follow(app);
            }
            app.backdrop.next = Some(Next { here, shown, panel });
            return app.veil_next();
        }
        Event::Moves(which, moving) => {
            if app.backdrop.moves == which
                && let Some(shown) = &mut app.backdrop.shown
            {
                shown.moving = moving;
            }
        }
        Event::IconMoves(which, moving) => {
            if app.backdrop.icon_moves == which {
                app.backdrop.icon = moving;
            }
        }
        Event::Blur(value, done) => {
            let blur = value.min(100) as u8;
            prefs.backdrop_blur = Some(blur);
            if done {
                crate::layout::store(&root, "backdrop_blur", blur);
                if let Some(file) = shown_file(prefs).map(str::to_owned)
                    && app
                        .backdrop
                        .shown
                        .as_ref()
                        .is_none_or(|shown| shown.blur != blur)
                {
                    return make(file, blur);
                }
            }
        }
        Event::Opacity(value, done) => {
            let opacity = value.min(100) as u8;
            prefs.backdrop_opacity = Some(opacity);
            if done {
                crate::layout::store(&root, "backdrop_opacity", opacity);
                refresh(app);
                return retake(app);
            }
            let solid = under(app);
            return app.move_theme(solid);
        }
        Event::Move(point) => {
            app.backdrop.pointer = Some(point);
            if let Some((start, focus)) = app.backdrop.grab
                && let Some(shown) = &app.backdrop.shown
            {
                let window = app.window;
                let preview = Size::new(PREVIEW, preview_height(window));
                let cut = crop(shown.width, shown.height, preview, (0.5, 0.5));
                // How far the picture can move in the preview, each way.
                let room_x = (shown.width as f32 / cut.width as f32 - 1.0) * preview.width;
                let room_y = (shown.height as f32 / cut.height as f32 - 1.0) * preview.height;
                let along = |room: f32, moved: f32, from: f32| {
                    if room > 0.5 {
                        (from - moved / room).clamp(0.0, 1.0)
                    } else {
                        from
                    }
                };
                let x = along(room_x, point.x - start.x, focus.0);
                let y = along(room_y, point.y - start.y, focus.1);
                prefs.backdrop_x = Some((x * 100.0).round() as u8);
                prefs.backdrop_y = Some((y * 100.0).round() as u8);
            }
        }
        Event::Press => {
            if prefs.backdrop_here.is_none()
                && let (Some(pointer), Some(chosen)) = (app.backdrop.pointer, chosen(prefs))
            {
                app.backdrop.grab = Some((pointer, chosen.focus));
            }
        }
        Event::Release => {
            if app.backdrop.grab.take().is_some() {
                crate::layout::store(&root, "backdrop_x", prefs.backdrop_x);
                crate::layout::store(&root, "backdrop_y", prefs.backdrop_y);
            }
        }
    }
    Task::none()
}

/// `path` chosen as the background, as Choose image's dialog would.
pub fn chosen_file(app: &mut App, path: &Path) -> Task<Message> {
    let picked = copy_in(app.client.root(), path);
    update(app, Event::Picked(Some(picked)))
}

/// Copies `path` into the data folder as the background, in place of the
/// one before; returns where it went.
fn copy_in(root: &Path, path: &Path) -> Result<String, String> {
    copy_as(root, path, FILE)
}

/// The DM home's own picture's name in the data folder, before its
/// extension.
pub(crate) const ICON_FILE: &str = "home-icon";

/// `path` chosen as the DM home's picture, as its dialog would.
pub fn chosen_icon(app: &mut App, path: &Path) -> Task<Message> {
    let picked = copy_as(app.client.root(), path, ICON_FILE);
    update(app, Event::IconPicked(Some(picked)))
}

/// What's said of a picture that couldn't be read; the log says why.
fn unread(error: &dyn std::fmt::Display) -> String {
    tracing::warn!(%error, "could not read a picture chosen");
    "BACKCORD couldn't read that picture.".to_owned()
}

/// What's said of a picture that couldn't be written to the data folder.
fn unsaved(error: &dyn std::fmt::Display) -> String {
    tracing::warn!(%error, "could not save a picture chosen");
    "BACKCORD couldn't save the picture.".to_owned()
}

/// Copies `path` into the data folder as `name` with its extension, in
/// place of one before; the copy's path, or what to say, in English.
fn copy_as(root: &Path, path: &Path, name: &str) -> Result<String, String> {
    let extension = background_extension(path).map_err(|error| unread(&error))?;
    let most = if VIDEOS.contains(&extension.as_str()) {
        MOST_VIDEO
    } else {
        MOST_PICTURE
    };
    let size = std::fs::metadata(path)
        .map_err(|error| unread(&error))?
        .len();
    if size > most {
        return Err(format!(
            "The file is larger than {} MB.",
            most / 1024 / 1024
        ));
    }
    // Read before the one before is removed: it may be the file picked.
    let bytes = std::fs::read(path).map_err(|error| unread(&error))?;
    put_as(root, name, &extension, &bytes).map_err(|error| unsaved(&error))
}

/// Writes `bytes` into the data folder as `name.extension`, whole on the
/// disk before the `name.*` before it goes; its path.
pub(crate) fn put_as(
    root: &Path,
    name: &str,
    extension: &str,
    bytes: &[u8],
) -> Result<String, String> {
    let _placing = PLACING.lock().unwrap_or_else(PoisonError::into_inner);
    let fresh = root.join(format!("new-{name}.{extension}"));
    let target = root.join(format!("{name}.{extension}"));
    write_fresh(&fresh, &target, bytes)?;
    take_place(root, name, &fresh, &target)
}

/// Writes `bytes` to `fresh`, which is to go to `target`.
fn write_fresh(fresh: &Path, target: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(fresh, bytes).map_err(|error| unplaced(fresh, target, &error))
}

/// Puts `fresh` in its place, `target`, then removes the `name.*` before it;
/// its path. With [`PLACING`] held.
fn take_place(root: &Path, name: &str, fresh: &Path, target: &Path) -> Result<String, String> {
    // In its place before the one before goes: one that can't be leaves it.
    std::fs::rename(fresh, target).map_err(|error| unplaced(fresh, target, &error))?;
    clear_others(root, name, target);
    Ok(target.to_string_lossy().into_owned())
}

/// Removes `fresh`, which couldn't go to `target`; why, for the log.
fn unplaced(fresh: &Path, target: &Path, error: &std::io::Error) -> String {
    std::fs::remove_file(fresh).ok();
    backcord_core::backcord_discord::kept_file::note(target, error);
    error.to_string()
}

/// The largest picture taken in.
pub(crate) const MOST_PICTURE: u64 = 64 * 1024 * 1024;

/// The videos taken in as a background or an icon, and the largest.
const VIDEOS: [&str; 5] = ["mp4", "m4v", "mov", "webm", "mkv"];
const MOST_VIDEO: u64 = 256 * 1024 * 1024;

/// `path`'s extension, lower case, if a background or an icon may be it: a
/// picture's or a video's.
pub(crate) fn background_extension(path: &Path) -> Result<String, String> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    match extension.map(str::to_ascii_lowercase) {
        Some(extension) if VIDEOS.contains(&extension.as_str()) => Ok(extension),
        _ => picture_extension(path),
    }
}

/// `path`'s extension, lower case, if it's a picture BACKCORD reads.
pub(crate) fn picture_extension(path: &Path) -> Result<String, String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|extension| ["png", "jpg", "jpeg", "webp", "gif"].contains(&extension.as_str()))
        .ok_or_else(|| "not a picture BACKCORD reads".to_owned())
}

/// Removes the data folder's `name.*` but `kept`.
fn clear_others(root: &Path, name: &str, kept: &Path) {
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|file| file.starts_with(&format!("{name}.")))
                && entry.path() != kept
                && let Err(error) = std::fs::remove_file(entry.path())
            {
                tracing::debug!(%error, "could not remove the old background");
            }
        }
    }
}

/// The pictures of an exported look: which they are. Up to 64 MB each,
/// they're read off the window's thread, once there's a file to write.
pub struct LookPictures {
    built_in: bool,
    backdrop: Option<String>,
    home_icon: Option<String>,
}

impl LookPictures {
    pub fn of(prefs: &crate::layout::Prefs) -> Self {
        Self {
            built_in: built_in(prefs),
            backdrop: prefs.backdrop.clone(),
            home_icon: prefs.home_icon.clone(),
        }
    }

    /// Reads them into `look` ([`look_export`]), in base64. What the file
    /// goes without, to say: one over 64 MB, which Import wouldn't take, or
    /// one that can't be read.
    #[must_use]
    pub fn put_in(&self, look: &mut serde_json::Value) -> Option<&'static str> {
        let picture = |file: &Option<String>| {
            let path = Path::new(file.as_deref()?);
            let extension = background_extension(path).ok()?;
            // One larger isn't taken in again.
            if std::fs::metadata(path).ok()?.len() > MOST_PICTURE {
                return None;
            }
            let bytes = std::fs::read(path).ok()?;
            Some(serde_json::json!({ "type": extension, "data": base64(&bytes) }))
        };
        look["backdrop"] = if self.built_in {
            serde_json::json!({ "type": "png", "data": base64(BUILT_IN_PICTURE) })
        } else {
            serde_json::json!(picture(&self.backdrop))
        };
        look["home_icon"] = serde_json::json!(picture(&self.home_icon));
        let lacks = |file: &Option<String>, key: &str| {
            file.as_deref().is_some_and(|file| !file.is_empty()) && look[key].is_null()
        };
        let backdrop = lacks(&self.backdrop, "backdrop");
        let home_icon = lacks(&self.home_icon, "home_icon");
        match (backdrop, home_icon) {
            (true, true) => Some(
                "Its background and Direct messages icon aren't in it: they can't be read or are over 64 MB.",
            ),
            (true, false) => Some("Its background isn't in it: it can't be read or is over 64 MB."),
            (false, true) => {
                Some("Its Direct messages icon isn't in it: it can't be read or is over 64 MB.")
            }
            (false, false) => None,
        }
    }
}

/// The look beside a theme's colours, as Export writes it: neon, on the
/// rings and on icons, both
/// roundnesses, the background's sliders and point and the menus'; what was
/// never set as the theme has it. The background and DM icon pictures
/// themselves are for [`LookPictures::put_in`].
pub fn look_export(prefs: &crate::layout::Prefs) -> serde_json::Value {
    serde_json::json!({
        "neon_glow": prefs.neon_glow.or(prefs.defaults.neon_glow),
        "neon_icons": prefs.neon_icons_on(),
        "neon_icons_glow": prefs.neon_icons_level(),
        "corners": prefs.corners,
        "round": prefs.round,
        "colour_theme": prefs.colour_theme,
        "backdrop_blur": prefs.backdrop_blur,
        "backdrop_opacity": prefs.backdrop_opacity.or(built_in_opacity(prefs)),
        "backdrop_x": prefs.backdrop_x,
        "backdrop_y": prefs.backdrop_y,
        "panel_blur": prefs.panel_blur,
        "menu_opacity": prefs.menu_opacity,
        "menu_blur": prefs.menu_blur,
        "profile_blur": prefs.profile_blur,
        "backdrop": null,
        "home_icon": null,
    })
}

/// An imported look on its way in: the theme that came with it, and what was
/// chosen of the background by then. A choice made since is newer, and wins.
#[derive(Clone, Debug)]
pub struct Import {
    theme: String,
    choices: u64,
    look: Arc<serde_json::Value>,
}

impl Import {
    /// Whether nothing newer was chosen: another theme, a color theme (the
    /// import took off the one before), a background or an icon.
    fn newest(&self, app: &App) -> bool {
        app.themes.chosen_id() == self.theme
            && app.layout.prefs.colour_theme.is_none()
            && app.backdrop.choices.load(Ordering::Relaxed) == self.choices
    }
}

/// An imported look's pictures, the background and the DM home's icon: each
/// one's extension and bytes.
#[derive(Default)]
pub struct LookBytes([Option<(String, Vec<u8>)>; 2]);

impl std::fmt::Debug for LookBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LookBytes")
    }
}

/// An imported look's picture written to the data folder under a name of its
/// own, until it takes its place; one that never does goes with this.
#[derive(Debug)]
struct LookFile {
    fresh: PathBuf,
    name: &'static str,
    extension: String,
}

impl Drop for LookFile {
    fn drop(&mut self) {
        // Not there any more once it took its place.
        std::fs::remove_file(&self.fresh).ok();
    }
}

/// An imported look's pictures as written, the background and the DM home's
/// icon, or what to say of one that couldn't be.
#[derive(Debug, Default)]
pub struct LookFiles([Option<Result<LookFile, String>>; 2]);

impl LookFiles {
    /// Puts them in their places, in those of the ones before: where each
    /// went, or what to say.
    fn place(&self, root: &Path) -> [Option<Result<String, String>>; 2] {
        let _placing = PLACING.lock().unwrap_or_else(PoisonError::into_inner);
        self.0.each_ref().map(|file| {
            let file = match file.as_ref()? {
                Ok(file) => file,
                Err(why) => return Some(Err(why.clone())),
            };
            let target = root.join(format!("{}.{}", file.name, file.extension));
            let placed = take_place(root, file.name, &file.fresh, &target);
            Some(placed.map_err(|error| unsaved(&error)))
        })
    }
}

/// Numbers the imported looks written: two at once don't share a file.
static LOOKS: AtomicU64 = AtomicU64::new(0);

/// Held while a picture is put in the data folder: two at once wrote the
/// same file.
static PLACING: Mutex<()> = Mutex::new(());

/// What an imported look sets that the background holds, for the `theme`
/// it came with: its pictures written to the data folder, off the window's
/// thread as each may weigh 64 MB, then the messages that show them and its
/// sliders. Neon and the roundnesses are Settings' own.
pub fn look_import(theme: &str, look: serde_json::Value) -> Task<Message> {
    Task::done(message(Event::LookImport(theme.to_owned(), Arc::new(look))))
}

/// Decodes the pictures of the look `import` brings.
fn read_look(import: Import) -> Task<Message> {
    let look = import.look.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                LookBytes(["backdrop", "home_icon"].map(|key| look_picture(look.get(key)?)))
            })
            .await
            // It doesn't fail but by a panic, which the log has.
            .unwrap_or_default()
        },
        move |pictures| message(Event::LookRead(import, Arc::new(pictures))),
    )
}

/// Writes `pictures` to the data folder, under names of their own: what's
/// chosen meanwhile keeps its files. [`LookFiles::place`] puts them in place.
fn place_look(app: &App, import: Import, pictures: Arc<LookBytes>) -> Task<Message> {
    let root = app.client.root().to_owned();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let look = LOOKS.fetch_add(1, Ordering::Relaxed);
                let put = |picture: &Option<(String, Vec<u8>)>, name: &'static str| {
                    let (extension, bytes) = picture.as_ref()?;
                    let fresh = root.join(format!("look-{look}-{name}.{extension}"));
                    let target = root.join(format!("{name}.{extension}"));
                    if let Err(error) = write_fresh(&fresh, &target, bytes) {
                        return Some(Err(unsaved(&error)));
                    }
                    Some(Ok(LookFile {
                        fresh,
                        name,
                        extension: extension.clone(),
                    }))
                };
                let [backdrop, home_icon] = &pictures.0;
                LookFiles([put(backdrop, FILE), put(home_icon, ICON_FILE)])
            })
            .await
            .unwrap_or_default()
        },
        move |files| message(Event::LookPlaced(import, Arc::new(files))),
    )
}

/// A picture of an imported look, its extension and bytes; none if it isn't
/// one BACKCORD takes.
fn look_picture(item: &serde_json::Value) -> Option<(String, Vec<u8>)> {
    let extension = item.get("type")?.as_str()?.to_ascii_lowercase();
    background_extension(Path::new(&format!("x.{extension}"))).ok()?;
    let bytes = unbase64(item.get("data")?.as_str()?)?;
    (bytes.len() as u64 <= MOST_PICTURE).then_some((extension, bytes))
}

/// The messages that show an imported look, its pictures written.
fn look_shown(
    look: &serde_json::Value,
    backdrop: Option<Result<String, String>>,
    home_icon: Option<Result<String, String>>,
) -> Task<Message> {
    let number = |key: &str| {
        look.get(key)
            .and_then(serde_json::Value::as_u64)
            .map(|value| value.min(200) as u32)
    };
    let mut tasks = Vec::new();
    // The picture first: taking it puts its point back to the middle.
    if let Some(picked) = backdrop {
        tasks.push(Task::done(message(Event::Picked(Some(picked)))));
        let point = |key: &str| number(key).map(|value| value.min(100) as u8);
        tasks.push(Task::done(message(Event::Focus(
            point("backdrop_x"),
            point("backdrop_y"),
        ))));
    }
    if let Some(picked) = home_icon {
        tasks.push(Task::done(message(Event::IconPicked(Some(picked)))));
    }
    for (key, event) in [
        ("backdrop_opacity", Event::Opacity as fn(u32, bool) -> Event),
        ("backdrop_blur", Event::Blur),
        ("panel_blur", Event::PanelBlur),
        ("menu_opacity", Event::MenuOpacity),
        ("menu_blur", Event::MenuBlur),
        ("profile_blur", Event::ProfileBlur),
    ] {
        if let Some(value) = number(key) {
            tasks.push(Task::done(message(event(value.min(100), true))));
        }
    }
    let pictures = Task::batch(tasks);
    // Once those are done: a picture taken puts a color theme off.
    let blend = look
        .get("colour_theme")
        .and_then(|blend| serde_json::from_value(blend.clone()).ok());
    match blend {
        Some(blend) => pictures.chain(Task::done(message(Event::ColourTheme(blend)))),
        None => pictures,
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in standard base64, padded.
pub(crate) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(char::from(BASE64[(word >> (18 - 6 * at) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Standard base64, padded or not, white space skipped; none if it isn't.
pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut word, mut bits) = (0u32, 0u32);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        word = (word << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((word >> bits) as u8);
            word &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod base64_tests {
    #[test]
    fn base64_goes_there_and_back() {
        for bytes in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0, 255, 128, 7],
        ] {
            let text = super::base64(bytes);
            assert_eq!(super::unbase64(&text).as_deref(), Some(bytes), "{text}");
        }
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(super::base64(b"fo"), "Zm8=");
    }
}

/// The preview's height: the window's shape at [`PREVIEW`] wide.
fn preview_height(window: Size) -> f32 {
    (PREVIEW * window.height / window.width.max(1.0)).clamp(120.0, 320.0)
}

/// Themes' Transparency and blur: menus' and dialogs' opacity, and the
/// blur of the window under them and under profile cards.
pub fn menu_sliders<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let opacity = u32::from(prefs.menu_opacity.unwrap_or(100).min(100));
    let blur = u32::from(menu_blur(prefs));
    let profile = u32::from(profile_blur(prefs));
    let slider = |label: &'a str,
                  value: u32,
                  make: fn(u32, bool) -> Event,
                  note: &'a str|
     -> Element<'a, Message> {
        column![
            crate::controls::slider(label, value, 100, move |value| message(make(value, false)))
                .mark(false)
                .on_release(message(make(value, true)))
                .typed(move |value| message(make(value, true)))
                .view(theme),
            form::note(theme, note),
        ]
        .spacing(6)
        .into()
    };
    vec![
        slider(
            backcord_iced_kit::i18n::tr("Menu opacity"),
            opacity,
            Event::MenuOpacity,
            backcord_iced_kit::i18n::tr(
                "Settings, right-click menus, the call's menus, the soundboard and profile cards.",
            ),
        ),
        slider(
            backcord_iced_kit::i18n::tr("Menu blur (0 off)"),
            blur,
            Event::MenuBlur,
            backcord_iced_kit::i18n::tr(
                "Blurs the window behind menus while they're not fully opaque.",
            ),
        ),
        slider(
            backcord_iced_kit::i18n::tr("Profile card blur (0 off)"),
            profile,
            Event::ProfileBlur,
            backcord_iced_kit::i18n::tr("The same, behind profile cards."),
        ),
    ]
}

/// What Themes' Reset of transparency and blur, and of the background,
/// send.
pub fn reset_menus() -> Message {
    message(Event::ResetMenus)
}

pub fn reset_background() -> Message {
    message(Event::ResetBackground)
}

/// Whether Themes' transparency and blur, and the background's sliders,
/// are as they first were, for their Reset.
pub fn menus_unset(prefs: &crate::layout::Prefs) -> bool {
    prefs.menu_opacity.is_none() && prefs.menu_blur.is_none() && prefs.profile_blur.is_none()
}

pub fn background_unset(prefs: &crate::layout::Prefs) -> bool {
    prefs.backdrop_x.is_none()
        && prefs.backdrop_y.is_none()
        && prefs.backdrop_blur.is_none()
        && prefs.backdrop_opacity.is_none()
        && prefs.panel_blur.is_none()
        && !(prefs.defaults.backdrop && prefs.backdrop_off == Some(true))
}

/// The custom background as Themes' preview draws it under its grounds:
/// the picture as made and its veil of `chat`, with a haze for as far as
/// the blur's slider is ahead of the picture made (it's made again once
/// let go of); and how solid the grounds over it stay. None without one.
pub fn preview_ground<'a>(
    ctx: crate::ctx::Ctx<'a>,
    chat: iced::Color,
) -> Option<(Element<'a, Message>, f32)> {
    let chosen = chosen(&ctx.layout.prefs)?;
    let shown = ctx
        .backdrop
        .shown
        .as_ref()
        .filter(|shown| shown.file == chosen.file)?;
    let solid = 1.0 - f32::from(chosen.opacity.min(100)) / 100.0;
    let ahead = f32::from(chosen.blur.saturating_sub(shown.blur)) / 100.0;
    let wash = |a: f32| -> Element<'a, Message> {
        container(iced::widget::Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(iced::Color { a, ..chat }))
            .into()
    };
    Some((
        stack![
            drawn(shown, chosen.focus, ctx.plays),
            wash(solid),
            wash((1.0 - solid) * 0.7 * ahead),
        ]
        .into(),
        solid,
    ))
}

/// Appearance's DM home picture: the one shown, Choose image and Reset.
pub fn icon_settings<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = crate::theme::rgb(theme.text);
    let custom = ctx.layout.prefs.home_icon.is_some();
    let mut buttons = row![
        action(
            theme,
            backcord_iced_kit::i18n::tr("Choose image"),
            Kind::Plain,
            Some(message(Event::PickIcon)),
        )
        .small()
        .icon(ctx.look.icon(Icon::Image, 16, ink)),
    ]
    .spacing(8);
    if custom {
        buttons = buttons.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Reset"),
                Kind::Plain,
                Some(message(Event::ResetIcon)),
            )
            .small()
            .icon(ctx.look.icon(Icon::Trash, 16, ink))
            .exact(),
        );
    }
    let side = crate::rail::TILE as u32;
    let theme_of = ctx.themes.look_id(ctx.themes.chosen_id());
    let still = || crate::rail::home_face(&ctx.layout.prefs, theme_of, side);
    let moving = ctx.backdrop.moving_icon(crate::rail::TILE, ctx.plays);
    let face: Element<'a, Message> = moving.unwrap_or_else(|| match still() {
        Some(handle) => image(handle)
            .width(crate::rail::TILE)
            .height(crate::rail::TILE)
            .into(),
        None => iced::widget::Space::new().width(crate::rail::TILE).into(),
    });
    column![
        form::beside(
            form::heading(theme, backcord_iced_kit::i18n::tr("DIRECT MESSAGES ICON")),
            buttons,
        ),
        row![
            face,
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "The picture at the top left, over your direct messages: any picture, GIF or video, cut square and fitted to its size. One that moves plays forth and back.",
                ),
            )
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(12)
    .into()
}

/// Themes' Background: Choose image and Remove, and with a picture its
/// preview to drag it in and the blur's and opacity's sliders.
pub fn background_settings<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let ink = crate::theme::rgb(theme.text);
    let chosen = chosen(prefs);
    let mut buttons = row![
        action(
            theme,
            backcord_iced_kit::i18n::tr("Choose image"),
            Kind::Plain,
            Some(message(Event::Pick)),
        )
        .small()
        .icon(ctx.look.icon(Icon::Image, 16, ink)),
    ]
    .spacing(8);
    // In a server with a wallpaper of its own, these are still the usual one's.
    let here = chosen.is_some() && prefs.backdrop_here.is_some();
    if chosen.is_some() && (!here || usual_file(prefs).is_some()) {
        buttons = buttons.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Remove"),
                Kind::Plain,
                Some(message(Event::Remove)),
            )
            .small()
            .icon(ctx.look.icon(Icon::Trash, 16, ink))
            .exact(),
        );
    }
    // An era theme's wallpaper: one's own picture of it, named for the
    // theme, in a folder of BACKCORD's.
    let era = crate::theme_kits::Kit::among(ctx.themes, ctx.themes.usual_of(&theme.id));
    if era.is_some() {
        buttons = buttons.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Wallpapers folder"),
                Kind::Plain,
                Some(message(Event::EraWallpapers)),
            )
            .small()
            .icon(ctx.look.icon(Icon::Folder, 16, ink)),
        );
    }
    let mut group: Vec<Element<'a, Message>> = vec![buttons.into()];
    if here {
        group.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "This server has its own wallpaper. The one you choose here shows everywhere else.",
            ),
        ));
    }
    if crate::colour_theme::on(prefs) {
        group.push(
            text(backcord_iced_kit::i18n::tr(
                "The color theme is in the background's place. Choosing a picture removes it.",
            ))
            .size(13)
            .color(theme.muted)
            .into(),
        );
    }
    if let Some(kit) = era {
        group.push(
            text(backcord_iced_kit::i18n::t(format!(
                "To use a picture of your own as this theme's wallpaper, put it in the wallpapers folder named {}.jpg (or .png), then restart.",
                kit.id()
            )))
            .size(13)
            .color(theme.muted)
            .into(),
        );
    }
    let Some(chosen) = chosen else {
        return group;
    };
    let height = preview_height(ctx.look.window);
    let ground = theme.chat;
    let edge = theme.edge;
    let shown = ctx
        .backdrop
        .shown
        .as_ref()
        .filter(|shown| shown.file == chosen.file);
    // The window's ground under it, as the window has it.
    let face: Element<'a, Message> = match shown {
        Some(shown) => stack![
            container(text(""))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| crate::style::fill(ground)),
            drawn(shown, chosen.focus, ctx.plays),
        ]
        .into(),
        None => container(
            text(if ctx.backdrop.unreadable.as_deref() == Some(chosen.file) {
                backcord_iced_kit::i18n::tr("Couldn't read this picture.")
            } else {
                backcord_iced_kit::i18n::tr("Loading...")
            })
            .size(14)
            .color(theme.muted),
        )
        .center(Length::Fill)
        .into(),
    };
    let preview = container(face)
        .width(PREVIEW)
        .height(height)
        .clip(true)
        .style(move |_| container::Style {
            border: Border {
                color: edge,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        });
    let preview = mouse_area(preview)
        .interaction(if here {
            mouse::Interaction::None
        } else if ctx.backdrop.grab.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        })
        .on_move(|point| message(Event::Move(point)))
        .on_press(message(Event::Press))
        .on_release(message(Event::Release))
        .on_exit(message(Event::Release));
    let blur = u32::from(chosen.blur);
    let opacity_value = u32::from(chosen.opacity);
    let panels = u32::from(panel_blur(prefs));
    group.extend([
        column![
            preview,
            form::note(
                theme,
                if here {
                    backcord_iced_kit::i18n::tr("A server's own wallpaper shows its middle.")
                } else {
                    backcord_iced_kit::i18n::tr(
                        "Drag the preview to choose which part of the picture shows.",
                    )
                },
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("A GIF or a video plays forth and back."),
            ),
        ]
        .spacing(6)
        .align_x(Alignment::Start)
        .into(),
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Background blur (0 off)"),
                blur,
                100,
                |value| message(Event::Blur(value, false)),
            )
            .on_release(message(Event::Blur(blur, true)))
            .typed(|value| message(Event::Blur(value, true)))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Made again when you let go of the slider."),
            ),
        ]
        .spacing(6)
        .into(),
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Background opacity"),
                opacity_value,
                100,
                |value| message(Event::Opacity(value, false)),
            )
            .on_release(message(Event::Opacity(opacity_value, true)))
            .typed(|value| message(Event::Opacity(value, true)))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("How much of the picture shows through the window."),
            ),
        ]
        .spacing(6)
        .into(),
        column![
            crate::controls::slider(
                backcord_iced_kit::i18n::tr("Panel blur (0 off)"),
                panels,
                100,
                |value| message(Event::PanelBlur(value, false)),
            )
            .on_release(message(Event::PanelBlur(panels, true)))
            .typed(|value| message(Event::PanelBlur(value, true)))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Frosted glass under the server list, the channel list and the member list, while the chat shows the picture as above. Made again when you let go of the slider.",
                ),
            ),
        ]
        .spacing(6)
        .into(),
    ]);
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A background with no rows or no columns blurs and crops to
    /// nothing, never a panic.
    #[test]
    fn a_background_of_no_size_blurs_and_crops_without_a_panic() {
        assert!(blurred(500, 0, &[], 100).is_empty());
        assert!(blurred(0, 500, &[], 100).is_empty());
        let cut = crop(0, 0, Size::new(100.0, 50.0), (0.5, 0.5));
        assert_eq!((cut.width, cut.height), (1, 1));
    }

    /// The large still of a background that moves goes once it plays, not
    /// before.
    #[test]
    fn a_moving_backgrounds_large_still_goes_once_it_plays() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        let moving = runtime
            .block_on(Moving::read(gif.into(), (90, 90), |_, _, _| {}))
            .expect("it moves");
        let still = Handle::from_rgba(2, 2, vec![255; 16]);
        let mut shown = Shown {
            file: gif.into(),
            blur: 0,
            width: 2,
            height: 2,
            handle: Some(still.clone()),
            moving: Some(moving.clone()),
        };
        shown.let_go_of_still();
        let shows = shown.handle.as_ref().map(Handle::id);
        assert_eq!(shows, Some(still.id()), "it shows until then");
        let every = std::time::Duration::from_millis(33);
        moving.ask(std::time::Instant::now(), every);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !moving.begun() {
            assert!(std::time::Instant::now() < until, "none came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        shown.let_go_of_still();
        assert!(shown.handle.is_none());
    }

    /// Another picture chosen takes the place of the one before, even when
    /// it's that very file; one that can't be copied leaves it there.
    #[test]
    fn a_picture_that_cant_be_copied_leaves_the_one_before() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let picked = root.join("cat.JPG");
        std::fs::write(&picked, b"cat").expect("a picture");
        let names = || {
            let mut names: Vec<String> = std::fs::read_dir(root)
                .expect("the folder")
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        std::fs::write(root.join("backdrop.png"), b"before").expect("one before");
        let put = copy_in(root, &picked).expect("copied");
        assert_eq!(Path::new(&put), root.join("backdrop.jpg"));
        assert_eq!(names(), ["backdrop.jpg", "cat.JPG"]);
        copy_in(root, Path::new(&put)).expect("the one shown");
        assert_eq!(std::fs::read(&put).expect("still there"), b"cat");

        let unread = Err("BACKCORD couldn't read that picture.".to_owned());
        assert_eq!(copy_in(root, &root.join("notes.txt")), unread);
        assert_eq!(copy_in(root, &root.join("gone.png")), unread);
        // One too large says that, not that it doesn't read.
        let large = std::fs::File::create(root.join("large.png")).expect("a file");
        large.set_len(MOST_PICTURE + 1).expect("its size");
        drop(large);
        let too_large = Err("The file is larger than 64 MB.".to_owned());
        assert_eq!(copy_in(root, &root.join("large.png")), too_large);
        std::fs::remove_file(root.join("large.png")).expect("gone again");
        // A folder where the new one is written first.
        std::fs::create_dir(root.join("new-backdrop.gif")).expect("in the way");
        assert!(put_as(root, FILE, "gif", b"new").is_err());
        assert_eq!(std::fs::read(&put).expect("still there"), b"cat");
        // A folder where it goes: the one before went with it.
        std::fs::create_dir_all(root.join("backdrop.png").join("full")).expect("in the way");
        assert!(put_as(root, FILE, "png", b"new").is_err());
        assert_eq!(std::fs::read(&put).expect("still there"), b"cat");
        assert!(!root.join("new-backdrop.png").exists());
    }

    /// BACKDOOR's own background reads as the picture it is, and goes in
    /// an exported look as one of the person's own does.
    #[test]
    fn the_built_in_background_decodes_and_exports() {
        let (width, height, pixels) = picture(Path::new(BUILT_IN), 0).expect("a picture");
        assert_eq!((width, height), (1254, 1254));
        assert_eq!(pixels.len(), 1254 * 1254 * 4);
        let mut prefs = crate::layout::Prefs::default();
        assert_eq!(shown_file(&prefs), None, "no other theme has one");
        prefs.take_theme("backdoor");
        assert_eq!(shown_file(&prefs), Some(BUILT_IN));
        let mut look = look_export(&prefs);
        assert!(look["backdrop"].is_null(), "read once there's a file");
        assert_eq!(LookPictures::of(&prefs).put_in(&mut look), None);
        assert_eq!(look["backdrop_opacity"], 10);
        assert_eq!(look["neon_icons"], prefs.defaults.neon_icons);
        assert_eq!(look["neon_icons_glow"], prefs.neon_icons_level());
        assert_eq!(look["backdrop"]["type"], "png");
        assert_eq!(
            unbase64(look["backdrop"]["data"].as_str().expect("its data")).as_deref(),
            Some(BUILT_IN_PICTURE)
        );
        // A picture of one's own goes in its place.
        prefs.backdrop = Some("mine.png".to_owned());
        assert_eq!(shown_file(&prefs), Some("mine.png"));
    }

    /// A background or an icon the exported file goes without is said:
    /// Export told that all was well.
    #[test]
    fn an_exported_look_says_what_it_goes_without() {
        let folder = tempfile::tempdir().expect("a folder");
        let large = folder.path().join("large.mp4");
        let file = std::fs::File::create(&large).expect("a file");
        file.set_len(MOST_PICTURE + 1).expect("room");
        let small = folder.path().join("small.png");
        std::fs::write(&small, b"cat").expect("a file");
        let shown = |path: &Path| Some(path.to_string_lossy().into_owned());
        let said = |backdrop: Option<String>, home_icon: Option<String>| {
            LookPictures {
                built_in: false,
                backdrop,
                home_icon,
            }
            .put_in(&mut serde_json::json!({}))
        };
        assert_eq!(said(None, None), None);
        assert_eq!(said(shown(&small), shown(&small)), None);
        let background = said(shown(&large), shown(&small)).expect("said");
        assert!(background.starts_with("Its background isn't"));
        let icon = said(None, shown(&folder.path().join("gone.png"))).expect("said");
        assert!(icon.starts_with("Its Direct messages icon"));
        assert!(said(shown(&large), shown(&large)).is_some());
        for words in [background, icon] {
            assert!(backcord_iced_kit::i18n::known(words), "{words}");
        }
    }

    #[test]
    fn the_cut_fills_the_box_round_its_focus() {
        // A wide picture in a square box: cut at its left, middle, right.
        let size = Size::new(100.0, 100.0);
        assert_eq!(
            crop(400, 200, size, (0.0, 0.5)),
            Rectangle {
                x: 0,
                y: 0,
                width: 200,
                height: 200
            }
        );
        assert_eq!(crop(400, 200, size, (0.5, 0.5)).x, 100);
        assert_eq!(crop(400, 200, size, (1.0, 0.5)).x, 200);
        // A tall one in a wide box: cut down it.
        let wide = Size::new(200.0, 100.0);
        assert_eq!(
            crop(200, 400, wide, (0.5, 1.0)),
            Rectangle {
                x: 0,
                y: 300,
                width: 200,
                height: 100
            }
        );
    }

    #[test]
    fn the_blur_smooths_and_keeps_a_flat_picture() {
        let (width, height) = (16, 8);
        let mut flat = vec![120u8; width * height * 4];
        box_blur(&mut flat, width, height, 3);
        assert!(flat.iter().all(|byte| *byte == 120));
        let mut edge = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in width / 2..width {
                edge[(y * width + x) * 4] = 255;
            }
        }
        box_blur(&mut edge, width, height, 2);
        let red = |x: usize| edge[(4 * width + x) * 4];
        assert!(
            red(0) < red(width / 2 - 1)
                && red(width / 2 - 1) < red(width / 2)
                && red(width / 2) < red(width - 1)
        );
        assert_eq!(blur_radius(1280, 720, 0), 0);
        assert_eq!(blur_radius(1200, 720, 100), 50);
    }
}
