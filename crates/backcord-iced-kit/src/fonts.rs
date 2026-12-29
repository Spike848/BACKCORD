//! The fonts the window draws with, in a font system of the client's own.
//!
//! iced's default font system loads every font on the system (9,474 faces
//! on the machine it was measured on) and copies the fonts given through its
//! API. [`install`] replaces it with one that holds DM Sans, Figtree (the
//! Discord Phoenix theme's face, [`choose_face`]) and Twemoji from the
//! binary's own bytes and the system's monospace face for code. The
//! display name fonts join it the first time a name needs one
//! ([`name_font`]), a script DM Sans lacks loads the system's font for it
//! the first time the shaper meets it, and a character DM Sans, Twemoji and
//! its script's font lack (𝔟, ⓒ, ⠃: often the Common script's, which no
//! script asks for) loads the system's font for that character the first
//! time the shaper can't draw it ([`load_wanted`]). fontdb maps system font
//! files rather than reading them, so nothing is copied.

use std::{
    borrow::Cow,
    sync::{Arc, Mutex},
};

use iced::{
    Font,
    advanced::graphics::text::{cosmic_text, font_system},
    font::{Family, Style, Weight},
    futures::{Stream, StreamExt, channel::mpsc},
};

/// The family the window's text asks for: DM Sans's faces, or those of
/// the face a theme takes instead ([`choose_face`]), under a name of their
/// own.
pub const UI: &str = "BACKCORD Sans";

pub const REGULAR: Font = Font::with_name(UI);
pub const MEDIUM: Font = Font {
    weight: Weight::Medium,
    ..REGULAR
};
pub const SEMIBOLD: Font = Font {
    weight: Weight::Semibold,
    ..REGULAR
};
pub const BOLD: Font = Font {
    weight: Weight::Bold,
    ..REGULAR
};
pub const ITALIC: Font = Font {
    style: Style::Italic,
    ..REGULAR
};

/// The family name of the Twemoji font `crates/backcord-iced/build.rs` makes.
pub const TWEMOJI: &str = "BACKCORD Twemoji";

/// No ink, only room: the placeholders of a field's custom emoji
/// ([`crate::field_emoji`]), U+F0000 to U+F0FFF, each 1.375 em wide.
const BLANK: &[u8] = include_bytes!("../fonts/Blank.ttf");
static DM_SANS: &[u8] = include_bytes!("../fonts/DMSans[opsz,wght].ttf");

/// DM Sans, the interface's font, for pictures BACKCORD draws text on.
pub fn dm_sans() -> &'static [u8] {
    DM_SANS
}
/// Its italic, for Markdown's emphasis.
static DM_SANS_ITALIC: &[u8] = include_bytes!("../fonts/DMSans-Italic[opsz,wght].ttf");
/// Figtree and its italic, the Discord Phoenix theme's face.
const FIGTREE: &[u8] = include_bytes!("../fonts/Figtree[wght].ttf");
const FIGTREE_ITALIC: &[u8] = include_bytes!("../fonts/Figtree-Italic[wght].ttf");
/// The faces of the themes after an era: Y2K's Pixelify Sans, Frutiger
/// Aero's Open Sans, Windows XP's PT Sans (for Tahoma) and Windows 7's
/// Selawik (Microsoft's open stand-in for Segoe UI); all under the OFL.
const ERA_FACES: [&[u8]; 7] = [
    include_bytes!("../fonts/PixelifySans[wght].ttf"),
    include_bytes!("../fonts/OpenSans[wdth,wght].ttf"),
    include_bytes!("../fonts/PTSans-Regular.ttf"),
    include_bytes!("../fonts/PTSans-Bold.ttf"),
    include_bytes!("../fonts/Selawik-selawk.ttf"),
    include_bytes!("../fonts/Selawik-selawksb.ttf"),
    include_bytes!("../fonts/Selawik-selawkb.ttf"),
];

/// The face the window's text ([`UI`]) is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UiFace {
    /// DM Sans, BACKCORD's own.
    #[default]
    DmSans,
    /// Figtree, nearer Discord's gg sans: as narrow at the window's sizes
    /// and of the same heights, which DM Sans, about 5% wider, isn't.
    Figtree,
    /// The system's monospace face (Consolas on Windows), the Terminal
    /// theme's; DM Sans where there's none.
    Mono,
    /// Pixelify Sans, Y2K's.
    Pixel,
    /// Open Sans, Frutiger Aero's.
    Aero,
    /// PT Sans, Windows XP's.
    Xp,
    /// Selawik, Windows 7's.
    Seven,
}

/// The system's monospace family, once [`install`] found it.
static MONO_FAMILY: std::sync::OnceLock<String> = std::sync::OnceLock::new();

impl UiFace {
    /// The face a theme takes, by its id: Discord's four Figtree, Terminal
    /// and the era themes their own, every other one DM Sans.
    pub fn of_theme(id: &str) -> Self {
        match id {
            "discord" | "discord-light" | "discord-ash" | "discord-onyx" => UiFace::Figtree,
            "terminal" => UiFace::Mono,
            "y2k" => UiFace::Pixel,
            "frutiger-aero" => UiFace::Aero,
            "windows-xp" => UiFace::Xp,
            "windows-7" => UiFace::Seven,
            _ => UiFace::DmSans,
        }
    }

    /// The family its faces have of their own.
    fn family(self) -> &'static str {
        match self {
            UiFace::DmSans => "DM Sans",
            UiFace::Figtree => "Figtree",
            UiFace::Mono => MONO_FAMILY.get().map_or("DM Sans", String::as_str),
            UiFace::Pixel => "Pixelify Sans",
            UiFace::Aero => "Open Sans",
            UiFace::Xp => "PT Sans",
            UiFace::Seven => "Selawik",
        }
    }
}

/// The face under [`UI`] now.
static FACE: Mutex<UiFace> = Mutex::new(UiFace::DmSans);

