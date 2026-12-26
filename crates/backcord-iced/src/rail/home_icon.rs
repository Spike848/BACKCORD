//! The DM home's picture in the rail: the one chosen in Themes, read and cut
//! square ahead of its first showing, or else the theme's logo.

/// What the DM home's own picture was made from, bumped as it changes.
static HOME_ICON: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The DM home's own picture changed: it's made again from its file.
pub(crate) fn forget_home_icon() {
    HOME_ICON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The DM home's face: Appearance's own picture when one is chosen and
/// reads, cut square at its middle and fitted to `side`, or the theme's.
pub(crate) fn home_face(
    prefs: &crate::layout::Prefs,
    theme: &str,
    side: u32,
) -> Option<iced::advanced::image::Handle> {
    use std::{cell::RefCell, collections::HashMap};
    type Made = HashMap<(String, u32, u32), Option<iced::advanced::image::Handle>>;
    thread_local! {
        static MADE: RefCell<Made> = RefCell::default();
    }
    let Some(file) = prefs.home_icon.as_deref() else {
        return theme_logo(theme, side);
    };
    let generation = HOME_ICON.load(std::sync::atomic::Ordering::Relaxed);
    let made = MADE.with(|made| {
        let mut made = made.borrow_mut();
        made.retain(|(_, _, at), _| *at == generation);
        made.entry((file.to_owned(), side, generation))
            // A video's shows once it's ready to move (`Backdrop::moving_icon`).
            .or_insert_with(|| {
                (!crate::backdrop::is_video(file))
                    .then(|| home_square(file, side))
                    .flatten()
            })
            .clone()
    });
    made.or_else(|| theme_logo(theme, side))
}

/// The DM home's own picture as [`read_home_icon`] made it ready.
struct Ready {
    file: String,
    /// When the file was written: another chosen has the same name.
    written: Option<std::time::SystemTime>,
    square: Option<image::RgbaImage>,
}

static READY: std::sync::Mutex<Option<Ready>> = std::sync::Mutex::new(None);
/// How large it's kept, at most: more than any face is drawn at.
const READY_SIDE: u32 = 512;

fn ready_home_icon() -> std::sync::MutexGuard<'static, Option<Ready>> {
    READY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn written(file: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(file).ok()?.modified().ok()
}

/// Reads the DM home's own picture before it's drawn, off the window's
/// thread: a photo takes a tenth of a second and more to decode, which held
/// the window up at each start and each choice.
pub(crate) fn read_home_icon(file: &str) {
    if crate::backdrop::is_video(file) {
        return;
    }
    // Held while it's read, so a face drawn meanwhile waits for what's left
    // of it rather than read it again.
    let mut ready = ready_home_icon();
    *ready = Some(Ready {
        file: file.to_owned(),
        written: written(file),
        square: cut_square(file).map(|square| {
            if square.width() > READY_SIDE {
                image::imageops::resize(
                    &square,
                    READY_SIDE,
                    READY_SIDE,
                    image::imageops::FilterType::Lanczos3,
                )
            } else {
                square
            }
        }),
    });
}

/// [`read_home_icon`] on a thread of its own, as the window opens.
pub(crate) fn read_home_icon_ahead(prefs: &crate::layout::Prefs) {
    let Some(file) = prefs.home_icon.clone() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("backcord-home-icon".into())
        .spawn(move || read_home_icon(&file));
    if let Err(error) = spawned {
        tracing::debug!(%error, "the DM home's picture is read as it's drawn");
    }
}

/// The DM home's own picture, `side` pixels: from what was made ready, or
/// from its file.
fn home_square(file: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    if side <= READY_SIDE
        && let Some(ready) = ready_home_icon().as_ref()
        && ready.file == file
        && ready.written == written(file)
    {
        return ready.square.as_ref().map(|square| fitted(square, side));
    }
    square_picture(file, side)
}

/// The picture at `file`, cut square at its middle and `side` pixels.
pub(crate) fn square_picture(file: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    cut_square(file).map(|square| fitted(&square, side))
}

fn cut_square(file: &str) -> Option<image::RgbaImage> {
    let picture = image::open(file).ok()?.to_rgba8();
    let (width, height) = picture.dimensions();
    let cut = width.min(height);
    Some(
        image::imageops::crop_imm(&picture, (width - cut) / 2, (height - cut) / 2, cut, cut)
            .to_image(),
    )
}

fn fitted(square: &image::RgbaImage, side: u32) -> iced::advanced::image::Handle {
    let fitted = image::imageops::resize(square, side, side, image::imageops::FilterType::Lanczos3);
    let mut pixels = fitted.into_raw();
    crate::paint::to_native(&mut pixels);
    iced::advanced::image::Handle::from_rgba(side, side, pixels)
}

/// BACKCORD's logo, a PNG, which the tray's icon is made from too.
pub static LOGO: &[u8] = include_bytes!("../../../../packaging/backcord-logo.png");

/// BACKCORD's logo, `side` pixels square, as the DM home's face: made
/// once for each size asked, so each is as sharp as its size.
pub(crate) fn home_logo(side: u32) -> Option<iced::advanced::image::Handle> {
    if crate::form::is_listing() {
        return None;
    }
    type Made = Vec<(u32, Option<iced::advanced::image::Handle>)>;
    static LOGOS: std::sync::Mutex<Made> = std::sync::Mutex::new(Vec::new());
    let mut logos = LOGOS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, made)) = logos.iter().find(|(at, _)| *at == side) {
        return made.clone();
    }
    let made = (|| {
        let picture = image::load_from_memory(LOGO).ok()?.to_rgba8();
        let fitted =
            image::imageops::resize(&picture, side, side, image::imageops::FilterType::Lanczos3);
        let mut pixels = fitted.into_raw();
        crate::paint::to_native(&mut pixels);
        Some(iced::advanced::image::Handle::from_rgba(side, side, pixels))
    })();
    logos.push((side, made.clone()));
    made
}

