//! The era themes' looks beyond their colours (see "Era themes" in
//! docs/themes.md): Y2K, Frutiger Aero, Windows XP and Windows 7 each lay
//! a wallpaper under the window (a picture of one's own in the wallpapers
//! folder, else the one built in, else one painted here from shapes and
//! gradients) and let it through their grounds as glass; each has its
//! emoji set, made of Twemoji's (`emojiplus_packs::Style`), and its icon
//! pack (`icon_pack`). A background picture chosen in Appearance still
//! goes over the wallpaper, and a set chosen in Emoji Packs over the
//! theme's.

use std::{
    cell::Cell,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use iced::{ContentFit, Element, Length, advanced::image::Handle, widget::image};

use backcord_iced_kit::icons::Pack;

use crate::{
    app::{App, Message},
    emojiplus_packs::Style,
};

/// An era theme with a wallpaper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Y2k,
    Aero,
    Xp,
    Seven,
}

impl Kit {
    #[cfg(test)]
    pub const ALL: [Kit; 4] = [Kit::Y2k, Kit::Aero, Kit::Xp, Kit::Seven];

    /// The kit of a theme, by its id.
    pub fn of(id: &str) -> Option<Kit> {
        match id {
            "y2k" => Some(Kit::Y2k),
            "frutiger-aero" => Some(Kit::Aero),
            "windows-xp" => Some(Kit::Xp),
            "windows-7" => Some(Kit::Seven),
            _ => None,
        }
    }

    /// The kit of the theme `id` as the window has it: its own, or, for a
    /// theme of the person's own, that of the built-in one it was copied
    /// from (Appearance copies a built-in theme as one changes a colour).
    pub fn among(themes: &crate::themes::Themes, id: &str) -> Option<Kit> {
        Kit::of(id).or_else(|| {
            let copy = themes.custom.iter().find(|custom| custom.id == id)?;
            Kit::of(copy.base)
        })
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Its theme's id, which names its wallpaper of one's own.
    pub fn id(self) -> &'static str {
        match self {
            Kit::Y2k => "y2k",
            Kit::Aero => "frutiger-aero",
            Kit::Xp => "windows-xp",
            Kit::Seven => "windows-7",
        }
    }
}

/// The kit of the theme `id`, a copy's and the one the theme editor shows
/// included.
/// A server's own theme brings no wallpaper: the chosen one's stays.
fn kit_of(app: &App, id: &str) -> Option<Kit> {
    Kit::of(look_of(app, app.themes.usual_of(id)))
}

/// The theme whose look beyond its colours (icons, emoji, face) `id` has:
/// the built-in one it was copied from, an era theme, Discord Phoenix,
/// Terminal or any other, else itself.
pub fn look_of<'a>(app: &'a App, id: &'a str) -> &'a str {
    let editor = app
        .win
        .settings
        .get()
        .and_then(|settings| settings.editor.as_ref())
        .filter(|editor| editor.editing.as_deref().unwrap_or("editing") == id);
    match editor {
        Some(editor) => editor.base,
        None => app.themes.look_id(id),
    }
}

/// The emoji a theme draws, by its id, when Emoji Packs chose none.
pub fn emoji(id: &str) -> Option<Style> {
    match id {
        "terminal" => Some(Style::Pixel),
        "y2k" => Some(Style::Y2k),
        "frutiger-aero" => Some(Style::Aero),
        "windows-xp" => Some(Style::Xp),
        "windows-7" => Some(Style::Seven),
        _ => None,
    }
}

/// The icon pack a theme draws, by its id, over the one chosen in Icons:
/// 8-bit for Terminal and Y2K, glossy for Windows XP, bubbles for
/// Frutiger Aero, glass for Windows 7.
pub fn icon_pack(id: &str) -> Option<Pack> {
    match id {
        "terminal" | "y2k" => Some(Pack::Pixel),
        "windows-xp" => Some(Pack::Glossy),
        "frutiger-aero" => Some(Pack::Bubble),
        "windows-7" => Some(Pack::Glass),
        _ => None,
    }
}

// The icon pack of the theme shown (`App::take_look`), for
// `icon_skins::apply_pack`; the window's thread's own.
thread_local! {
    static PACK: Cell<Option<Pack>> = const { Cell::new(None) };
}

pub fn set_icon_pack(pack: Option<Pack>) {
    PACK.with(|shown| shown.set(pack));
}

pub fn icon_pack_now() -> Option<Pack> {
    PACK.with(Cell::get)
}