/// Draws the window's text in `face` from now on: its faces take the name
/// [`UI`] in place of the ones before, and iced shapes its text again.
/// Nothing changes for the face there already.
pub fn choose_face(face: UiFace) {
    {
        let mut chosen = FACE.lock().expect("ui face");
        if *chosen == face {
            return;
        }
        *chosen = face;
    }
    let mut system = font_system().write().expect("font system");
    // `db_mut` also forgets the matches cosmic-text cached.
    alias_ui(system.raw().db_mut(), &ui_family(face));
    // As in `load_wanted`: only `load_font` moves the version that has
    // iced shape its text again, and a one-byte stand-in loads nothing.
    system.load_font(Cow::Owned(vec![0]));
    tracing::info!(?face, "ui face");
}

/// The face the window's text is drawn in now.
pub fn face() -> UiFace {
    *FACE.lock().expect("ui face")
}

/// Font Loader's fonts: the one chosen, whose faces take [`UI`] in place of
/// the theme's face, and the one before it. Locked after the font system.
static CUSTOM: Mutex<Custom> = Mutex::new(Custom {
    now: None,
    before: None,
});

/// The fonts Font Loader loaded that the font system still has. Text laid
/// out in the last one may be drawn once more before it's shaped again, so
/// a font goes only as another takes its place after it.
struct Custom {
    now: Option<Loaded>,
    before: Option<Loaded>,
}

/// A family Font Loader loaded, and its files.
struct Loaded {
    family: String,
    files: Vec<Arc<Vec<u8>>>,
}

impl Custom {
    fn family(&self) -> Option<&str> {
        self.now.as_ref().map(|loaded| loaded.family.as_str())
    }

    /// The font of `files` is chosen, one still here as it is. Returns its
    /// family; none, and nothing changes, when they hold no font.
    fn choose(
        &mut self,
        system: &mut cosmic_text::FontSystem,
        files: Vec<Vec<u8>>,
    ) -> Option<String> {
        let files: Vec<Arc<Vec<u8>>> = files.into_iter().map(Arc::new).collect();
        if let Some(now) = &self.now
            && now.files == files
        {
            return Some(now.family.clone());
        }
        let next = match self.before.take() {
            Some(before) if before.files == files => before,
            before => {
                self.before = before;
                load(system, files)?
            }
        };
        let family = next.family.clone();
        self.replace(system, Some(next));
        Some(family)
    }

    /// The theme's face again; false when it was that already.
    fn leave(&mut self, system: &mut cosmic_text::FontSystem) -> bool {
        let chosen = self.now.is_some();
        if chosen {
            self.replace(system, None);
        }
        chosen
    }

    /// `next` takes the place of the one chosen, which stays as the one
    /// before; the one before that goes.
    fn replace(&mut self, system: &mut cosmic_text::FontSystem, next: Option<Loaded>) {
        let last = std::mem::replace(&mut self.now, next);
        if let Some(last) = last
            && let Some(gone) = self.before.replace(last)
        {
            forget(system, &gone.files);
        }
    }
}

/// Loads a family's `files`; none, and nothing's loaded, when they hold no
/// font.
fn load(system: &mut cosmic_text::FontSystem, files: Vec<Arc<Vec<u8>>>) -> Option<Loaded> {
    let db = system.db_mut();
    let mut family = None;
    for file in &files {
        for id in db.load_font_source(cosmic_text::fontdb::Source::Binary(file.clone())) {
            if family.is_none() {
                family = db
                    .face(id)
                    .and_then(|info| info.families.first())
                    .map(|(name, _)| name.clone());
            }
        }
    }
    match family {
        Some(family) => Some(Loaded { family, files }),
        None => {
            forget(system, &files);
            None
        }
    }
}

fn forget(system: &mut cosmic_text::FontSystem, files: &[Arc<Vec<u8>>]) {
    let files: Vec<&[u8]> = files.iter().map(|file| file.as_slice()).collect();
    system.forget(&files);
}

/// The family whose faces take [`UI`] with `face` the theme's: Font Loader's
/// while one is chosen.
fn ui_family(face: UiFace) -> String {
    let custom = CUSTOM.lock().expect("custom face");
    custom.family().unwrap_or(face.family()).to_owned()
}

/// Draws the window's text in the font of `faces` (a family's files, as
/// Font Loader downloads them) from now on, whatever face the theme takes,
/// until [`drop_custom_face`]. Returns the family's name; none when
/// the files hold no font.
pub fn choose_custom_face(faces: Vec<Vec<u8>>) -> Option<String> {
    let mut system = font_system().write().expect("font system");
    let family = CUSTOM
        .lock()
        .expect("custom face")
        .choose(system.raw(), faces)?;
    alias_ui(system.raw().db_mut(), &family);
    system.load_font(Cow::Owned(vec![0]));
    tracing::info!(family, "custom ui face");
    Some(family)
}

/// The theme's face again, after [`choose_custom_face`].
pub fn drop_custom_face() {
    let mut system = font_system().write().expect("font system");
    let chosen = CUSTOM.lock().expect("custom face").leave(system.raw());
    if !chosen {
        return;
    }
    alias_ui(system.raw().db_mut(), face().family());
    system.load_font(Cow::Owned(vec![0]));
}

