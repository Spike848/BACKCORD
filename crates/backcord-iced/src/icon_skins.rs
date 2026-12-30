//! Custom Icons, in Themes: a picture of one's own in place of any of the
//! window's icons, one by one. PNG, JPEG, WebP or GIF, still or animated
//! (GIF, animated PNG or WebP): copied into BACKCORD's folder, fitted into a
//! square without stretching and drawn at whatever size the icon shows at
//! (`backcord_iced_kit::icons::Custom`). Animated ones move while shown, each
//! frame drawn alone (`widgets::Pic`), with no timer. A preset draws every icon at once
//! (`icons::Pack`): the default ones or 8-bit pixel art; one's own pictures
//! go over it, and Reset all takes only them away, back to the preset. Icon
//! weight draws the window's own thinner or bolder (`icons::Weight`).

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use backcord_iced_kit::icons::{CUSTOM_SIDE, Custom, Icon, Pack, Weight};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
};

/// The folder in BACKCORD's own where the pictures chosen are kept.
pub const FOLDER: &str = "custom-icons";
/// The largest picture taken, and the most frames kept of one that moves.
const LARGEST: u64 = 16 * 1024 * 1024;
const MOST_FRAMES: usize = 240;
/// How many icons the list shows before Show more or a search.
const LISTED: usize = 24;

#[derive(Clone, Debug)]
pub enum Event {
    Search(String),
    /// Choosing a picture for the icon of this name.
    Choose(String),
    /// The picture chosen, copied in, as its file's name, or why not.
    Chosen(String, Option<Result<String, String>>),
    Reset(String),
    ResetAll,
    /// Drawing every icon from the preset of this key.
    Pack(String),
    /// Drawing every icon at the weight of this key.
    Weight(String),
    /// Listing every icon, or only the first.
    ShowAll(bool),
    /// The pictures kept were read, and show.
    Tick,
}

thread_local! {
    /// What the page's search, its note and Show more hold: the window's
    /// thread's alone, so tests side by side don't search each other's.
    static SEARCH: RefCell<String> = const { RefCell::new(String::new()) };
    static NOTE: RefCell<Option<String>> = const { RefCell::new(None) };
    static SHOW_ALL: Cell<bool> = const { Cell::new(false) };
}
/// The picture last copied in, by its file's name, read once already: its
/// `Chosen` puts it in place without reading the file again.
static PICKED: Mutex<Option<(String, Custom)>> = Mutex::new(None);
/// The pictures still to be read off the window's thread, by their icon's
/// name, with their files: one chosen or put back meanwhile leaves.
static WAITING: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn waiting() -> std::sync::MutexGuard<'static, BTreeMap<String, String>> {
    WAITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The preset `prefs` keeps.
pub fn pack(prefs: &crate::layout::Prefs) -> Pack {
    Pack::from_key(prefs.icon_pack.as_deref().unwrap_or_default())
}

/// The weight `prefs` keeps.
pub fn weight(prefs: &crate::layout::Prefs) -> Weight {
    Weight::from_key(prefs.icon_weight.as_deref().unwrap_or_default())
}

/// Draws every icon from the preset and at the weight `prefs` keeps, as
/// BACKCORD starts.
/// A preset chosen here wins; with none, the Terminal and era themes draw
/// them all from their own pack, as emoji sets go.
pub fn apply_pack(prefs: &crate::layout::Prefs) {
    backcord_iced_kit::icons::set_weight(weight(prefs));
    let chosen = pack(prefs);
    backcord_iced_kit::icons::set_pack(if chosen == Pack::Default {
        crate::theme_kits::icon_pack_now().unwrap_or(chosen)
    } else {
        chosen
    });
}

fn message(event: Event) -> Message {
    Message::IconSkins(event)
}

/// An icon's name, as the list shows it and the settings keep it.
pub fn name(icon: Icon) -> String {
    format!("{icon:?}")
}

pub fn by_name(name: &str) -> Option<Icon> {
    Icon::ALL
        .into_iter()
        .find(|icon| format!("{icon:?}") == name)
}