/// The wallpapers' size: cut to fill the window.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

/// The folder in BACKCORD's own where a picture named for an era theme
/// (`windows-xp.jpg`, `windows-7.png`, `frutiger-aero.webp`, `y2k.png`)
/// is its wallpaper instead of the one built in.
pub const WALLPAPERS: &str = "wallpapers";

/// Each kit's wallpaper built in (`assets/wallpapers/`, credited in its
/// CREDITS.md). To take one out, delete its file and make its arm here
/// `None`: its theme then paints its own (`paint`).
fn built_in(kit: Kit) -> Option<&'static [u8]> {
    Some(match kit {
        Kit::Y2k => include_bytes!("../assets/wallpapers/y2k.png"),
        Kit::Aero => include_bytes!("../assets/wallpapers/frutiger-aero.png"),
        Kit::Xp => include_bytes!("../assets/wallpapers/windows-xp.png"),
        Kit::Seven => include_bytes!("../assets/wallpapers/windows-7.png"),
    })
}

/// A picture's file, read as a wallpaper: straight RGBA.
fn decoded(bytes: &[u8]) -> Option<Handle> {
    let picture = ::image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut pixels = picture.into_raw();
    // The renderer's order: on the CPU, BGRA, else red and blue swap.
    crate::paint::to_native(&mut pixels);
    Some(Handle::from_rgba(width, height, pixels))
}

/// The kinds of picture a wallpaper of one's own may be.
const KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

/// A kit's wallpaper, as this run has it.
enum Wallpaper {
    None,
    /// Being made, off the window's thread.
    Making,
    /// Made, and whether it's a picture (one's own or built in) rather than
    /// painted.
    Made(Handle, bool),
}

/// The wallpapers made, about 4 MB each and 8 with a picture of one's own
/// size: all those shown while Settings is open, where themes are tried one
/// after another, and only the one in use once it's closed.
struct Wallpapers {
    kits: [Wallpaper; 4],
    /// The kit shown.
    shown: Option<usize>,
    /// The one before it, which shows on until the new one is made.
    before: Option<usize>,
    /// Settings is open: none is let go.
    trying: bool,
}

impl Wallpapers {
    const fn new() -> Self {
        Self {
            kits: [const { Wallpaper::None }; 4],
            shown: None,
            before: None,
            trying: false,
        }
    }

    fn made(&self, at: usize) -> Option<(Handle, bool)> {
        match &self.kits[at] {
            Wallpaper::Made(picture, own) => Some((picture.clone(), *own)),
            Wallpaper::None | Wallpaper::Making => None,
        }
    }

    /// The kit `at` shows from now on; whether its wallpaper is still to be
    /// made, which is the caller's to begin.
    fn show(&mut self, at: usize) -> bool {
        if self.shown != Some(at)
            && let Some(before) = self.shown.replace(at)
            && self.made(before).is_some()
        {
            self.before = Some(before);
        }
        let begins = matches!(self.kits[at], Wallpaper::None);
        if begins {
            self.kits[at] = Wallpaper::Making;
        }
        self.let_go();
        begins
    }

    /// What's drawn: the shown kit's, or the one before it while that is
    /// being made, so going from one to the next doesn't flash.
    fn drawn(&self) -> Option<(Handle, bool)> {
        self.made(self.shown?)
            .or_else(|| self.before.and_then(|before| self.made(before)))
    }

    /// Lets go of those neither shown nor drawn, unless themes are tried.
    fn let_go(&mut self) {
        if self.shown.is_none_or(|shown| self.made(shown).is_some()) {
            self.before = None;
        }
        if self.trying {
            return;
        }
        for (at, kit) in self.kits.iter_mut().enumerate() {
            let used = [self.shown, self.before].contains(&Some(at));
            if !used && matches!(kit, Wallpaper::Made(..)) {
                *kit = Wallpaper::None;
            }
        }
    }
}

thread_local! {
    /// The window's own thread's, which draws them; one made on another
    /// thread is put here by it.
    static MADE_SO_FAR: Arc<Mutex<Wallpapers>> = Arc::new(Mutex::new(Wallpapers::new()));
}

fn lock(wallpapers: &Mutex<Wallpapers>) -> MutexGuard<'_, Wallpapers> {
    wallpapers.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Told as one is made.