/// Where the emoji font comes from ([`choose_emoji_face`]).
pub enum EmojiFace<'a> {
    /// The font the binary carries.
    BuiltIn(&'static [u8]),
    /// A font made of another emoji set, kept in a file, which is mapped
    /// rather than read.
    File(&'a std::path::Path),
}

/// Emoji Packs: draws emoji from `face`, a font of the family [`TWEMOJI`],
/// from now on, in place of the one that had the name, and has iced shape
/// its text again. False, and nothing changes, when `face` holds no such
/// font.
pub fn choose_emoji_face(face: EmojiFace<'_>) -> bool {
    use cosmic_text::fontdb::Source;
    let mut system = font_system().write().expect("font system");
    let db = system.raw().db_mut();
    let named = |db: &cosmic_text::fontdb::Database, id| {
        db.face(id)
            .is_some_and(|info| info.families.iter().any(|(name, _)| name == TWEMOJI))
    };
    let old: Vec<_> = db
        .faces()
        .map(|info| info.id)
        .filter(|id| named(db, *id))
        .collect();
    let new = db.load_font_source(match face {
        EmojiFace::BuiltIn(bytes) => Source::Binary(Arc::new(bytes)),
        EmojiFace::File(path) => Source::File(path.to_owned()),
    });
    if !new.iter().any(|id| named(db, *id)) {
        for id in new {
            db.remove_face(id);
        }
        return false;
    }
    for id in old {
        db.remove_face(id);
    }
    // As in `choose_face`: iced shapes its text again.
    system.load_font(Cow::Owned(vec![0]));
    tracing::info!("emoji face");
    true
}

/// Gives `family`'s faces in `db` the family [`UI`] as well, in place of
/// the faces that had it; their own family stays theirs.
fn alias_ui(db: &mut cosmic_text::fontdb::Database, family: &str) {
    let named = |info: &cosmic_text::fontdb::FaceInfo, family: &str| {
        info.families.iter().any(|(name, _)| name == family)
    };
    let old: Vec<_> = db
        .faces()
        .filter(|info| named(info, UI))
        .map(|info| info.id)
        .collect();
    for id in old {
        db.remove_face(id);
    }
    let new: Vec<_> = db
        .faces()
        .filter(|info| named(info, family))
        .cloned()
        .collect();
    for mut info in new {
        info.families = vec![(
            UI.to_owned(),
            cosmic_text::fontdb::Language::English_UnitedStates,
        )];
        db.push_face_info(info);
    }
}

/// Makes the window's font system: DM Sans and its italic, `twemoji` (the
/// font `crates/backcord-iced/build.rs` packs, or nothing), and the system's
/// monospace face for code, with DM Sans then Twemoji as the fallback list,
/// so a display name font's missing space comes from DM Sans and ❤ from
/// Twemoji. What those two lack takes the system's font for the character
/// ([`load_wanted`]).
pub fn install(twemoji: &'static [u8]) {
    let mut db = cosmic_text::fontdb::Database::new();
    db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(DM_SANS)));
    db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(
        DM_SANS_ITALIC,
    )));
    for figtree in [FIGTREE, FIGTREE_ITALIC] {
        db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(figtree)));
    }
    for era in ERA_FACES {
        db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(era)));
    }
    alias_ui(&mut db, &ui_family(face()));
    db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(BLANK)));
    if !twemoji.is_empty() {
        db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(twemoji)));
    }
    let found = monospace_file();
    if let Some(path) = &found
        && let Err(error) = db.load_font_file(path)
    {
        tracing::warn!(%error, path, "could not load the monospace font");
    }
    let mono = db
        .faces()
        .find(|face| face.monospaced)
        .map(|face| face.families[0].0.clone());
    tracing::info!(?found, ?mono, faces = db.len(), "fonts");
    if let Some(mono) = mono {
        let _ = MONO_FAMILY.set(mono.clone());
        db.set_monospace_family(mono);
        // The Terminal theme's face, chosen before the family was known.
        if face() == UiFace::Mono {
            alias_ui(&mut db, &ui_family(UiFace::Mono));
        }
    }
    db.set_sans_serif_family(UI);
    // DM Sans after the chosen face, for what Figtree lacks.
    let fallback = Fallback(&[UI, "DM Sans", TWEMOJI, "BACKCORD Blank"]);
    let mut system = font_system().write().expect("font system");
    *system.raw() =
        cosmic_text::FontSystem::new_with_locale_and_db_and_fallback("en-US".into(), db, fallback);
}

/// The system's monospace face, as fontconfig ranks them.
#[cfg(not(windows))]
fn monospace_file() -> Option<String> {
    std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "monospace"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .filter(|path| !path.is_empty())
}

/// Windows has no fontconfig: Consolas, which it ships.
#[cfg(windows)]
fn monospace_file() -> Option<String> {
    std::env::var("WINDIR")
        .ok()
        .map(|windows| format!("{windows}\\Fonts\\consola.ttf"))
        .filter(|path| std::path::Path::new(path).exists())
}

/// The fallback list, and the scripts the shaper asks about.
struct Fallback(&'static [&'static str]);

