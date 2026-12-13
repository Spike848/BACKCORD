//! What Emoji Packs and Twitch Emotes do in the window (their switches are
//! among the look plug-ins', `settings/pages/look_plugins.rs`): the first
//! has the window draw emoji from another set's pictures
//! (`emojiplus_packs.rs`), the second shows 7TV's, BetterTTV's and
//! FrankerFaceZ's emotes where a message names one, and offers them in the
//! `:name` suggestions and the emoji picker. Each does nothing while off.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use backcord_core::{
    chat::{CustomEmoji, EmojiSet},
    emojiplus_emotes::{self as emotes, Emote, Table},
    emojiplus_packs::{self as packs, Pack},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Task};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    emojiplus_packs::{self as font, Source},
    form,
    layout::Prefs,
    markdown::{Body, EMOJI_MARK, Run, Shape},
    settings::look_plugins::{Look, flag, is_on, text},
};

/// Emoji Packs' set, in `look_text`: one of [`SETS`]' keys, and the font
/// file chosen for `custom`.
pub const PACK: &str = "emojiplus_pack";
pub const PACK_FILE: &str = "emojiplus_pack_file";
/// Twitch Emotes' channels as typed and as loaded, what its Reload button
/// changes, and its two choices, set while they're off.
pub const CHANNELS_TYPED: &str = "emojiplus_channels_typed";
pub const CHANNELS: &str = "emojiplus_channels";
pub const RELOAD: &str = "emojiplus_emotes_reload";
pub const LOOSE: &str = "emojiplus_emotes_loose";
pub const ANY_CASE: &str = "emojiplus_emotes_any_case";

/// The sets Emoji Packs offers: each one's key, name and what it is.
pub const SETS: [(&str, &str, &str); 11] = [
    ("", "Twemoji", "Built in: the emoji Discord draws."),
    (
        "8bit",
        "8-bit",
        "Built in: Twemoji's emoji redrawn as pixel art, 18 squares a side. The Terminal theme's.",
    ),
    (
        "y2k",
        "Y2K",
        "Built in: Twemoji's emoji as pastel pixel stickers with a violet outline. The Y2K theme's.",
    ),
    (
        "aero",
        "Aero",
        "Built in: Twemoji's emoji brighter, with a glossy shine. The Frutiger Aero theme's.",
    ),
    (
        "xp",
        "XP",
        "Built in: Twemoji's emoji with a dark outline and a drop shadow, as 2001's icons. The Windows XP theme's.",
    ),
    (
        "seven",
        "Seven",
        "Built in: Twemoji's emoji in a halo of sky-blue glass. The Windows 7 theme's.",
    ),
    (
        "noto",
        "Noto Color Emoji",
        "Google's, as on Android. Downloaded once from its repository on GitHub (11 MB).",
    ),
    (
        "fluent3d",
        "Fluent Emoji 3D",
        "Microsoft's, in 3D. Downloaded once from npm, the package @lobehub/fluent-emoji-3d (16 MB).",
    ),
    (
        "openmoji",
        "OpenMoji",
        "The open source set with black outlines. Downloaded once from its repository on GitHub (3 MB).",
    ),
    (
        "system",
        "System",
        "This computer's own emoji font: Segoe UI Emoji on Windows, in its flat colours.",
    ),
    (
        "custom",
        "Custom font file",
        "A colour emoji font of yours (.ttf, .otf or .ttc) with colour bitmaps or COLR version 0 layers.",
    ),
];

/// A set chosen in place of Twemoji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    Downloaded(Pack),
    /// A set made of Twemoji's: 8-bit, or after a theme's era.
    Styled(font::Style),
    System,
    Custom(PathBuf),
}

/// The set Emoji Packs draws, while it's on and one other than Twemoji is
/// chosen.
pub fn chosen(prefs: &Prefs) -> Option<Chosen> {
    if !is_on(prefs, Look::EmojiPacks) {
        return None;
    }
    match text(prefs, PACK) {
        "noto" => Some(Chosen::Downloaded(Pack::Noto)),
        "openmoji" => Some(Chosen::Downloaded(Pack::OpenMoji)),
        "fluent3d" => Some(Chosen::Downloaded(Pack::Fluent3d)),
        "system" => Some(Chosen::System),
        "custom" => Some(text(prefs, PACK_FILE))
            .filter(|file| !file.is_empty())
            .map(|file| Chosen::Custom(PathBuf::from(file))),
        key => font::Style::from_key(key).map(Chosen::Styled),
    }
}