/// A built-in theme's own logo, as a PNG, and whether it stands for
/// BACKCORD's wherever that shows (the sign-in, Messages' sample), not
/// only on the DM home: those of the themes made after BACKCORD Spark's
/// presets do.
fn own_logo(theme: &str) -> Option<(&'static str, &'static [u8], bool)> {
    macro_rules! logo {
        ($id:literal, $app:literal) => {
            Some((
                $id,
                include_bytes!(concat!("../../../../packaging/themes/", $id, ".png")),
                $app,
            ))
        };
    }
    match theme {
        "discord" | "discord-light" | "discord-ash" | "discord-onyx" => logo!("discord", false),
        "inferno-red" => logo!("inferno-red", true),
        "cyberpunk-purple" => logo!("cyberpunk-purple", true),
        "premium-gold" => logo!("premium-gold", true),
        "frost-blue" => logo!("frost-blue", true),
        _ => None,
    }
}

/// BACKCORD's logo as the theme `theme` shows it, `side` pixels square:
/// the theme's own where it has one that stands for it, else BACKCORD's.
pub(crate) fn app_logo(theme: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    match own_logo(theme) {
        Some((_, _, true)) => theme_logo(theme, side),
        _ => home_logo(side),
    }
}

/// The DM home's face for the theme `theme`: a built-in theme's own
/// picture, or BACKCORD's logo; `side` pixels square, made once.
pub(crate) fn theme_logo(theme: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    use std::{cell::RefCell, collections::HashMap};
    let Some((key, bytes, _)) = own_logo(theme) else {
        return home_logo(side);
    };
    if crate::form::is_listing() {
        return None;
    }
    thread_local! {
        static LOGOS: RefCell<HashMap<(&'static str, u32), Option<iced::advanced::image::Handle>>> =
            RefCell::default();
    }
    LOGOS.with(|logos| {
        logos
            .borrow_mut()
            .entry((key, side))
            .or_insert_with(|| {
                let picture = image::load_from_memory(bytes).ok()?.to_rgba8();
                let fitted = image::imageops::resize(
                    &picture,
                    side,
                    side,
                    image::imageops::FilterType::Lanczos3,
                );
                let mut pixels = fitted.into_raw();
                crate::paint::to_native(&mut pixels);
                Some(iced::advanced::image::Handle::from_rgba(side, side, pixels))
            })
            .clone()
    })
}