impl cosmic_text::Fallback for Fallback {
    fn common_fallback(&self) -> &[&'static str] {
        self.0
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    /// cosmic-text asks once per script it meets. A script DM Sans may lack
    /// is queued for [`load_wanted`], which loads the system's font for it
    /// outside the shaper's lock. The answer names the alias that font's
    /// face will have, so the script's text takes it ahead of any font
    /// chosen for single characters.
    fn script_fallback(&self, script: unicode_script::Script, _locale: &str) -> &[&'static str] {
        let Some(language) = script_language(script) else {
            return &[];
        };
        WANTED.lock().expect("wanted scripts").push(script);
        wake();
        std::slice::from_ref(alias(language))
    }

    /// cosmic-text (patch 1 in `vendor/cosmic-text`) hands over each
    /// cluster DM Sans, Twemoji and the script's font lack, every time it
    /// shapes one, and tries the families named here next.
    fn missing(&self, cluster: &str, families: &mut Vec<&'static str>) {
        if ask(cluster, families) {
            wake();
        }
    }
}

/// Has the window call [`load_wanted`].
fn wake() {
    if let Some(wake) = &*WAKE.lock().expect("font wake") {
        let _ = wake.unbounded_send(());
    }
}

/// Each character a cluster was missing, sorted, with the family of the
/// face chosen for it, or none while it's being looked up or when no font
/// has it: each character is looked up once.
static CHOSEN: Mutex<Vec<(char, Option<&'static str>)>> = Mutex::new(Vec::new());

/// Adds the families chosen for `cluster`'s characters to `families`, and
/// queues it for [`load_wanted`] if it has a character not asked about
/// before. ASCII is DM Sans's, and the characters shapers draw nothing for
/// don't count.
fn ask(cluster: &str, families: &mut Vec<&'static str>) -> bool {
    let mut chosen = CHOSEN.lock().expect("chosen fonts");
    let mut new = false;
    for c in cluster.chars().filter(|&c| needs_glyph(c)) {
        match chosen.binary_search_by_key(&c, |&(known, _)| known) {
            Ok(at) => {
                if let Some(family) = chosen[at].1
                    && !families.contains(&family)
                {
                    families.push(family);
                }
            }
            Err(at) => {
                chosen.insert(at, (c, None));
                new = true;
            }
        }
    }
    if new {
        MISSING
            .lock()
            .expect("missing clusters")
            .push(cluster.into());
    }
    new
}

/// Whether a character needs a glyph of its own: not ASCII, which DM Sans
/// has, and not one of the default-ignorable characters (variation
/// selectors, joiners, tags), which a shaper hides when a font lacks them.
fn needs_glyph(c: char) -> bool {
    !c.is_ascii()
        && !matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Clusters with characters not asked about before, waiting for a font.
static MISSING: Mutex<Vec<Box<str>>> = Mutex::new(Vec::new());

/// The family name a language's fallback face is known by too; one leaked
/// string per language, at most the few dozen [`script_language`] names.
fn alias(language: &'static str) -> &'static &'static str {
    static ALIASES: Mutex<Vec<(&'static str, &'static &'static str)>> = Mutex::new(Vec::new());
    let mut aliases = ALIASES.lock().expect("aliases");
    if let Some((_, alias)) = aliases.iter().find(|(known, _)| *known == language) {
        return alias;
    }
    let name: &'static str = Box::leak(format!("BACKCORD fallback {language}").into_boxed_str());
    let alias: &'static &'static str = Box::leak(Box::new(name));
    aliases.push((language, alias));
    alias
}

/// Scripts the shaper met that want a fallback font, and the wake that has
/// the window load them.
static WANTED: Mutex<Vec<unicode_script::Script>> = Mutex::new(Vec::new());
static WAKE: Mutex<Option<mpsc::UnboundedSender<()>>> = Mutex::new(None);

/// One item each time fonts the shaper wanted are in, for a subscription:
/// the window then lays its text out again. The fonts are looked up and
/// loaded on a blocking thread, as asking fontconfig runs a program.
pub fn wakes() -> impl Stream<Item = ()> {
    let (wake, wakes) = mpsc::unbounded();
    if !WANTED.lock().expect("wanted scripts").is_empty()
        || !MISSING.lock().expect("missing clusters").is_empty()
    {
        let _ = wake.unbounded_send(());
    }
    *WAKE.lock().expect("font wake") = Some(wake);
    wakes.filter_map(|()| async {
        tokio::task::spawn_blocking(load_wanted)
            .await
            .unwrap_or(false)
            .then_some(())
    })
}

/// One item each time a frame left letters for the next to draw, for a
/// subscription: that one is then drawn.
pub fn unfinished() -> impl Stream<Item = ()> {
    static WAKE: Mutex<Option<mpsc::UnboundedSender<()>>> = Mutex::new(None);
    let (wake, wakes) = mpsc::unbounded();
    *WAKE.lock().expect("letters' wake") = Some(wake);
    iced_wgpu::on_unfinished(|| {
        if let Some(wake) = &*WAKE.lock().expect("letters' wake") {
            let _ = wake.unbounded_send(());
        }
    });
    wakes
}

/// One item each time a window that stays still is to be drawn once more,
/// for a subscription, to let go of what it keeps for frames that didn't
/// come: a closed picture's texture. It sleeps only while there is such a
/// thing (`iced_wgpu::settle`).
pub fn settled() -> impl Stream<Item = ()> {
    use iced_wgpu::settle::{self, Next};
    static WAKE: Mutex<Option<mpsc::UnboundedSender<()>>> = Mutex::new(None);
    let (wake, wakes) = mpsc::unbounded();
    *WAKE.lock().expect("settling's wake") = Some(wake);
    settle::on_waiting(|| {
        if let Some(wake) = &*WAKE.lock().expect("settling's wake") {
            let _ = wake.unbounded_send(());
        }
    });
    iced::futures::stream::unfold(wakes, |mut wakes| async move {
        loop {
            match settle::next(std::time::Instant::now()) {
                Next::Now => return Some(((), wakes)),
                Next::At(due) => tokio::time::sleep_until(due.into()).await,
                Next::Nothing => wakes.next().await?,
            }
        }
    })
}

/// The language fontconfig knows a script by, for scripts DM Sans lacks.
/// Han goes by the locale: Chinese, Japanese and Korean draw it differently.
fn script_language(script: unicode_script::Script) -> Option<&'static str> {
    use unicode_script::Script;
    Some(match script {
        Script::Hangul => "ko",
        Script::Hiragana | Script::Katakana => "ja",
        Script::Han => {
            let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
                .iter()
                .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
                .unwrap_or_default()
                .to_lowercase();
            match locale.get(..5).unwrap_or(&locale) {
                tag if tag.starts_with("ja") => "ja",
                tag if tag.starts_with("ko") => "ko",
                "zh_tw" | "zh_hk" | "zh_mo" => "zh-tw",
                _ => "zh-cn",
            }
        }
        Script::Bopomofo => "zh-tw",
        Script::Cyrillic => "ru",
        Script::Greek => "el",
        Script::Arabic => "ar",
        Script::Hebrew => "he",
        Script::Armenian => "hy",
        Script::Georgian => "ka",
        Script::Thai => "th",
        Script::Lao => "lo",
        Script::Khmer => "km",
        Script::Myanmar => "my",
        Script::Devanagari => "hi",
        Script::Bengali => "bn",
        Script::Gurmukhi => "pa",
        Script::Gujarati => "gu",
        Script::Tamil => "ta",
        Script::Telugu => "te",
        Script::Kannada => "kn",
        Script::Malayalam => "ml",
        Script::Sinhala => "si",
        Script::Tibetan => "bo",
        Script::Ethiopic => "am",
        _ => return None,
    })
}

/// The system's font for a language, as fontconfig ranks them, if it covers
/// the language: its file and face index.
#[cfg(not(windows))]
fn language_font(language: &str) -> Option<(String, u32)> {
    let output = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{file}\n%{index}\n%{lang}",
            &format!(":lang={language}"),
        ])
        .output()
        .ok()?;
    let output = String::from_utf8(output.stdout).ok()?;
    let mut lines = output.lines();
    let (file, index, languages) = (
        lines.next()?,
        lines.next()?,
        lines.next().unwrap_or_default(),
    );
    // A variable font's named instance rides in the high bits.
    let index = index.parse::<u32>().ok()? & 0xffff;
    languages
        .split('|')
        .any(|known| known == language)
        .then(|| (file.to_owned(), index))
}

/// Windows has no fontconfig: the fonts it ships for each language.
#[cfg(windows)]
fn language_font(language: &str) -> Option<(String, u32)> {
    let files: &[&str] = match language {
        "ko" => &["malgun.ttf"],
        "ja" => &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"],
        "zh-cn" => &["msyh.ttc", "simsun.ttc"],
        "zh-tw" => &["msjh.ttc", "mingliu.ttc"],
        "th" | "lo" | "km" => &["LeelawUI.ttf", "leelawad.ttf"],
        "my" => &["mmrtext.ttf"],
        "bo" => &["himalaya.ttf"],
        "am" => &["ebrima.ttf"],
        "hi" | "bn" | "pa" | "gu" | "ta" | "te" | "kn" | "ml" | "si" => {
            &["Nirmala.ttc", "Nirmala.ttf"]
        }
        _ => &["segoeui.ttf"],
    };
    let fonts = std::path::Path::new(&std::env::var("WINDIR").ok()?).join("Fonts");
    files
        .iter()
        .map(|file| fonts.join(file))
        .find(|path| path.exists())
        .map(|path| (path.to_string_lossy().into_owned(), 0))
}

/// Loads the system's font for each script and each character the shaper
/// queued, one face per file, and has iced shape its text again: whether
/// anything changed.
pub fn load_wanted() -> bool {
    static TRIED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let start = std::time::Instant::now();
    let wanted = std::mem::take(&mut *WANTED.lock().expect("wanted scripts"));
    // The faces this call loads, which may have a queued character too.
    let mut added = Vec::new();
    for script in wanted {
        let Some(language) = script_language(script) else {
            continue;
        };
        {
            let mut tried = TRIED.lock().expect("tried languages");
            if tried.contains(&language) {
                continue;
            }
            tried.push(language);
        }
        let Some((file, index)) = language_font(language) else {
            tracing::info!(?script, language, "no fallback font");
            continue;
        };
        if let Some(id) = load_face(Some(language), &file, index, &[]) {
            tracing::info!(?script, language, file, index, "fallback font loaded");
            added.push(id);
        }
    }
    let mut changed = !added.is_empty();
    let clusters = std::mem::take(&mut *MISSING.lock().expect("missing clusters"));
    for cluster in clusters {
        let chars: Vec<char> = cluster.chars().filter(|&c| needs_glyph(c)).collect();
        let blocks: Vec<u32> = chars.iter().map(|&c| u32::from(c) >> 7).collect();
        // A face chosen for a character of the same block before, or loaded
        // for a script just now, that has these too saves asking the system.
        let reused = {
            let mut system = font_system().write().expect("font system");
            let db = system.raw().db();
            let faces = FACES.lock().expect("chosen faces");
            faces
                .iter()
                .filter(|(block, _)| blocks.contains(block))
                .map(|&(_, id)| id)
                .chain(added.iter().copied())
                .find(|&id| has_chars(db, id, &chars))
        };
        let found = reused.or_else(|| {
            char_fonts(&chars).into_iter().find_map(|(file, index)| {
                let id = load_face(None, &file, index, &chars)?;
                tracing::info!(cluster = &*cluster, file, index, "fallback font loaded");
                Some(id)
            })
        });
        let Some(id) = found else {
            tracing::info!(cluster = &*cluster, "no font has it");
            continue;
        };
        let Some(family) = font_system()
            .write()
            .expect("font system")
            .raw()
            .db()
            .face(id)
            .and_then(|face| face.families.first())
            .map(|(family, _)| intern(family))
        else {
            continue;
        };
        {
            let mut faces = FACES.lock().expect("chosen faces");
            for &block in &blocks {
                if !faces.contains(&(block, id)) {
                    faces.push((block, id));
                }
            }
        }
        let mut chosen = CHOSEN.lock().expect("chosen fonts");
        for c in chars {
            if let Ok(at) = chosen.binary_search_by_key(&c, |&(known, _)| known) {
                chosen[at].1 = Some(family);
            }
        }
        changed = true;
    }
    if changed {
        tracing::info!(elapsed = ?start.elapsed(), "fallback fonts chosen");
        // iced shapes text again only when its font system's version moves,
        // and only `load_font` moves it. It would copy a real font, so it
        // gets a one-byte stand-in, which fontdb rejects. An owned one: iced
        // takes borrowed bytes at an address it has seen before as loaded
        // already, and the version wouldn't move a second time.
        font_system()
            .write()
            .expect("font system")
            .load_font(Cow::Owned(vec![0]));
    }
    changed
}

/// The faces chosen for characters, by the block of 128 code points each
/// was chosen for.
static FACES: Mutex<Vec<(u32, cosmic_text::fontdb::ID)>> = Mutex::new(Vec::new());

/// A font family's name to hand cosmic-text, one leaked string per family
/// chosen, a few at most.
fn intern(family: &str) -> &'static str {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().expect("family names");
    if let Some(name) = names.iter().find(|name| **name == family) {
        return name;
    }
    let name: &'static str = Box::leak(family.into());
    names.push(name);
    name
}