/// What the window holds of the two between syncs.
#[derive(Default)]
pub struct State {
    /// Emoji Packs: the set asked for, and whether its font shows.
    pack: Option<Chosen>,
    pack_shown: bool,
    /// Twitch Emotes: the channels and reload mark the lists were asked
    /// for, the lists once they came and when, and how words name them.
    emotes_for: Option<(Vec<String>, String)>,
    emotes: Option<(Arc<Vec<Emote>>, Instant)>,
    naming: (bool, bool),
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A set's font, made and kept in a file, or why not.
    Pack(Chosen, Result<PathBuf, String>),
    /// The emotes for these channels and reload mark.
    Emotes((Vec<String>, String), Arc<Vec<Emote>>),
    /// Custom font file's button, and the file picked.
    PickFont,
    FontPicked(Option<PathBuf>),
}

fn message(event: Event) -> Message {
    Message::Look(crate::look_plugins::Event::Emojiplus(event))
}

/// What Emoji Packs is doing, for its settings to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Working,
    Shown,
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);

fn set_status(status: Status) {
    if let Ok(mut held) = STATUS.lock() {
        *held = status;
    }
}

fn status() -> Status {
    STATUS.lock().map(|held| held.clone()).unwrap_or_default()
}

/// The file a set's font is kept in: a custom or system font's by its
/// file's size and date, so another font there is made again.
fn built_file(folder: &Path, chosen: &Chosen) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let stamped = |path: &Path| {
        let mut hasher = std::hash::DefaultHasher::new();
        path.hash(&mut hasher);
        if let Ok(kept) = std::fs::metadata(path) {
            kept.len().hash(&mut hasher);
            kept.modified().ok().hash(&mut hasher);
        }
        hasher.finish()
    };
    let name = match chosen {
        // Its drawing's making, after the key: another when it's redrawn.
        Chosen::Styled(style) => format!("{}-3", style.key()),
        Chosen::Downloaded(Pack::Noto) => "noto".to_owned(),
        Chosen::Downloaded(Pack::OpenMoji) => "openmoji".to_owned(),
        Chosen::Downloaded(Pack::Fluent3d) => "fluent3d".to_owned(),
        Chosen::System => format!(
            "system-{:016x}",
            font::system_font()
                .as_deref()
                .map(stamped)
                .unwrap_or_default()
        ),
        Chosen::Custom(path) => format!("custom-{:016x}", stamped(path)),
    };
    // The number is the font's making: another when it is made otherwise.
    folder.join(format!("{name}.1.backcord.ttf"))
}

/// `chosen`'s font in BACKCORD's folder: the one kept there, else made of
/// the set, downloaded if it's one that is, and kept.
async fn prepare(root: PathBuf, chosen: Chosen) -> Result<PathBuf, String> {
    let folder = packs::folder(&root);
    let built = built_file(&folder, &chosen);
    if std::fs::metadata(&built).is_ok_and(|kept| kept.len() > 1024) {
        return Ok(built);
    }
    // The file the set comes from, and whether it holds pictures; a set
    // made of Twemoji's is made here.
    let from = match &chosen {
        Chosen::Styled(style) => {
            let style = *style;
            return keep_made(folder, built, move || {
                font::build(
                    Source::Pictures(font::styled(style, crate::TWEMOJI)),
                    crate::TWEMOJI,
                )
            })
            .await;
        }
        Chosen::Downloaded(pack) => (
            packs::download(*pack, folder.clone()).await?,
            pack.pictures(),
        ),
        Chosen::System => (
            font::system_font().ok_or("This computer has no emoji font BACKCORD knows of.")?,
            false,
        ),
        Chosen::Custom(path) => (path.clone(), false),
    };
    keep_made(folder, built, move || {
        let (file, pictures) = from;
        let bytes = std::fs::read(&file).map_err(|_| "The font's file couldn't be read.")?;
        let source = if pictures {
            Source::Pictures(packs::pictures(&bytes, font::SIDE))
        } else {
            Source::Font(bytes)
        };
        font::build(source, crate::TWEMOJI)
    })
    .await
}