/// Reads a picture's frames, each fitted into a [`CUSTOM_SIDE`] square
/// without stretching, centred on a see-through ground.
pub fn read(data: &[u8]) -> Result<Custom, String> {
    use image::{AnimationDecoder, ImageFormat};
    let format =
        image::guess_format(data).map_err(|_| "That isn't a picture BACKCORD reads.".to_owned())?;
    let frames = match format {
        ImageFormat::Gif => {
            fitted(within(image::codecs::gif::GifDecoder::new(Cursor::new(data)))?.into_frames())?
        }
        ImageFormat::WebP => {
            let decoder = within(image::codecs::webp::WebPDecoder::new(Cursor::new(data)))?;
            if decoder.has_animation() {
                fitted(decoder.into_frames())?
            } else {
                vec![(square(&still(data)?), Duration::ZERO)]
            }
        }
        ImageFormat::Png => {
            let decoder = within(image::codecs::png::PngDecoder::new(Cursor::new(data)))?;
            if decoder.is_apng().unwrap_or(false) {
                fitted(
                    decoder
                        .apng()
                        .map_err(|error| error.to_string())?
                        .into_frames(),
                )?
            } else {
                vec![(square(&still(data)?), Duration::ZERO)]
            }
        }
        ImageFormat::Jpeg => vec![(square(&still(data)?), Duration::ZERO)],
        _ => return Err("Choose a PNG, JPEG, WebP or GIF picture.".to_owned()),
    };
    Custom::new(frames).ok_or_else(|| "The picture is empty.".to_owned())
}

/// `decoder`, for a picture no larger than one's own may be
/// (`decode_limits`): each frame of a moving one is drawn at the size the
/// file claims, which a tiny file can make huge.
fn within<D: image::ImageDecoder>(decoder: image::ImageResult<D>) -> Result<D, String> {
    use backcord_core::decode_limits;
    let mut decoder = decoder.map_err(|error| error.to_string())?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) * 4 > decode_limits::OWN_BYTES {
        return Err("BACKCORD couldn't read that picture.".to_owned());
    }
    decoder
        .set_limits(decode_limits::own())
        .map_err(|error| error.to_string())?;
    Ok(decoder)
}

/// A moving picture's frames, each fitted as it's read, so only one is held
/// at its full size, and how long each shows.
fn fitted(frames: image::Frames<'_>) -> Result<Vec<(Vec<u8>, Duration)>, String> {
    frames
        .take(MOST_FRAMES)
        .map(|frame| {
            let frame = frame.map_err(|error| error.to_string())?;
            let delay = Duration::from(frame.delay());
            Ok((square(&frame.into_buffer()), delay))
        })
        .collect()
}

fn still(data: &[u8]) -> Result<image::RgbaImage, String> {
    image::load_from_memory(data)
        .map(|picture| picture.into_rgba8())
        .map_err(|_| "BACKCORD couldn't read that picture.".to_owned())
}

/// `frame` fitted into a [`CUSTOM_SIDE`] square, its sides in proportion,
/// centred on a see-through ground.
fn square(frame: &image::RgbaImage) -> Vec<u8> {
    let (width, height) = frame.dimensions();
    let side = CUSTOM_SIDE;
    let mut ground = image::RgbaImage::new(side, side);
    if width == 0 || height == 0 {
        return ground.into_raw();
    }
    let scale = side as f32 / width.max(height) as f32;
    let (fitted_width, fitted_height) = (
        ((width as f32 * scale).round() as u32).clamp(1, side),
        ((height as f32 * scale).round() as u32).clamp(1, side),
    );
    let fitted = image::imageops::resize(
        frame,
        fitted_width,
        fitted_height,
        image::imageops::FilterType::Lanczos3,
    );
    image::imageops::overlay(
        &mut ground,
        &fitted,
        i64::from((side - fitted_width) / 2),
        i64::from((side - fitted_height) / 2),
    );
    ground.into_raw()
}

/// Whether `file` is only a file's name, as [`copy_in`] keeps it: a path
/// joined to the folder would leave it, for a share on the network even.
fn plain_name(file: &str) -> bool {
    !file.is_empty() && file != ".." && file != "." && !file.contains(['/', '\\', ':'])
}