/// Adds the face `index` of `file` (a collection keeps only that one) if it
/// has a glyph for each of `chars`, and the face again where cosmic-text
/// would pass it over: under the alias of the `language` it's loaded for,
/// which the script's text asks for by name, and upright and italic at
/// normal width, as cosmic-text tries only the faces of the text's own style
/// and width. Any weight does: the shaper takes a face at the weight nearest
/// the text's (patch 2 in `vendor/cosmic-text`). Its id, if it's in.
fn load_face(
    language: Option<&'static str>,
    file: &str,
    index: u32,
    chars: &[char],
) -> Option<cosmic_text::fontdb::ID> {
    use cosmic_text::fontdb::{Database, Language, Stretch, Style};
    let path = std::path::Path::new(file);
    let known = |db: &Database| {
        db.faces()
            .find(|face| file_of(&face.source) == Some(path) && face.index == index)
            .map(|face| face.id)
    };
    let there = known(font_system().write().expect("font system").raw().db());
    // Read with the lock free: the window draws no text while it's held.
    let read = if there.is_some() {
        None
    } else {
        let mut apart = Database::new();
        if let Err(error) = apart.load_font_file(path) {
            tracing::warn!(%error, file, "could not load a fallback font");
            return None;
        }
        let face = apart.faces().find(|face| face.index == index)?.clone();
        if !has_chars(&apart, face.id, chars) {
            return None;
        }
        Some(face)
    };
    let mut system = font_system().write().expect("font system");
    let db = system.raw().db_mut();
    let id = match (known(db), read) {
        (Some(id), _) => id,
        (None, Some(face)) => db.push_face_info(face),
        (None, None) => return None,
    };
    if !has_chars(db, id, chars) {
        return None;
    }
    let mut face = db.face(id)?.clone();
    if let Some(language) = language {
        face.families = vec![(
            (*alias(language)).to_owned(),
            Language::English_UnitedStates,
        )];
    }
    for style in [Style::Normal, Style::Italic] {
        let there = db.faces().any(|known| {
            file_of(&known.source) == Some(path)
                && known.index == index
                && known.families == face.families
                && known.style == style
                && known.stretch == Stretch::Normal
        });
        if !there {
            db.push_face_info(cosmic_text::fontdb::FaceInfo {
                style,
                stretch: Stretch::Normal,
                ..face.clone()
            });
        }
    }
    Some(id)
}