/// The font `make` makes, off the UI thread, kept in `built`.
async fn keep_made(
    folder: PathBuf,
    built: PathBuf,
    make: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
) -> Result<PathBuf, String> {
    tokio::task::spawn_blocking(move || {
        let made = make()?;
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        // Whole or not at all, and never over a font the window has mapped.
        let part = built.with_extension("part");
        std::fs::write(&part, &made).map_err(|error| error.to_string())?;
        std::fs::rename(&part, &built).map_err(|error| error.to_string())?;
        Ok(built)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The window's emoji pictures made from the font before go: they're made
/// again from the one there now.
fn forget_pictures(app: &mut App) {
    app.win.pictures.emoji.borrow_mut().clear();
    crate::picker::forget_made();
    relay(app);
}

/// How long the emotes' lists serve a running window: the core asks the
/// services again once those it kept are a day old.
const EMOTES_FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// Follows the settings: the set Emoji Packs draws, and Twitch Emotes'
/// lists and how words name them.
pub fn sync(app: &mut App) -> Task<Message> {
    let mut tasks = Vec::new();
    let prefs = &app.layout.prefs;
    // A theme with emoji of its own draws them, unless another set is
    // chosen.
    let pack =
        chosen(prefs).or_else(|| crate::theme_kits::emoji(&app.theme.id).map(Chosen::Styled));
    if pack != app.look.emojiplus.pack {
        app.look.emojiplus.pack.clone_from(&pack);
        match pack {
            Some(chosen) => {
                set_status(Status::Working);
                let root = app.client.root().to_owned();
                tasks.push(Task::perform(prepare(root, chosen.clone()), move |made| {
                    message(Event::Pack(chosen, made))
                }));
            }
            None => {
                set_status(Status::Idle);
                if std::mem::take(&mut app.look.emojiplus.pack_shown) {
                    crate::fonts::choose_emoji_face(crate::fonts::EmojiFace::BuiltIn(
                        crate::TWEMOJI,
                    ));
                    forget_pictures(app);
                }
            }
        }
    }
    let prefs = &app.layout.prefs;
    let wanted = is_on(prefs, Look::TwitchEmotes).then(|| {
        (
            emotes::channels(text(prefs, CHANNELS)),
            text(prefs, RELOAD).to_owned(),
        )
    });
    let naming = (!flag(prefs, LOOSE), !flag(prefs, ANY_CASE));
    let state = &mut app.look.emojiplus;
    let stale = wanted.is_some()
        && state
            .emotes
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() > EMOTES_FRESH);
    if wanted != state.emotes_for || stale {
        // Asked of the services again when Reload was pressed; else the
        // lists kept within the day serve.
        let again = match (&wanted, &state.emotes_for) {
            (Some((_, mark)), Some((_, before))) => mark != before,
            _ => false,
        };
        state.emotes_for.clone_from(&wanted);
        state.naming = naming;
        match wanted {
            Some(wanted) => {
                if stale && let Some((_, since)) = &mut state.emotes {
                    *since = Instant::now();
                }
                let root = app.client.root().to_owned();
                tasks.push(Task::perform(
                    emotes::load(root, wanted.0.clone(), again),
                    move |found| message(Event::Emotes(wanted, Arc::new(found))),
                ));
            }
            None => {
                state.emotes = None;
                emotes::set(None);
                relay(app);
            }
        }
    } else if naming != state.naming {
        state.naming = naming;
        if let Some((found, _)) = &state.emotes {
            emotes::set(Some(Table::new(found.to_vec(), naming.0, naming.1)));
            relay(app);
        }
    }
    Task::batch(tasks)
}

/// The messages' text is laid out again, with the emotes there now.
fn relay(app: &mut App) {
    app.requests
        .push(crate::ctx::Request::Changed(crate::ctx::Pref::Rows));
    app.dirty = true;
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Pack(chosen, made) => {
            if app.look.emojiplus.pack.as_ref() != Some(&chosen) {
                return Task::none();
            }
            let shown = made.and_then(|file| {
                if crate::fonts::choose_emoji_face(crate::fonts::EmojiFace::File(&file)) {
                    return Ok(());
                }
                // Not a font after all: made again the next time.
                std::fs::remove_file(&file).ok();
                Err("The emoji pack's font couldn't be loaded.".to_owned())
            });
            match shown {
                Ok(()) => {
                    app.look.emojiplus.pack_shown = true;
                    set_status(Status::Shown);
                    forget_pictures(app);
                }
                Err(why) => {
                    tracing::warn!(why, "emoji pack");
                    app.client.app.state.notice = Some(t(why.clone()));
                    set_status(Status::Failed(why));
                    app.dirty = true;
                }
            }
            Task::none()
        }
        Event::Emotes(wanted, found) => {
            let state = &mut app.look.emojiplus;
            if state.emotes_for.as_ref() != Some(&wanted) {
                return Task::none();
            }
            let (whole, case) = state.naming;
            emotes::set(Some(Table::new(found.to_vec(), whole, case)));
            state.emotes = Some((found, Instant::now()));
            relay(app);
            Task::none()
        }
        Event::PickFont => Task::perform(
            async {
                rfd::AsyncFileDialog::new()
                    .set_title(tr("Choose an Emoji Font"))
                    .add_filter("TrueType, OpenType", &["ttf", "otf", "ttc"])
                    .pick_file()
                    .await
                    .map(|file| file.path().to_owned())
            },
            |path| message(Event::FontPicked(path)),
        ),
        Event::FontPicked(path) => {
            let Some(path) = path else {
                return Task::none();
            };
            let look = &mut app.layout.prefs.look_text;
            look.insert(PACK_FILE.to_owned(), path.to_string_lossy().into_owned());
            look.insert(PACK.to_owned(), "custom".to_owned());
            crate::layout::store(app.client.root(), "look_text", &app.layout.prefs.look_text);
            app.dirty = true;
            app.sync()
        }
    }
}

/// Emoji Packs' settings: the sets, the custom font's file and what the
/// plug-in is doing.
pub fn pack_options<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    set_text: impl Fn(&str, String) -> Message + 'a,
) -> Vec<Element<'a, Message>> {
    let mut options = Vec::new();
    options.push(form::heading(theme, tr("EMOJI SET")));
    let now = text(prefs, PACK);
    let choices = SETS
        .iter()
        .map(|(_, name, about)| form::Choice {
            title: tr(name).into(),
            description: tr(about).into(),
            colour: None,
            offered: true,
        })
        .collect();
    options.push(form::options(
        theme,
        choices,
        SETS.iter().position(|(key, ..)| *key == now).or(Some(0)),
        true,
        move |index| set_text(PACK, SETS[index].0.to_owned()),
    ));
    let file = text(prefs, PACK_FILE);
    options.push(
        iced::widget::row![
            action(
                theme,
                tr("Choose Font File…"),
                Kind::Plain,
                Some(message(Event::PickFont)),
            ),
            iced::widget::text(
                Path::new(file)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
            .size(14)
            .color(theme.secondary),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into(),
    );
    let said = if !is_on(prefs, Look::EmojiPacks) {
        Some(tr("The plug-in must be on.").to_owned())
    } else {
        match status() {
            Status::Idle => None,
            Status::Working => {
                Some(tr("Getting the set and making its font: a few seconds, once.").to_owned())
            }
            Status::Shown => Some(tr("The set is shown.").to_owned()),
            Status::Failed(why) => Some(t(why)),
        }
    };
    if let Some(said) = said {
        options.push(form::note(theme, said));
    }
    options.push(form::note(
        theme,
        tr("An emoji the set lacks keeps Twemoji's picture. Fonts with only COLR version 1 gradients or SVG pictures can't be drawn. Only the set's address is asked for; nothing of your account goes with it."),
    ));
    options
}

/// Twitch Emotes' settings: the extra channels, the two choices, Reload and
/// how many emotes came.
pub fn emote_options<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    look: crate::look::Look<'_>,
    set_text: impl Fn(&str, String) -> Message + Clone + 'a,
) -> Vec<Element<'a, Message>> {
    let mut options = Vec::new();
    let typed = text(prefs, CHANNELS_TYPED);
    let loaded = text(prefs, CHANNELS);
    options.push(form::heading(theme, tr("EXTRA TWITCH CHANNELS")));
    let on_input = set_text.clone();
    options.push(
        form::field(theme, CHANNELS_TYPED, "xqc, forsen, 71092938", typed)
            .on_input(move |typed| on_input(CHANNELS_TYPED, typed))
            .on_submit(set_text(CHANNELS, typed.trim().to_owned()))
            .into(),
    );
    options.push(form::note(
        theme,
        tr("Twitch channel names or IDs, apart by commas: their 7TV, BetterTTV and FrankerFaceZ emotes join the global ones."),
    ));
    let mark = SystemClock::mark();
    options.push(
        iced::widget::row![
            action(
                theme,
                tr("Load Channels"),
                Kind::Primary,
                (typed.trim() != loaded).then(|| set_text(CHANNELS, typed.trim().to_owned())),
            ),
            action(
                theme,
                tr("Reload Emotes"),
                Kind::Plain,
                Some(set_text(RELOAD, mark)),
            ),
        ]
        .spacing(8)
        .into(),
    );
    for (key, label) in [
        (LOOSE, "Only whole words"),
        (ANY_CASE, "Match upper and lower case exactly"),
    ] {
        // Both are on unless turned off: the key is kept while off.
        let on = !flag(prefs, key);
        let next = if on { "1".to_owned() } else { String::new() };
        options.push(form::switch(tr(label), on, Some(set_text(key, next))).view(look));
    }
    let table = emotes::table();
    let said = if !is_on(prefs, Look::TwitchEmotes) {
        tr("The plug-in must be on.").to_owned()
    } else if table.is_empty() {
        tr("No emotes loaded yet.").to_owned()
    } else {
        let [seven, better, franker] = table.counts();
        t(format!(
            "{} emotes loaded: 7TV {seven}, BetterTTV {better}, FrankerFaceZ {franker}.",
            table.emotes.len()
        ))
    };
    options.push(form::note(theme, said));
    options.push(form::note(
        theme,
        tr("A message that names an emote shows its picture; type :name to find one, or pick it under Twitch in the emoji picker, which writes its name. The lists and pictures come from the three services, without your Discord account; the lists are kept for a day."),
    ));
    options
}