/// Puts the pictures `kept` in place of their icons, as BACKCORD starts;
/// one that won't read keeps the icon's own. They're read on a thread that
/// starts at once, as one that moves can take seconds, and the task has the
/// window draw them once they're in place.
pub fn apply(root: &Path, kept: &BTreeMap<String, String>) -> Task<Message> {
    if kept.is_empty() {
        return Task::none();
    }
    waiting().extend(kept.clone());
    let (root, kept) = (root.to_owned(), kept.clone());
    let (done, read) = tokio::sync::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("backcord-icons".into())
        .spawn(move || {
            for (name, file) in &kept {
                put(&root, name, file);
            }
            done.send(()).ok();
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the custom icons weren't read");
        return Task::none();
    }
    Task::perform(read, |_| message(Event::Tick))
}

/// Reads the picture `file` and puts it in place of the icon `name`, while
/// it still waits for it.
fn put(root: &Path, name: &str, file: &str) {
    let Some(icon) = by_name(name) else {
        return;
    };
    if !plain_name(file) {
        tracing::warn!(name, "a custom icon's picture isn't in BACKCORD's folder");
        return;
    }
    let custom = std::fs::read(root.join(FOLDER).join(file))
        .map_err(|error| error.to_string())
        .and_then(|data| read(&data));
    // Held as it's put in place, so a Reset comes before or after.
    let mut waiting = waiting();
    if waiting.get(name).is_none_or(|waits| waits != file) {
        return;
    }
    waiting.remove(name);
    match custom {
        Ok(custom) => backcord_iced_kit::icons::set_custom(icon, Some(custom)),
        Err(why) => tracing::warn!(why, name, "a custom icon's picture wasn't taken"),
    }
}

/// Copies the picture at `path` into BACKCORD's folder for `icon`, after
/// checking it reads; its file's name there.
fn copy_in(root: &Path, icon: &str, path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if size > LARGEST {
        return Err("That picture is over 16 MB.".to_owned());
    }
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    let custom = read(&data)?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let folder = root.join(FOLDER);
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let file = format!("{icon}.{extension}");
    // Written beside first, so one that can't be leaves the picture the icon
    // had; then that one goes.
    crate::small_tools::write_whole(&folder.join(&file), data)
        .map_err(|error| error.to_string())?;
    forget_files(&folder, icon, &file);
    *PICKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((file.clone(), custom));
    Ok(file)
}

/// Deletes the pictures of `icon` in the folder, but for `kept`.
fn forget_files(folder: &Path, icon: &str, kept: &str) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.file_stem().and_then(|stem| stem.to_str()) == Some(icon)
            && path.file_name().and_then(|name| name.to_str()) != Some(kept)
            && let Err(error) = std::fs::remove_file(&path)
        {
            tracing::warn!(%error, path = %path.display(), "a custom icon's old picture stayed");
        }
    }
}

fn keep(app: &App) {
    crate::layout::store(
        app.client.root(),
        "custom_icons",
        &app.layout.prefs.custom_icons,
    );
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let root = app.client.root().to_owned();
    let mut reading = Task::none();
    match event {
        Event::Tick => {}
        Event::Pack(key) => {
            let chosen = Pack::from_key(&key);
            app.layout.prefs.icon_pack = (chosen != Pack::Default).then(|| chosen.key().to_owned());
            apply_pack(&app.layout.prefs);
            crate::layout::store(app.client.root(), "icon_pack", &app.layout.prefs.icon_pack);
        }
        Event::Weight(key) => {
            let chosen = Weight::from_key(&key);
            let prefs = &mut app.layout.prefs;
            prefs.icon_weight = (chosen != Weight::Normal).then(|| chosen.key().to_owned());
            apply_pack(prefs);
            crate::layout::store(
                app.client.root(),
                "icon_weight",
                &app.layout.prefs.icon_weight,
            );
        }
        Event::ShowAll(all) => SHOW_ALL.set(all),
        Event::Search(query) => {
            SEARCH.set(query);
        }
        Event::Choose(icon) => {
            return Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(backcord_iced_kit::i18n::tr("Choose an icon"))
                        .add_filter(
                            backcord_iced_kit::i18n::tr("Pictures"),
                            &["png", "jpg", "jpeg", "webp", "gif"],
                        )
                        .pick_file()
                        .await;
                    let picked = match file {
                        Some(file) => {
                            let path: PathBuf = file.path().to_owned();
                            let name = icon.clone();
                            Some(
                                tokio::task::spawn_blocking(move || copy_in(&root, &name, &path))
                                    .await
                                    .unwrap_or_else(|error| Err(error.to_string())),
                            )
                        }
                        None => None,
                    };
                    (icon, picked)
                },
                |(icon, picked)| message(Event::Chosen(icon, picked)),
            );
        }
        Event::Chosen(_, None) => {}
        Event::Chosen(_, Some(Err(why))) => {
            NOTE.set(Some(why));
        }
        Event::Chosen(name, Some(Ok(file))) => {
            NOTE.set(None);
            let picked = PICKED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take_if(|(picked, _)| *picked == file);
            waiting().remove(&name);
            match (picked, by_name(&name)) {
                (Some((_, custom)), Some(icon)) => {
                    backcord_iced_kit::icons::set_custom(icon, Some(custom));
                }
                _ => reading = apply(&root, &BTreeMap::from([(name.clone(), file.clone())])),
            }
            app.layout.prefs.custom_icons.insert(name, file);
            keep(app);
        }
        Event::Reset(name) => {
            crate::settings::backup::copies::before_reset(&root);
            waiting().remove(&name);
            if let Some(icon) = by_name(&name) {
                backcord_iced_kit::icons::set_custom(icon, None);
            }
            app.layout.prefs.custom_icons.remove(&name);
            forget_files(&root.join(FOLDER), &name, "");
            keep(app);
        }
        Event::ResetAll => {
            crate::settings::backup::copies::before_reset(&root);
            waiting().clear();
            for name in std::mem::take(&mut app.layout.prefs.custom_icons).into_keys() {
                if let Some(icon) = by_name(&name) {
                    backcord_iced_kit::icons::set_custom(icon, None);
                }
                forget_files(&root.join(FOLDER), &name, "");
            }
            keep(app);
        }
    }
    reading
}