/// The file a face comes from: named, or once drawn with, shared.
fn file_of(source: &cosmic_text::fontdb::Source) -> Option<&std::path::Path> {
    use cosmic_text::fontdb::Source;
    match source {
        Source::File(path) | Source::SharedFile(path, _) => Some(path),
        Source::Binary(_) => None,
    }
}

/// Whether face `id` has a glyph for each of `chars`, from its character
/// map, read where fontdb maps the file.
fn has_chars(
    db: &cosmic_text::fontdb::Database,
    id: cosmic_text::fontdb::ID,
    chars: &[char],
) -> bool {
    chars.is_empty()
        || db
            .with_face_data(id, |data, index| {
                ttf_parser::Face::parse(data, index)
                    .is_ok_and(|face| chars.iter().all(|&c| face.glyph_index(c).is_some()))
            })
            .unwrap_or(false)
}

/// The system's fonts that may have `chars`, best first: fontconfig's
/// best match for them.
#[cfg(not(windows))]
fn char_fonts(chars: &[char]) -> Vec<(String, u32)> {
    let charset: Vec<String> = chars
        .iter()
        .map(|&c| format!("{:x}", u32::from(c)))
        .collect();
    let Ok(output) = std::process::Command::new("fc-match")
        .args([
            "-f",
            "%{file}\n%{index}",
            &format!(":charset={}", charset.join(" ")),
        ])
        .output()
    else {
        return Vec::new();
    };
    let output = String::from_utf8_lossy(&output.stdout);
    let mut lines = output.lines();
    match (
        lines.next(),
        lines.next().and_then(|index| index.parse::<u32>().ok()),
    ) {
        // A variable font's named instance rides in the high bits.
        (Some(file), Some(index)) if !file.is_empty() => vec![(file.to_owned(), index & 0xffff)],
        _ => Vec::new(),
    }
}

/// Windows has no fontconfig: the fonts it ships for symbols, letter-like
/// characters and the scripts its UI font lacks, in the order they're tried.
#[cfg(windows)]
fn char_fonts(_chars: &[char]) -> Vec<(String, u32)> {
    const FILES: &[(&str, u32)] = &[
        ("segoeui.ttf", 0),
        ("seguisym.ttf", 0),
        // Cambria Math.
        ("cambria.ttc", 1),
        ("seguihis.ttf", 0),
        ("gadugi.ttf", 0),
        ("ebrima.ttf", 0),
        ("himalaya.ttf", 0),
        ("msgothic.ttc", 0),
        ("simsunb.ttf", 0),
        ("seguiemj.ttf", 0),
        ("javatext.ttf", 0),
        ("Nirmala.ttc", 0),
        ("Nirmala.ttf", 0),
        ("micross.ttf", 0),
        ("malgun.ttf", 0),
        ("YuGothM.ttc", 0),
        ("msyh.ttc", 0),
        ("msjh.ttc", 0),
        ("mmrtext.ttf", 0),
        ("LeelawUI.ttf", 0),
        ("monbaiti.ttf", 0),
        ("taile.ttf", 0),
        ("phagspa.ttf", 0),
        ("mvboli.ttf", 0),
        ("msyi.ttf", 0),
        ("ntailu.ttf", 0),
        ("segoeuil.ttf", 0),
        ("l_10646.ttf", 0),
        // Windows 11's collection of rarer scripts, such as Elbasan.
        ("SansSerifCollection.ttf", 0),
    ];
    let Ok(windows) = std::env::var("WINDIR") else {
        return Vec::new();
    };
    let fonts = std::path::Path::new(&windows).join("Fonts");
    FILES
        .iter()
        .map(|&(file, index)| (fonts.join(file), index))
        .filter(|(path, _)| path.exists())
        .map(|(path, index)| (path.to_string_lossy().into_owned(), index))
        .collect()
}

/// The font of a display name style's `family` at `weight`, or DM Sans.
/// Each of the eleven files is added to the font system the first time a
/// name needs it; the bytes are the binary's own, mapped with it, and only
/// the faces asked for are parsed.
pub fn name_font(family: Option<&'static str>, weight: u16) -> Font {
    let Some(family) = family else {
        return Font {
            weight: font_weight(weight),
            ..REGULAR
        };
    };
    static LOADED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut loaded = LOADED.lock().expect("loaded name fonts");
    if !loaded.contains(&family) {
        loaded.push(family);
        if let Some(bytes) = name_font_bytes(family) {
            let mut system = font_system().write().expect("font system");
            // `db_mut` also forgets the matches cosmic-text cached.
            system
                .raw()
                .db_mut()
                .load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(bytes)));
            tracing::info!(family, "display name font loaded");
        }
    }
    Font {
        family: Family::Name(family),
        weight: font_weight(weight),
        ..REGULAR
    }
}