/// The reload mark: the time, so each press differs from the last.
struct SystemClock;

impl SystemClock {
    fn mark() -> String {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis())
            .to_string()
    }
}

/// Each emote `body`'s text names, out of code, links and spoilers, in a
/// run of its own that its picture fills, as a custom emoji's does, with a
/// link that names it and its source under the pointer. A message of
/// nothing but emoji and emotes shows them large.
pub fn with_emotes(body: &mut Body) {
    let table = emotes::table();
    if table.is_empty() {
        return;
    }
    let mut any = false;
    for part in &mut body.parts {
        if part.shape == Shape::Code {
            continue;
        }
        for each in crate::markdown::each_runs(part) {
            let mut runs = Vec::with_capacity(each.len());
            for run in each.drain(..) {
                if run.code || run.hidden || run.link.is_some() || run.emoji.is_some() {
                    runs.push(run);
                    continue;
                }
                let found = table.found(&run.text);
                if found.is_empty() {
                    runs.push(run);
                    continue;
                }
                any = true;
                let mut at = 0;
                for (place, emote) in found {
                    if place.start > at {
                        runs.push(Run {
                            text: run.text[at..place.start].to_owned(),
                            ..run.clone()
                        });
                    }
                    runs.push(Run {
                        text: EMOJI_MARK.to_string(),
                        emoji: Some((emote.url.clone(), emote.name.clone())),
                        link: Some(emote.link()),
                        ..run.clone()
                    });
                    at = place.end;
                }
                if at < run.text.len() {
                    runs.push(Run {
                        text: run.text[at..].to_owned(),
                        ..run
                    });
                }
            }
            *each = runs;
        }
    }
    if any {
        body.jumbo = crate::markdown::only_emoji(&body.plain().replace(EMOJI_MARK, "🙂"));
    }
}