static MADE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// A kit's wallpaper: a picture of one's own in the wallpapers folder,
/// else the one built in, else painted. Reading files and decoding take a
/// moment, so it's done on a thread of its own (`wallpaper`).
fn make(root: &std::path::Path, kit: Kit) -> (Handle, bool) {
    let folder = root.join(WALLPAPERS);
    let picture = KINDS
        .iter()
        .find_map(|kind| {
            let file = folder.join(format!("{}.{kind}", kit.id()));
            let picture = backcord_core::chat::decode_picture_at(&file, 2560, 1440)?;
            Some(Handle::from_rgba(
                picture.width,
                picture.height,
                picture.rgba.to_vec(),
            ))
        })
        .or_else(|| built_in(kit).and_then(decoded));
    match picture {
        Some(picture) => (picture, true),
        None => {
            let mut pixels = paint(kit, WIDTH, HEIGHT);
            crate::paint::to_native(&mut pixels);
            (Handle::from_rgba(WIDTH, HEIGHT, pixels), false)
        }
    }
}

/// The wallpaper to draw for `kit`, and whether it's a picture rather than
/// painted: its own, or, while that's still being made, which the first call
/// starts, the one drawn before it; none without one.
fn wallpaper(root: &std::path::Path, kit: Kit) -> Option<(Handle, bool)> {
    let at = kit.index();
    let wallpapers = MADE_SO_FAR.with(Arc::clone);
    let mut now = lock(&wallpapers);
    if now.show(at) {
        let (root, wallpapers) = (root.to_owned(), wallpapers.clone());
        backcord_core::backcord_discord::threads::on_its_own("backcord-wallpaper", move || {
            let (picture, own) = make(&root, kit);
            let mut now = lock(&wallpapers);
            now.kits[at] = Wallpaper::Made(picture, own);
            // Another theme may show by now, and the one before isn't drawn.
            now.let_go();
            drop(now);
            MADE.notify_one();
        });
    }
    now.drawn()
}

/// Lets go of the wallpapers not in use, once the theme or the background
/// changed or Settings opened or closed (`App::settle`, `App::show_theme`).
pub fn follow(app: &App) {
    MADE_SO_FAR.with(|wallpapers| {
        let mut now = lock(wallpapers);
        now.trying = app.win.settings.is_open();
        if kit_of(app, &app.theme.id).is_none() || crate::backdrop::showing(app) {
            now.shown = None;
        }
        now.let_go();
    });
}

/// Each time a wallpaper was made, also before anyone listened.
pub fn made() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::unfold((), |()| async {
        MADE.notified().await;
        Some(((), ()))
    })
}

/// Whether the theme shown waits for its wallpaper: while it does, the
/// window listens for it ([`made`], `App::subscription`) to show it once
/// it's made.
pub fn waiting(app: &App) -> bool {
    kit_of(app, &app.theme.id).is_some_and(|kit| {
        !crate::backdrop::showing(app)
            && MADE_SO_FAR.with(|wallpapers| lock(wallpapers).made(kit.index()).is_none())
    })
}

/// A kit's wallpaper made at once, on this thread, and shown from now on: for
/// tests, which look at the window straight away.
#[cfg(test)]
pub fn make_now(root: &std::path::Path, id: &str) {
    if let Some(kit) = Kit::of(id) {
        MADE_SO_FAR.with(|wallpapers| {
            let mut now = lock(wallpapers);
            now.show(kit.index());
            // The view may have had a thread begin it.
            if now.made(kit.index()).is_none() {
                let (picture, own) = make(root, kit);
                now.kits[kit.index()] = Wallpaper::Made(picture, own);
                now.let_go();
            }
        });
    }
}

/// Whether the wallpaper of the theme `id` is kept, for tests.
#[cfg(test)]
pub fn keeps(id: &str) -> bool {
    Kit::of(id).is_some_and(|kit| {
        MADE_SO_FAR.with(|wallpapers| lock(wallpapers).made(kit.index()).is_some())
    })
}

/// How much the veil hides a wallpaper: enough that light text reads over
/// the brightest of the painted ones; more over a picture (built in or
/// one's own), whose clouds and streaks are nearly white: enough that the
/// quiet ink reads over them too without becoming the text's own
/// ([`see_through`]).
fn veil(kit: Kit, own: bool) -> f32 {
    match (kit, own) {
        (_, false) => VEIL,
        (Kit::Y2k | Kit::Aero, true) => 0.76,
        (Kit::Xp, true) => 0.78,
        (Kit::Seven, true) => 0.72,
    }
}