/// Themes' Icons: a search, then each icon found with its own drawing, its
/// picture if it has one, and buttons to choose one or put it back.
pub fn settings<'a>(ctx: crate::ctx::Ctx<'a>) -> Vec<Element<'a, Message>> {
    let tr = backcord_iced_kit::i18n::tr;
    let theme = ctx.look.theme;
    let query = SEARCH.with_borrow(Clone::clone);
    let wanted = query.trim().to_lowercase();
    let kept = &ctx.layout.prefs.custom_icons;
    let mut parts: Vec<Element<'a, Message>> = vec![
        crate::controls::field(
            theme,
            "icon-skins-search",
            tr("Search icons"),
            &query,
            false,
            true,
        )
        .size(14)
        .on_input(|query| message(Event::Search(query)))
        .into(),
    ];
    // The presets, the one chosen lit.
    let chosen = pack(&ctx.layout.prefs);
    let mut presets = row![text(tr("Preset")).size(14).color(theme.text)]
        .spacing(8)
        .align_y(Alignment::Center);
    for preset in Pack::ALL {
        presets = presets.push(
            action(
                theme,
                tr(preset.name()),
                if preset == chosen {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                Some(message(Event::Pack(preset.key().to_owned()))),
            )
            .small(),
        );
    }
    parts.insert(0, presets.wrap().vertical_spacing(8).into());
    let mut weights = row![text(tr("Icon weight")).size(14).color(theme.text)]
        .spacing(8)
        .align_y(Alignment::Center);
    // The 8-bit icons' pixels stay whole.
    let weighs = backcord_iced_kit::icons::pack() != Pack::Pixel;
    for each in Weight::ALL {
        weights = weights.push(
            action(
                theme,
                tr(each.name()),
                if each == weight(&ctx.layout.prefs) {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                weighs.then(|| message(Event::Weight(each.key().to_owned()))),
            )
            .small(),
        );
    }
    parts.insert(1, weights.wrap().vertical_spacing(8).into());
    if chosen == Pack::Pixel {
        parts.push(
            text(tr("8-bit icons from Pixelarticons by Gerrit Halfmann (MIT licence); those it lacks are BACKCORD's own, drawn on a 16 pixel grid."))
                .size(13)
                .color(theme.muted)
                .into(),
        );
    }
    if let Some(note) = NOTE.with_borrow(Clone::clone) {
        parts.push(
            text(backcord_iced_kit::i18n::t(&note))
                .size(13)
                .color(theme.dnd)
                .into(),
        );
    }
    // Those with a picture first, then the rest, as the search finds them.
    let mut found: Vec<Icon> = Icon::ALL
        .into_iter()
        .filter(|icon| wanted.is_empty() || name(*icon).to_lowercase().contains(&wanted))
        .collect();
    // With no picture kept they're in order, and each name is printed once.
    if !kept.is_empty() {
        found.sort_by_cached_key(|icon| !kept.contains_key(&name(*icon)));
    }
    // A search finds among them all; else the first, or all with Show more.
    let all = !wanted.is_empty() || SHOW_ALL.get();
    let more = found.len().saturating_sub(LISTED);
    let shown = if all { found.len() } else { LISTED };
    for icon in found.into_iter().take(shown) {
        let label = name(icon);
        let custom = kept.contains_key(&label);
        let mut line = row![
            ctx.look.glyph(icon, 24, theme.text),
            text(label.clone())
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
            action(
                theme,
                tr("Choose…"),
                Kind::Plain,
                Some(message(Event::Choose(label.clone())))
            )
            .small(),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if custom {
            line = line.push(
                action(
                    theme,
                    tr("Reset"),
                    Kind::Ghost,
                    Some(message(Event::Reset(label))),
                )
                .small(),
            );
        }
        parts.push(line.into());
    }
    if more > 0 && wanted.is_empty() {
        let (label, show) = if all {
            (tr("Show less").to_string(), false)
        } else {
            (format!("{} ({more})", tr("Show more")), true)
        };
        parts.push(
            action(
                theme,
                label,
                Kind::Ghost,
                Some(message(Event::ShowAll(show))),
            )
            .small()
            .into(),
        );
    }
    parts.push(
        text(tr("PNG, JPEG, WebP or GIF, still or animated: fitted into a square without stretching, at every size the icon shows at."))
            .size(13)
            .color(theme.muted)
            .into(),
    );
    vec![column(parts).spacing(10).into()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(frames: &[[u8; 4]]) -> Vec<u8> {
        let mut data = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
            for colour in frames {
                let picture = image::RgbaImage::from_pixel(40, 20, image::Rgba(*colour));
                encoder
                    .encode_frame(image::Frame::from_parts(
                        picture,
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        data
    }

    #[test]
    fn a_picture_kept_is_a_name_in_the_folder() {
        assert!(plain_name("mic.png"));
        for elsewhere in [
            "",
            "..",
            "../a.png",
            "C:\\a.png",
            "C:a.png",
            "\\\\host\\a.png",
            "/a.png",
        ] {
            assert!(!plain_name(elsewhere), "{elsewhere}");
        }
    }

    #[test]
    fn pictures_fit_a_square_and_animated_ones_move() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(300, 100, image::Rgba([0, 0, 255, 255]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let still = read(&png).unwrap();
        assert!(!still.animated());
        let moving = read(&gif(&[[255, 0, 0, 255], [0, 255, 0, 255]])).unwrap();
        assert!(moving.animated());
        assert!(read(b"not a picture").is_err());
        // 300 by 100 fits 128 by 43, centred: the corners stay see-through.
        let frame = square(&image::RgbaImage::from_pixel(
            300,
            100,
            image::Rgba([0, 0, 255, 255]),
        ));
        assert_eq!(frame.len(), (CUSTOM_SIDE * CUSTOM_SIDE * 4) as usize);
        assert_eq!(frame[3], 0, "the top left corner is see-through");
        let middle = ((CUSTOM_SIDE / 2 * CUSTOM_SIDE + CUSTOM_SIDE / 2) * 4) as usize;
        assert_eq!(&frame[middle..middle + 4], &[0, 0, 255, 255]);
    }

    /// The icons with a picture of one's own come first in the list, the
    /// others staying as they were.
    #[test]
    fn an_icon_with_a_picture_is_listed_first() {
        let (mut app, _folder) = crate::tests::preview();
        let last = name(Icon::ALL[Icon::ALL.len() - 1]);
        let listed = |app: &App, name: &str| {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(800.0, 3000.0),
                column(settings(app.ctx())),
            );
            ui.find(name).is_ok()
        };
        let [first, cut] = [0, LISTED - 1].map(|at| name(Icon::ALL[at]));
        assert!(listed(&app, &first) && listed(&app, &cut) && !listed(&app, &last));
        let icons = &mut app.layout.prefs.custom_icons;
        icons.insert(last.clone(), "none.png".to_owned());
        assert!(listed(&app, &last) && listed(&app, &first));
        assert!(!listed(&app, &cut), "it took the last place");
    }

    /// Its header claims 65535 by 65535, 16 GB a frame.
    #[test]
    fn a_tiny_gif_claiming_a_huge_size_is_refused() {
        let mut data = gif(&[[1, 2, 3, 255], [4, 5, 6, 255]]);
        data[6..10].fill(0xff);
        assert!(read(&data).is_err());
    }

    #[test]
    fn a_chosen_picture_is_kept_and_put_back() {
        let folder = tempfile::tempdir().unwrap();
        let picture = folder.path().join("mine.gif");
        std::fs::write(&picture, gif(&[[1, 2, 3, 255], [4, 5, 6, 255]])).unwrap();
        let file = copy_in(folder.path(), "Gavel", &picture).unwrap();
        assert_eq!(file, "Gavel.gif");
        waiting().insert("Gavel".to_owned(), file.clone());
        put(folder.path(), "Gavel", &file);
        assert!(backcord_iced_kit::icons::custom(Icon::Gavel).is_some());
        backcord_iced_kit::icons::set_custom(Icon::Gavel, None);
        // Reset while it was being read: it stays away.
        put(folder.path(), "Gavel", &file);
        assert!(backcord_iced_kit::icons::custom(Icon::Gavel).is_none());
        assert_eq!(by_name("Gavel"), Some(Icon::Gavel));
        assert_eq!(by_name("nothing"), None);
        let not_a_picture = folder.path().join("notes.txt");
        std::fs::write(&not_a_picture, "hello").unwrap();
        assert!(copy_in(folder.path(), "Gavel", &not_a_picture).is_err());
    }
}