/// The pictures of the emotes [`with_emotes`] put in `body`, to ask for.
pub fn pictures_of(body: &Body, mut want: impl FnMut(&str)) {
    for run in body.parts.iter().flat_map(crate::markdown::every_run) {
        if let Some((url, _)) = &run.emoji
            && run.link.as_deref().is_some_and(emotes::is_link)
        {
            want(url);
        }
    }
}

/// An emote as the lists of custom emoji offer it: its id says what it is
/// ([`emotes::of_id`]), and it is always usable, as its name is all that
/// is written.
fn as_custom(emote: &Emote) -> CustomEmoji {
    CustomEmoji {
        text: format!(":{}:", emote.name.trim_matches(':')),
        id: emote.id(),
        animated: emote.animated,
        usable: true,
        picture: emote.url.clone(),
    }
}

/// The emoji picker's Twitch section: the emotes, each name once, whose
/// name survives a custom emoji's key (no colon inside it).
pub fn picker_set() -> Option<EmojiSet> {
    let table = emotes::table();
    let emoji: Vec<CustomEmoji> = table
        .emotes
        .iter()
        .filter(|emote| table.named(&emote.name) == Some(emote))
        .filter(|emote| !emote.name.trim_matches(':').contains(':'))
        .map(as_custom)
        .collect();
    (!emoji.is_empty()).then(|| EmojiSet {
        id: "emojiplus-twitch".to_owned(),
        server: "Twitch".to_owned(),
        icon: None,
        emoji,
    })
}