/// Under the window: the theme's wallpaper.
pub fn backdrop(app: &App) -> Option<Element<'_, Message>> {
    let kit = kit_of(app, &app.theme.id)?;
    if crate::backdrop::showing(app) {
        return None;
    }
    // A veil of the theme's chat ground over it, as a background picture
    // of one's own has: the chat has no ground of its own to dim it.
    let mut ground = app.theme_solid.chat;
    // Until it's made, and with none before it, the theme's own ground, so
    // the glass over it reads.
    let Some((picture, own)) = wallpaper(app.client.root(), kit) else {
        return Some(
            iced::widget::container(iced::widget::Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| crate::style::fill(ground))
                .into(),
        );
    };
    ground.a = veil(kit, own);
    Some(
        iced::widget::stack![
            image(picture)
                .content_fit(ContentFit::Cover)
                .width(Length::Fill)
                .height(Length::Fill),
            iced::widget::container(iced::widget::Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| iced::widget::container::Style {
                    background: Some(ground.into()),
                    ..Default::default()
                }),
        ]
        .into(),
    )
}

/// How much the veil hides the wallpaper: enough that light text reads
/// over the brightest of them.
const VEIL: f32 = 0.6;

/// `theme` as the window shows it over the wallpaper: its grounds glass,
/// the chat clearest; text, fields and buttons stay as they are, but for the
/// quiet ink, links, mentions and what went wrong, which read over it.
pub fn see_through(
    app: &App,
    mut theme: backcord_iced_kit::theme::Theme,
) -> backcord_iced_kit::theme::Theme {
    let Some(kit) = kit_of(app, &theme.id) else {
        return theme;
    };
    if crate::backdrop::showing(app) {
        return theme;
    }
    // The quiet ink (a message's time, a list's heading), links, mentions and
    // what went wrong, as they read where the wallpaper is nearest to them
    // under its veil, white in a dark theme and black in a light copy: a
    // shade nearer the text's.
    let nearest = if theme.dark {
        iced::Color::WHITE
    } else {
        iced::Color::BLACK
    };
    let ground = crate::theme::mix(app.theme_solid.chat, nearest, veil(kit, true));
    for ink in [
        &mut theme.muted,
        &mut theme.link,
        &mut theme.mention,
        &mut theme.danger_text,
    ] {
        *ink = crate::theme::legible(*ink, ground, theme.text);
    }
    // Over the veil: the lists' glass a little denser than the chat.
    theme.chat.a = 0.0;
    theme.stage.a = 0.7;
    for ground in [&mut theme.rail, &mut theme.sidebar, &mut theme.panel] {
        ground.a = 0.62;
    }
    for wash in [&mut theme.hover, &mut theme.row_hover] {
        wash.a *= 0.75;
    }
    theme
}

// The painting.

type Rgb = [f32; 3];

fn hex(colour: u32) -> Rgb {
    [
        ((colour >> 16) & 0xff) as f32,
        ((colour >> 8) & 0xff) as f32,
        (colour & 0xff) as f32,
    ]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A gradient through `stops` (place 0 to 1, colour) at `t`.
fn gradient(stops: &[(f32, u32)], t: f32) -> Rgb {
    let mut before = stops[0];
    for &stop in stops {
        if t <= stop.0 {
            let span = (stop.0 - before.0).max(f32::EPSILON);
            return mix(hex(before.1), hex(stop.1), (t - before.0) / span);
        }
        before = stop;
    }
    hex(before.1)
}

/// A number from 0 to 1 that's the same for the same inputs.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d)
        ^ (y as u32).wrapping_mul(0x1656_67b1)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h & 0x00ff_ffff) as f32 / 0x00ff_ffff as f32
}

/// Smooth noise, 0 to 1.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = hash(ix, iy, seed) + (hash(ix + 1, iy, seed) - hash(ix, iy, seed)) * sx;
    let bottom =
        hash(ix, iy + 1, seed) + (hash(ix + 1, iy + 1, seed) - hash(ix, iy + 1, seed)) * sx;
    top + (bottom - top) * sy
}

/// Noise in four octaves, for clouds.
fn clouds(x: f32, y: f32, seed: u32) -> f32 {
    let (mut sum, mut weight, mut scale) = (0.0, 0.5, 1.0);
    for octave in 0..4 {
        sum += noise(x * scale, y * scale, seed + octave) * weight;
        weight *= 0.5;
        scale *= 2.0;
    }
    sum / 0.9375
}