/// The bytes of a display name style's font family, from the kit's `fonts/`.
fn name_font_bytes(family: &str) -> Option<&'static [u8]> {
    macro_rules! font {
        ($file:literal) => {
            include_bytes!(concat!("../fonts/", $file)).as_slice()
        };
    }
    Some(match family {
        "Sakura" => font!("DisplayName-Sakura.ttf"),
        "Jellybean" => font!("DisplayName-Jellybean.ttf"),
        "Modern" => font!("DisplayName-Modern.ttf"),
        "Néo-castel" => font!("DisplayName-Medieval.otf"),
        "8Bit" => font!("DisplayName-8Bit.ttf"),
        "Sinistre" => font!("DisplayName-Vampyre.ttf"),
        "Tempo" => font!("DisplayName-Tempo.ttf"),
        "Monkey Bars" => font!("DisplayName-MonkeyBars.ttf"),
        "Mainframe" => font!("DisplayName-Mainframe.ttf"),
        "Headbang" => font!("DisplayName-Headbang.ttf"),
        "Journal" => font!("DisplayName-Journal.ttf"),
        _ => return None,
    })
}

/// iced's nine weights, nearest first: 548 shows as 500.
pub fn font_weight(weight: u16) -> Weight {
    match (weight + 50) / 100 {
        0 | 1 => Weight::Thin,
        2 => Weight::ExtraLight,
        3 => Weight::Light,
        4 => Weight::Normal,
        5 => Weight::Medium,
        6 => Weight::Semibold,
        7 => Weight::Bold,
        8 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// A name's own font, as a name style sets it: its family and weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameFont {
    pub family: &'static str,
    pub weight: u16,
}

/// A name as it's given to the font system. Journal has no space, only a
/// no-break one, and cosmic-text draws the font's missing-glyph box for a
/// space rather than taking one from a fallback font.
pub fn shown_name(name: &str, font: Option<NameFont>) -> Cow<'_, str> {
    match font.map(|font| font.family) {
        Some("Journal") if name.contains(' ') => name.replace(' ', "\u{a0}").into(),
        _ => name.into(),
    }
}