/// The emotes a `:name` being typed suggests: each as an emoji found (its
/// key a custom emoji's, its name the emote's), its picture and its source.
pub fn suggestions(
    query: &str,
    limit: usize,
) -> Vec<(backcord_core::emoji::Found, String, String)> {
    let table = emotes::table();
    table
        .suggestions(query, limit)
        .into_iter()
        .filter(|emote| !emote.name.trim_matches(':').contains(':'))
        .map(|emote| {
            (
                backcord_core::emoji::Found {
                    key: backcord_core::emoji::custom_key(&as_custom(emote)),
                    name: emote.name.clone(),
                },
                emote.url.clone(),
                emote.source.name().to_owned(),
            )
        })
        .collect()
}

/// What an emoji key writes in a field when it's an emote's: its name.
pub fn written(key: &str) -> Option<String> {
    emotes::of_key(key).map(|(name, _)| name.to_owned())
}

/// An emote's name and source, for the picker's foot, by its key.
pub fn title(key: &str) -> Option<String> {
    emotes::of_key(key).map(|(_, title)| title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::emojiplus_emotes::Source as From;

    fn emote(name: &str, from: From, animated: bool) -> Emote {
        Emote {
            name: name.into(),
            url: format!("https://cdn.7tv.app/emote/{name}/2x.webp"),
            animated,
            source: from,
        }
    }

    /// The table is the program's: the tests that set it take turns.
    static TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn a_message_shows_the_emotes_it_names_and_the_lists_offer_them() {
        let _turn = TURN.lock().unwrap_or_else(|held| held.into_inner());
        emotes::set(Some(Table::new(
            vec![
                emote("zzKEKW", From::SevenTv, false),
                emote("zzcatJAM", From::Bttv, true),
                emote("zzD:", From::Ffz, false),
                emote("zza:b", From::Ffz, false),
            ],
            true,
            true,
        )));
        let mut body = crate::markdown::plain("that was zzKEKW zzcatJAM ok");
        with_emotes(&mut body);
        let runs = &body.parts[0].runs;
        let shown: Vec<(&str, Option<&str>)> = runs
            .iter()
            .map(|run| {
                (
                    run.text.as_str(),
                    run.emoji.as_ref().map(|(_, name)| name.as_str()),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("that was ", None),
                ("\u{2003}", Some("zzKEKW")),
                (" ", None),
                ("\u{2003}", Some("zzcatJAM")),
                (" ok", None),
            ]
        );
        assert_eq!(
            crate::markdown::link_title(runs[1].link.as_deref().expect("its link")).as_deref(),
            Some("zzKEKW · 7TV")
        );
        assert!(!body.jumbo);
        // Nothing but emotes: large, as emoji alone are.
        let mut body = crate::markdown::plain("zzKEKW zzcatJAM");
        with_emotes(&mut body);
        assert!(body.jumbo);
        // Code keeps its text.
        let mut body = crate::markdown::parse("`zzKEKW`", &[], 0, "m", |_| true);
        with_emotes(&mut body);
        assert!(body.parts[0].runs.iter().all(|run| run.emoji.is_none()));

        let mut body = crate::markdown::parse("**zzKEKW** and zzkekw", &[], 0, "m", |_| true);
        with_emotes(&mut body);
        let mut urls = Vec::new();
        pictures_of(&body, |url| urls.push(url.to_owned()));
        assert_eq!(urls, ["https://cdn.7tv.app/emote/zzKEKW/2x.webp"]);

        // An emote in a table's cell has its picture asked for too, though
        // the table's typed text, where only whole words count, names none.
        crate::markdown::set_tables(true);
        let mut body =
            crate::markdown::parse("| a |\n|---|\n| **zzcatJAM** |", &[], 0, "m", |_| true);
        crate::markdown::set_tables(false);
        with_emotes(&mut body);
        let mut urls = Vec::new();
        pictures_of(&body, |url| urls.push(url.to_owned()));
        assert_eq!(urls, ["https://cdn.7tv.app/emote/zzcatJAM/2x.webp"]);

        // The picker's section and the suggestions write the plain name.
        let set = picker_set().expect("the section");
        assert_eq!(set.server, "Twitch");
        let names: Vec<&str> = set.emoji.iter().map(|emoji| emoji.text.as_str()).collect();
        assert_eq!(names, [":zzKEKW:", ":zzcatJAM:", ":zzD:"]);
        for emoji in &set.emoji {
            let key = backcord_core::emoji::custom_key(emoji);
            assert!(written(&key).is_some(), "{key}");
        }
        let key = backcord_core::emoji::custom_key(&set.emoji[2]);
        assert_eq!(written(&key).as_deref(), Some("zzD:"));
        assert_eq!(title(&key).as_deref(), Some("zzD: · FrankerFaceZ"));
        assert_eq!(written("pog:123"), None);
        let found = suggestions("zzcat", 5);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.name, "zzcatJAM");
        assert_eq!(written(&found[0].0.key).as_deref(), Some("zzcatJAM"));
        assert_eq!(found[0].2, "BetterTTV");

        // Off: nothing is shown or offered.
        emotes::set(None);
        let mut body = crate::markdown::plain("zzKEKW");
        with_emotes(&mut body);
        assert!(body.parts[0].runs.iter().all(|run| run.emoji.is_none()));
        assert!(picker_set().is_none());
        assert!(suggestions("zzkek", 5).is_empty());
    }

    #[test]
    fn a_set_is_drawn_only_while_emoji_packs_is_on() {
        let mut prefs = Prefs::default();
        prefs.look_text.insert(PACK.into(), "noto".into());
        assert_eq!(chosen(&prefs), None, "off");
        prefs.look_on.insert(Look::EmojiPacks.key().into(), true);
        assert_eq!(chosen(&prefs), Some(Chosen::Downloaded(Pack::Noto)));
        prefs.look_text.insert(PACK.into(), "custom".into());
        assert_eq!(chosen(&prefs), None, "no file chosen yet");
        prefs
            .look_text
            .insert(PACK_FILE.into(), "/tmp/a.ttf".into());
        assert_eq!(chosen(&prefs), Some(Chosen::Custom("/tmp/a.ttf".into())));
        prefs.look_text.insert(PACK.into(), "8bit".into());
        assert_eq!(chosen(&prefs), Some(Chosen::Styled(font::Style::Pixel)));
        prefs.look_text.insert(PACK.into(), "aero".into());
        assert_eq!(chosen(&prefs), Some(Chosen::Styled(font::Style::Aero)));
        prefs.look_text.remove(PACK);
        assert_eq!(chosen(&prefs), None, "Twemoji");
        // Each set's font has a file of its own.
        let folder = Path::new("/tmp/packs");
        let files: std::collections::HashSet<PathBuf> = [
            Chosen::Styled(font::Style::Pixel),
            Chosen::Styled(font::Style::Y2k),
            Chosen::Styled(font::Style::Aero),
            Chosen::Styled(font::Style::Xp),
            Chosen::Styled(font::Style::Seven),
            Chosen::Downloaded(Pack::Noto),
            Chosen::Downloaded(Pack::OpenMoji),
            Chosen::Downloaded(Pack::Fluent3d),
            Chosen::Custom("/tmp/a.ttf".into()),
            Chosen::Custom("/tmp/b.ttf".into()),
        ]
        .iter()
        .map(|chosen| built_file(folder, chosen))
        .collect();
        assert_eq!(files.len(), 10);
    }
}