/// The 4-point sparkle at a distance (dx, dy) from its middle, `size`
/// its arms' length: 0 to 1.
fn sparkle(dx: f32, dy: f32, size: f32) -> f32 {
    let arm = |along: f32, across: f32| {
        (1.0 - along.abs() / size).max(0.0) * (1.0 - across.abs() / (size * 0.09)).max(0.0)
    };
    let core = (1.0 - (dx * dx + dy * dy).sqrt() / (size * 0.22)).max(0.0);
    arm(dx, dy).max(arm(dy, dx)).max(core)
}

/// A wallpaper's pixels, `width` by `height`, straight RGBA.
fn paint(kit: Kit, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as f32, height as f32);
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    // Things placed once: sparkles, bubbles, specks.
    let placed = |count: usize, seed: u32| -> Vec<(f32, f32, f32)> {
        (0..count)
            .map(|at| {
                let at = at as i32;
                (
                    hash(at, 1, seed) * w,
                    hash(at, 2, seed) * h,
                    hash(at, 3, seed),
                )
            })
            .collect()
    };
    let stars = placed(46, 7);
    let bubbles = placed(16, 11);
    let specks = placed(28, 13);
    for py in 0..height {
        for px in 0..width {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let (u, v) = (x / w, y / h);
            let colour = match kit {
                Kit::Y2k => y2k(x, y, u, v, w, h, &stars),
                Kit::Aero => aero(x, y, u, v, w, h, &bubbles),
                Kit::Xp => xp(x, y, u, v, w, h),
                Kit::Seven => seven(x, y, u, v, w, h, &specks),
            };
            out.extend(colour.map(|c| c.round().clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    out
}

/// Y2K: a pastel sky, a checkered floor running to the horizon, a
/// wireframe mirror ball and sparkles.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter takes the pixel, its place and the picture's size"
)]
fn y2k(x: f32, y: f32, u: f32, v: f32, w: f32, h: f32, stars: &[(f32, f32, f32)]) -> Rgb {
    let horizon = 0.62;
    let mut colour = if v < horizon {
        gradient(
            &[
                (0.0, 0xb3a3ff),
                (0.35, 0xd8b8ff),
                (0.5, 0xffc6ec),
                (horizon, 0xa8ecff),
            ],
            v,
        )
    } else {
        let t = (v - horizon) / (1.0 - horizon);
        let depth = 1.0 / (t + 0.03);
        let across = (u - 0.5) * depth * 5.0;
        let along = depth * 2.5;
        let light = (across.floor() as i32 + along.floor() as i32).rem_euclid(2) == 0;
        let check = if light { hex(0xffffff) } else { hex(0xc8b4ff) };
        mix(hex(0xffd6f4), check, smooth(0.0, 0.5, t))
    };
    // The mirror ball, up on the right.
    let (cx, cy, r) = (0.8 * w, 0.27 * h, 0.15 * h);
    let (nx, ny) = ((x - cx) / r, (y - cy) / r);
    let inside = 1.0 - nx * nx - ny * ny;
    if inside > 0.0 {
        let nz = inside.sqrt();
        let shade = mix(
            hex(0x8d78f0),
            hex(0xf2edff),
            0.35 + 0.65 * (nz * 0.8 - ny * 0.4),
        );
        let lat = ny.asin() * 7.0 / std::f32::consts::PI;
        let lon = nx.atan2(nz) * 10.0 / std::f32::consts::PI;
        let near = |value: f32| {
            let off = (value - value.round()).abs();
            1.0 - smooth(0.0, 0.08, off)
        };
        let grid = near(lat).max(near(lon) * nz.sqrt());
        let ball = mix(shade, hex(0xffffff), grid * 0.85);
        colour = mix(colour, ball, smooth(0.0, 0.03, inside));
    }
    for &(sx, sy, size) in stars {
        if sy > horizon * h {
            continue;
        }
        let size = 6.0 + size * 20.0;
        let (dx, dy) = (x - sx, y - sy);
        if dx.abs() > size || dy.abs() > size {
            continue;
        }
        let tint = if size > 18.0 { 0xffffff } else { 0xe9fbff };
        colour = mix(colour, hex(tint), sparkle(dx, dy, size));
    }
    colour
}

/// Frutiger Aero: a bright sky with clouds and rays, a glossy green hill,
/// and bubbles.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter takes the pixel, its place and the picture's size"
)]
fn aero(x: f32, y: f32, u: f32, v: f32, w: f32, h: f32, bubbles: &[(f32, f32, f32)]) -> Rgb {
    let mut colour = gradient(&[(0.0, 0x1670d0), (0.45, 0x6cc0ff), (0.75, 0xe0f7ff)], v);
    let cloud = clouds(x / 260.0, y / 120.0, 3);
    let band = smooth(0.08, 0.25, v) * (1.0 - smooth(0.55, 0.72, v));
    colour = mix(
        colour,
        hex(0xffffff),
        smooth(0.52, 0.72, cloud) * band * 0.95,
    );
    // Rays from the top left.
    let angle = y.atan2(x + 0.15 * w);
    let ray = ((angle * 22.0).sin() * 0.5 + 0.5).powf(10.0);
    let reach = 1.0 - ((x * x + y * y).sqrt() / (w * 0.9)).min(1.0);
    colour = mix(colour, hex(0xffffff), ray * reach * 0.22);
    // The hill and its shine.
    let hill = h * (0.74 + 0.05 * (u * 3.2).sin() + 0.025 * (u * 9.0 + 1.0).sin());
    if y > hill {
        let deep = (y - hill) / (h - hill + 1.0);
        let grass = gradient(&[(0.0, 0xa6f05a), (0.35, 0x5cc83a), (1.0, 0x1f7a22)], deep);
        let blade = noise(x / 3.0, y / 40.0, 5);
        let grass = mix(grass, hex(0xd6ff9a), smooth(0.8, 0.97, blade) * 0.12);
        colour = mix(colour, grass, smooth(0.0, 2.0, y - hill));
        colour = mix(
            colour,
            hex(0xffffff),
            (1.0 - smooth(0.0, 10.0, y - hill)) * 0.45,
        );
    }
    // Ribbons of green and aqua light swooping across, as the era's
    // wallpapers had.
    for (lift, bend, width, ink, strength) in [
        (0.56_f32, 0.55_f32, 0.035_f32, 0x8cff9c_u32, 0.45_f32),
        (0.6, 0.45, 0.012, 0xffffff, 0.55),
        (0.5, 0.7, 0.06, 0x7fe6ff, 0.3),
    ] {
        let along = u - 0.15;
        let path = lift - bend * along * (1.0 - along) * 0.9;
        let across = (v - path) / width;
        let ribbon = (-(across * across)).exp() * strength * smooth(0.0, 0.25, u);
        if y < h * 0.8 {
            colour = mix(colour, hex(ink), ribbon);
        }
    }
    for &(bx, by, size) in bubbles {
        let r = 22.0 + size * 80.0;
        let (dx, dy) = ((x - bx) / r, (y - by) / r);
        let d = (dx * dx + dy * dy).sqrt();
        if d >= 1.0 {
            continue;
        }
        let rim = smooth(0.7, 1.0, d) * (1.0 - smooth(0.96, 1.0, d));
        colour = mix(colour, hex(0xd8f6ff), 0.1 + rim * 0.55);
        let (hx, hy) = (dx + 0.38, dy + 0.42);
        let spot = 1.0 - ((hx * hx) / 0.09 + (hy * hy) / 0.04).sqrt();
        colour = mix(colour, hex(0xffffff), spot.max(0.0) * 0.9);
    }
    colour
}