/// The font a name shows in: its own, else DM Sans at `weight`.
pub fn style_font(font: Option<NameFont>, weight: u16) -> Font {
    match font {
        Some(font) => name_font(Some(font.family), font.weight),
        None => name_font(None, weight),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each glyph of `text` in DM Sans at `weight`, upright or italic: its
    /// glyph id, and its face's file.
    fn shape(text: &str, weight: u16, italic: bool) -> Vec<(u16, Option<std::path::PathBuf>)> {
        use cosmic_text::{Attrs, Buffer, Metrics, Shaping};
        let mut system = font_system().write().expect("font system");
        let raw = system.raw();
        let mut buffer = Buffer::new(raw, Metrics::new(16.0, 20.0));
        let attrs = Attrs::new()
            .family(cosmic_text::Family::Name("DM Sans"))
            .weight(cosmic_text::Weight(weight))
            .style(if italic {
                cosmic_text::Style::Italic
            } else {
                cosmic_text::Style::Normal
            });
        buffer.set_text(raw, text, &attrs, Shaping::Advanced, None);
        buffer
            .layout_runs()
            .flat_map(|run| {
                run.glyphs
                    .iter()
                    .map(|glyph| (glyph.glyph_id, glyph.font_id))
            })
            .map(|(glyph, id)| {
                let file = raw
                    .db()
                    .face(id)
                    .and_then(|face| file_of(&face.source).map(Into::into));
                (glyph, file)
            })
            .collect()
    }

    /// How many faces the font system holds from `file`.
    fn faces_from(file: &std::path::Path) -> usize {
        let mut system = font_system().write().expect("font system");
        system
            .raw()
            .db()
            .faces()
            .filter(|face| file_of(&face.source) == Some(file))
            .count()
    }

    /// A character none of the window's own fonts has (Fraktur, of the
    /// Common script) gets the system's font for it, loaded once, and
    /// draws in it at every weight and in italics.
    #[test]
    fn a_character_no_font_has_gets_the_systems_font_once() {
        crate::testing::install_fonts();
        // fc-match names the nearest font even when none has it.
        let any = std::process::Command::new("fc-list")
            .arg(":charset=1d51f")
            .output()
            .is_ok_and(|listed| !listed.stdout.is_empty());
        let found = char_fonts(&['𝔟']).into_iter().next().filter(|_| any);
        let Some((file, _)) = found else {
            eprintln!("no system font has 𝔟; nothing to test");
            return;
        };
        let file = std::path::PathBuf::from(file);
        let name = "\u{1d51f}\u{1d51e}\u{1d531}";
        assert!(
            shape(name, 400, false).iter().all(|(glyph, _)| *glyph == 0),
            "boxes before"
        );
        assert!(load_wanted(), "a font was chosen");
        let faces = faces_from(&file);
        assert!(faces > 0, "{} loaded", file.display());
        for (weight, italic) in [(400, false), (600, false), (700, false), (400, true)] {
            let glyphs = shape(name, weight, italic);
            assert!(
                glyphs
                    .iter()
                    .all(|(glyph, face)| *glyph != 0 && face.as_deref() == Some(file.as_path())),
                "weight {weight}, italic {italic}: {glyphs:?}"
            );
        }
        // Shaped again, nothing more is looked up or loaded.
        assert!(
            !MISSING
                .lock()
                .expect("missing clusters")
                .iter()
                .any(|cluster| cluster.contains('\u{1d51f}'))
        );
        load_wanted();
        assert_eq!(faces_from(&file), faces);
    }

    /// What Discord's built-in commands write (/shrug, /tableflip, /unflip)
    /// has kana and other signs no font of the window's has: each still a
    /// box has been asked of the system, which has no font for it.
    #[test]
    fn the_built_in_commands_faces_are_asked_of_the_system() {
        crate::testing::install_fonts();
        let faces = ["¯\\_(ツ)_/¯", "(╯°□°)╯︵ ┻━┻", "┬─┬ノ( º _ ºノ)"];
        for face in faces {
            shape(face, 400, false);
        }
        load_wanted();
        for c in faces.concat().chars().filter(|&c| needs_glyph(c)) {
            let boxed = shape(&c.to_string(), 400, false)
                .iter()
                .any(|(glyph, _)| *glyph == 0);
            let chosen = CHOSEN.lock().expect("chosen fonts");
            assert!(
                !boxed || chosen.iter().any(|(known, _)| *known == c),
                "{c:?} was never asked for"
            );
        }
    }

    /// Choosing a face puts its faces, upright and italic, under the
    /// window's family in place of the ones there before, and keeps every
    /// face under its own family too. A database of its own, so no other
    /// test's text changes face.
    #[test]
    fn a_chosen_face_takes_the_windows_family() {
        let mut db = cosmic_text::fontdb::Database::new();
        for font in [DM_SANS, DM_SANS_ITALIC, FIGTREE, FIGTREE_ITALIC] {
            db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(font)));
        }
        let under = |db: &cosmic_text::fontdb::Database, family: &str| -> Vec<String> {
            let mut names: Vec<String> = db
                .faces()
                .filter(|info| info.families.iter().any(|(name, _)| name == family))
                .map(|info| info.post_script_name.clone())
                .collect();
            names.sort();
            names
        };
        let (dm_sans, figtree) = (under(&db, "DM Sans"), under(&db, "Figtree"));
        assert_eq!(dm_sans.len(), 2, "upright and italic");
        assert_eq!(figtree.len(), 2, "upright and italic");
        alias_ui(&mut db, UiFace::DmSans.family());
        assert_eq!(under(&db, UI), dm_sans);
        alias_ui(&mut db, UiFace::Figtree.family());
        assert_eq!(under(&db, UI), figtree);
        alias_ui(&mut db, UiFace::DmSans.family());
        assert_eq!(under(&db, UI), dm_sans);
        assert_eq!(under(&db, "Figtree"), figtree, "its own family stays");
        assert_eq!(UiFace::of_theme("discord"), UiFace::Figtree);
        assert_eq!(UiFace::of_theme("backdoor"), UiFace::DmSans);
        assert_eq!(UiFace::of_theme("terminal"), UiFace::Mono);
        assert_eq!(UiFace::of_theme("y2k"), UiFace::Pixel);
        assert_eq!(UiFace::of_theme("frutiger-aero"), UiFace::Aero);
        assert_eq!(UiFace::of_theme("windows-xp"), UiFace::Xp);
        assert_eq!(UiFace::of_theme("windows-7"), UiFace::Seven);
    }

    /// Font Loader's fonts: however many are chosen, one after another, off
    /// and on again, the font system holds two at most, the last one's glyphs
    /// still to be had, and nothing keeps the files of those before. A font
    /// system of its own, so no other test's text changes face.
    #[test]
    fn font_loader_keeps_the_font_chosen_and_the_one_before() {
        use cosmic_text::{Attrs, Buffer, Metrics, Shaping};
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(DM_SANS)));
        let mut system = cosmic_text::FontSystem::new_with_locale_and_db("en-US".into(), db);
        let own = system.held().0;
        assert_eq!(own, DM_SANS.len());
        let mut custom = Custom {
            now: None,
            before: None,
        };
        // Its first glyph's font, once laid out in the window's family.
        let laid = |system: &mut cosmic_text::FontSystem| {
            let mut buffer = Buffer::new(system, Metrics::new(16.0, 20.0));
            let attrs = Attrs::new().family(cosmic_text::Family::Name(UI));
            buffer.set_text(system, "Ferry", &attrs, Shaping::Advanced, None);
            let run = buffer.layout_runs().next().expect("a line");
            (run.glyphs[0].font_id, run.glyphs[0].font_weight)
        };
        let choose =
            |custom: &mut Custom, system: &mut cosmic_text::FontSystem, files: &[&[u8]]| {
                let files = files.iter().map(|file| file.to_vec()).collect();
                let family = custom.choose(system, files)?;
                alias_ui(system.db_mut(), &family);
                Some(family)
            };
        let figtree = [FIGTREE, FIGTREE_ITALIC];
        let xp = [ERA_FACES[2], ERA_FACES[3]];
        let aero = [ERA_FACES[1]];
        let size = |files: &[&[u8]]| files.iter().map(|file| file.len()).sum::<usize>();

        let chosen = choose(&mut custom, &mut system, &figtree);
        assert_eq!(chosen.as_deref(), Some("Figtree"));
        let (first, weight) = laid(&mut system);
        let file = Arc::downgrade(&custom.now.as_ref().expect("chosen").files[0]);
        choose(&mut custom, &mut system, &xp).expect("a font");
        assert_ne!(laid(&mut system).0, first);
        assert!(
            system.get_font(first, weight).is_some(),
            "text laid out before still draws"
        );
        assert_eq!(system.held().0, own + size(&figtree) + size(&xp));
        // The one before again is the one that's here; the same again too.
        for _ in 0..2 {
            choose(&mut custom, &mut system, &figtree).expect("a font");
            laid(&mut system);
            assert_eq!(system.held().0, own + size(&figtree) + size(&xp));
        }
        // Files with no font change nothing.
        assert!(choose(&mut custom, &mut system, &[b"no font"]).is_none());
        assert_eq!(custom.family(), Some("Figtree"));
        // A third, and off: the first goes, and nothing has its file.
        choose(&mut custom, &mut system, &aero).expect("a font");
        assert_eq!(system.held().0, own + size(&figtree) + size(&aero));
        assert!(custom.leave(&mut system));
        assert!(!custom.leave(&mut system), "off already");
        alias_ui(system.db_mut(), "DM Sans");
        assert_eq!(system.held().0, own + size(&aero));
        assert!(file.upgrade().is_none(), "its file is held");
        assert!(system.get_font(first, weight).is_none());
        // On again.
        choose(&mut custom, &mut system, &aero).expect("a font");
        assert_eq!(system.held().0, own + size(&aero));
    }

    /// The shaper is told the family chosen for a character, and a
    /// character is queued for a font only the first time.
    #[test]
    fn a_character_is_asked_about_once() {
        let mut families = Vec::new();
        assert!(ask("\u{2803}x", &mut families), "new");
        assert!(!ask("\u{2803}", &mut families), "asked already");
        assert!(families.is_empty(), "nothing chosen yet");
        {
            let mut chosen = CHOSEN.lock().expect("chosen fonts");
            let at = chosen
                .binary_search_by_key(&'\u{2803}', |&(known, _)| known)
                .expect("asked");
            chosen[at].1 = Some("Braille Sans");
        }
        assert!(!ask("\u{2803}", &mut families));
        assert_eq!(families, ["Braille Sans"]);
        // Joiners and variation selectors draw nothing, and ASCII is DM Sans's.
        assert!(!ask("a\u{fe0f}\u{200d}", &mut families));
    }
}