/// Windows XP: a deep, clear blue sky with soft white cumulus, lit from
/// above and grey at their feet, over one broad hill of bright green
/// grass lit from the left.
fn xp(x: f32, y: f32, u: f32, v: f32, w: f32, h: f32) -> Rgb {
    let mut colour = gradient(
        &[
            (0.0, 0x0a46c8),
            (0.22, 0x2a6ee6),
            (0.48, 0x6aa8f5),
            (0.62, 0xc4e2ff),
        ],
        v,
    );
    // Cumulus: puffs with flat feet, sunlit tops and grey bottoms.
    let base = clouds(x / 230.0, y / 95.0, 17);
    let detail = clouds(x / 70.0, y / 40.0, 23);
    let puff = base * 0.75 + detail * 0.25;
    let band = smooth(0.06, 0.18, v) * (1.0 - smooth(0.42, 0.58, v));
    let feet = 1.0 - smooth(0.38, 0.56, v) * 0.6;
    let cloud = smooth(0.5, 0.68, puff) * band * feet;
    if cloud > 0.0 {
        let above = clouds(x / 230.0, (y - 14.0) / 95.0, 17) * 0.75 + detail * 0.25;
        // Lit where the puff thins above it, shaded where it goes on.
        let light = smooth(-0.04, 0.08, puff - above);
        let shade = mix(hex(0xc9d6e8), hex(0xffffff), 0.35 + 0.65 * light);
        colour = mix(colour, shade, cloud);
    }
    // A thin haze along the horizon.
    colour = mix(colour, hex(0xe6f3ff), smooth(0.5, 0.64, v) * 0.35);
    // The hill: broad, rising to the left, the far ridge to the right.
    let far = h * (0.62 + 0.06 * ((u - 0.8) * 2.2).powi(2));
    let near = h * (0.6 + 0.26 * ((u - 0.3) / 1.0).powi(2));
    if y > far {
        let shade = gradient(
            &[(0.0, 0x63b23a), (1.0, 0x2c7419)],
            (y - far) / (h - far + 1.0),
        );
        colour = mix(colour, shade, smooth(0.0, 2.0, y - far));
    }
    if y > near {
        let deep = (y - near) / (h - near + 1.0);
        // The slope's lean: the ground facing the left lit.
        let slope = 0.26 * 2.0 * (u - 0.3);
        let facing = (0.5 - slope * 1.5).clamp(0.0, 1.0);
        let grass = gradient(
            &[
                (0.0, 0x9ae04e),
                (0.25, 0x66c42e),
                (0.7, 0x3e9a1e),
                (1.0, 0x24701a),
            ],
            deep,
        );
        let grass = mix(grass, hex(0xc4f27a), (1.0 - deep).powi(2) * facing * 0.45);
        // Grass: fine streaks, and darker patches the wind lays down.
        let streak = noise(x / 2.5, y / 26.0, 19);
        let patch = clouds(x / 160.0, y / 60.0, 29);
        let grass = mix(grass, hex(0x3a8f20), smooth(0.55, 0.8, patch) * 0.22);
        let grass = mix(grass, hex(0xb2ea62), smooth(0.8, 0.97, streak) * 0.07);
        colour = mix(colour, grass, smooth(0.0, 1.5, y - near));
        // The ridge's rim catches the light.
        colour = mix(
            colour,
            hex(0xd6f79a),
            (1.0 - smooth(0.0, 4.0, y - near)) * 0.3,
        );
        let _ = w;
    }
    colour
}

/// Windows 7: deep blue with curved ribbons of light sweeping through a
/// bright glow, and soft rounds of light floating over it.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter takes the pixel, its place and the picture's size"
)]
fn seven(x: f32, y: f32, u: f32, v: f32, w: f32, h: f32, specks: &[(f32, f32, f32)]) -> Rgb {
    let aspect = h / w;
    let (dx, dy) = (u - 0.56, (v - 0.48) * aspect);
    let centre = (dx * dx + dy * dy).sqrt();
    let mut colour = gradient(
        &[
            (0.0, 0x58c4ff),
            (0.18, 0x1d7fd8),
            (0.45, 0x0b4a9e),
            (0.8, 0x062a5e),
            (1.1, 0x021433),
        ],
        centre,
    );
    // Ribbons: curved bands through the glow, each its own bend, width
    // and strength, brightest where they cross it.
    for (bend, lean, width, strength) in [
        (1.2_f32, -0.35_f32, 0.045_f32, 0.6_f32),
        (0.9, -0.22, 0.016, 0.55),
        (1.6, -0.5, 0.08, 0.32),
        (0.6, -0.12, 0.01, 0.5),
        (2.1, -0.62, 0.028, 0.38),
        (-0.8, 0.2, 0.02, 0.3),
    ] {
        let along = u - 0.56;
        let path = 0.48 + lean * along + bend * along * along * 0.5;
        let across = (v - path) * aspect.recip().min(2.0) * 0.6;
        let fade = (1.0 - along.abs() / 0.75).max(0.0).powf(0.7);
        let ribbon = (-(across / width).powi(2)).exp() * strength * fade;
        let tint = mix(hex(0x9ee4ff), hex(0xffffff), (1.0 - centre * 3.0).max(0.0));
        colour = mix(colour, tint, ribbon);
    }
    let glow = (1.0 - centre / 0.24).max(0.0);
    colour = mix(colour, hex(0xffffff), glow * glow * 0.55);
    for &(sx, sy, size) in specks {
        let r = 8.0 + size * 42.0;
        let d = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() / r;
        if d < 1.0 {
            // A round of light: a faint fill and a brighter rim.
            let rim = smooth(0.75, 0.95, d) * (1.0 - smooth(0.95, 1.0, d));
            colour = mix(colour, hex(0xaee2ff), 0.08 + rim * 0.22);
        }
    }
    colour
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Only the wallpaper in use is kept once Settings is closed, and the one
    /// before it is drawn until the new one is made.
    #[test]
    fn a_wallpaper_goes_once_another_takes_its_place() {
        let picture = || Wallpaper::Made(Handle::from_rgba(1, 1, vec![0; 4]), true);
        let same = |one: Option<(Handle, bool)>, other: Option<(Handle, bool)>| {
            one.zip(other)
                .is_some_and(|((one, _), (other, _))| one.id() == other.id())
        };
        let mut now = Wallpapers::new();
        assert!(now.show(0), "to be made");
        assert!(!now.show(0), "begun once");
        assert!(now.drawn().is_none(), "nothing before it");
        now.kits[0] = picture();
        now.let_go();
        assert!(same(now.drawn(), now.made(0)));

        // Another theme, with Settings closed: no flash of its bare ground.
        assert!(now.show(1));
        assert!(same(now.drawn(), now.made(0)), "the one before, meanwhile");
        now.kits[1] = picture();
        now.let_go();
        assert!(same(now.drawn(), now.made(1)));
        assert!(now.made(0).is_none(), "let go");

        // Trying themes in Settings: each one shown stays until it closes.
        now.trying = true;
        for at in [2, 3] {
            assert!(now.show(at));
            now.kits[at] = picture();
            now.let_go();
        }
        assert!((1..4).all(|at| now.made(at).is_some()));
        now.trying = false;
        now.let_go();
        assert!(now.made(1).is_none() && now.made(2).is_none());
        assert!(same(now.drawn(), now.made(3)));

        // One made after its theme was left isn't kept.
        assert!(now.show(0));
        assert!(!now.show(3));
        now.kits[0] = picture();
        now.let_go();
        assert!(now.made(0).is_none() && now.made(3).is_some());
        // A theme without a wallpaper keeps none.
        now.shown = None;
        now.let_go();
        assert!((0..4).all(|at| now.made(at).is_none()));
    }

    /// Links, mentions and what went wrong read over the whitest part of an
    /// era theme's wallpaper, as the quiet ink does.
    #[test]
    fn coloured_words_read_over_the_brightest_wallpaper() {
        use crate::theme::{READS, contrast, mix};
        let (mut app, _folder) = crate::tests::preview();
        for kit in Kit::ALL {
            assert!(app.choose_theme(kit.id()), "{kit:?}");
            let ground = mix(app.theme_solid.chat, iced::Color::WHITE, veil(kit, true));
            for (name, ink) in [
                ("muted", app.theme.muted),
                ("link", app.theme.link),
                ("mention", app.theme.mention),
                ("danger_text", app.theme.danger_text),
            ] {
                let found = contrast(ink, ground);
                assert!(found >= READS, "{kit:?}: {name} at {found:.2}:1");
            }
        }
    }

    /// Each kit paints a wallpaper of its own: not one colour, and unlike
    /// the others. BACKCORD_WALLPAPERS names a folder to save them in.
    #[test]
    fn each_era_paints_its_own_wallpaper() {
        let (width, height) = (320, 200);
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for kit in Kit::ALL {
            let pixels = paint(kit, width, height);
            assert_eq!(pixels.len(), (width * height * 4) as usize);
            let first = &pixels[..4];
            assert!(pixels.chunks(4).any(|pixel| pixel != first), "{kit:?}");
            assert!(!seen.contains(&pixels), "{kit:?}");
            if let Ok(folder) = std::env::var("BACKCORD_WALLPAPERS") {
                let big = paint(kit, WIDTH, HEIGHT);
                ::image::RgbaImage::from_raw(WIDTH, HEIGHT, big)
                    .expect("a picture")
                    .save(format!("{folder}/wallpaper-{kit:?}.png"))
                    .expect("saved");
            }
            seen.push(pixels);
        }
        // Each picture built in reads.
        for kit in Kit::ALL {
            if let Some(bytes) = built_in(kit) {
                assert!(decoded(bytes).is_some(), "{kit:?}");
            }
        }
        assert_eq!(Kit::of("windows-7"), Some(Kit::Seven));
        assert_eq!(emoji("y2k"), Some(Style::Y2k));
        assert_eq!(emoji("backdoor"), None);
        assert_eq!(icon_pack("y2k"), Some(Pack::Pixel));
        assert_eq!(icon_pack("windows-xp"), Some(Pack::Glossy));
        assert_eq!(icon_pack("backdoor"), None);
    }
}
