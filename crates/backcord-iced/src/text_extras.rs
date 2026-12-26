//! The text side of the "text_extras" plug-ins (`settings/pages/text_extras_page.rs`):
//! ANSI Colours, Greentext, Highlight Words, Script Badge, Bridge Names,
//! Edit Messages Locally, Colour Text's command and Custom Quote's format.
//! What they're set to is one [`Config`], made from the preferences as
//! they change and read where a message's text is laid out.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use backcord_core::chat::ChatMessage;

use crate::markdown::{Body, Part, Run, Shape};

/// What the plug-ins are set to. Each is off in the default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// ANSI Colours.
    pub ansi: bool,
    /// Greentext.
    pub greentext: bool,
    /// Highlight Words: the words, and their colour (`0xrrggbb`).
    pub words: Vec<String>,
    pub word_colour: u32,
    /// Script Badge: on, and the scripts read.
    pub scripts: bool,
    pub read: Vec<Script>,
    /// Bridge Names: on, and each bridge's name, lower-cased, with its
    /// badge.
    pub bridge: bool,
    pub origins: Vec<(String, String)>,
    /// Edit Messages Locally: on, and each edited message's text, by item.
    pub local_on: bool,
    pub local: BTreeMap<String, String>,
    /// Colour Text.
    pub colour_text: bool,
    /// Skip Confirmations: deleting a message, blocking someone.
    pub skip_delete: bool,
    pub skip_block: bool,
    /// Confirm First: a reaction on a message at least this many days old,
    /// and a call even after "don't ask again".
    pub confirm_reaction_days: Option<u64>,
    pub confirm_calls: bool,
    /// Auto-Save Files: the folder the people's folders go in.
    pub autosave: Option<PathBuf>,
}

#[cfg(not(test))]
static SHARED: std::sync::RwLock<Option<Arc<Config>>> = std::sync::RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// A test's own settings, all off unless it sets them.
    static SHARED: std::cell::RefCell<Option<Arc<Config>>> =
        const { std::cell::RefCell::new(None) };
}

/// What the plug-ins are set to now.
pub fn config() -> Arc<Config> {
    #[cfg(not(test))]
    let shared = SHARED.read().ok().and_then(|shared| shared.clone());
    #[cfg(test)]
    let shared = SHARED.with_borrow(Clone::clone);
    shared.unwrap_or_default()
}

/// Sets them.
pub fn set(config: Config) {
    let config = Some(Arc::new(config));
    #[cfg(not(test))]
    if let Ok(mut shared) = SHARED.write() {
        *shared = config;
    }
    #[cfg(test)]
    SHARED.set(config);
}

/// Whether ANSI Colours is on, for a code block as it's laid out.
pub fn ansi_on() -> bool {
    #[cfg(not(test))]
    return SHARED
        .read()
        .is_ok_and(|shared| shared.as_ref().is_some_and(|config| config.ansi));
    #[cfg(test)]
    SHARED.with_borrow(|shared| shared.as_ref().is_some_and(|config| config.ansi))
}

// ---------------------------------------------------------------------------
// ANSI Colours

/// Discord's eight text colours, 30 to 37, and grounds, 40 to 47.
const ANSI_INK: [u32; 8] = [
    0x4f545c, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xffffff,
];
const ANSI_GROUND: [u32; 8] = [
    0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];

/// An `ansi` code block's text as runs: its escape codes taken out, and
/// what they ask for (bold, underline, a colour, a ground) on the text
/// after them, as Discord draws it.
pub fn ansi_runs(code: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut style = Run {
        code: true,
        ..Run::default()
    };
    let mut text = String::new();
    let mut rest = code;
    while let Some(at) = rest.find('\u{1b}') {
        text.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // Only a colour sequence is taken out: "[", numbers apart by ";",
        // "m". Anything else stays as written, without its escape.
        let sequence = after.strip_prefix('[').and_then(|codes| {
            let end = codes.find(|c: char| !c.is_ascii_digit() && c != ';')?;
            codes[end..].starts_with('m').then(|| (&codes[..end], end))
        });
        let Some((codes, end)) = sequence else {
            rest = after;
            continue;
        };
        if !text.is_empty() {
            runs.push(Run {
                text: std::mem::take(&mut text),
                ..style.clone()
            });
        }
        for code in codes.split(';') {
            match code.parse::<usize>().unwrap_or(0) {
                0 => {
                    style = Run {
                        code: true,
                        ..Run::default()
                    };
                }
                1 => style.bold = true,
                4 => style.underline = true,
                code @ 30..=37 => style.color = Some(ANSI_INK[code - 30]),
                code @ 40..=47 => style.ground = Some(ANSI_GROUND[code - 40]),
                _ => {}
            }
        }
        rest = &after[end + 2..];
    }
    text.push_str(rest);
    if !text.is_empty() || runs.is_empty() {
        runs.push(Run { text, ..style });
    }
    runs
}

// ---------------------------------------------------------------------------
// Colour Text

/// The colours `/color` knows, with their ANSI codes.
pub const COLOURS: [(&str, u8); 10] = [
    ("gray", 30),
    ("grey", 30),
    ("red", 31),
    ("green", 32),
    ("yellow", 33),
    ("blue", 34),
    ("pink", 35),
    ("magenta", 35),
    ("cyan", 36),
    ("white", 37),
];

/// `/color red some text` (or `/colour`, with `bold` or `underline`
/// before the colour) as the `ansi` code block that shows it coloured in
/// Discord; nothing for any other text.
pub fn coloured(text: &str) -> Option<String> {
    let rest = text.trim_start();
    let rest = ["/colour", "/color"].iter().find_map(|command| {
        let head = rest.get(..command.len())?;
        let after = &rest[command.len()..];
        (head.eq_ignore_ascii_case(command) && after.starts_with(char::is_whitespace))
            .then(|| after.trim_start())
    })?;
    let mut format = 0;
    let mut rest = rest;
    let colour = loop {
        let (word, after) = rest.split_once(char::is_whitespace)?;
        let word = word.to_ascii_lowercase();
        rest = after.trim_start();
        match word.as_str() {
            "bold" => format = 1,
            "underline" => format = 4,
            word => break COLOURS.iter().find(|(name, _)| *name == word)?.1,
        }
    };
    let said = rest.trim_end();
    if said.is_empty() {
        return None;
    }
    // A fence in the text would close the block early.
    let said = said.replace("```", "`\u{200b}`\u{200b}`");
    Some(format!(
        "```ansi\n\u{1b}[{format};{colour}m{said}\u{1b}[0m\n```"
    ))
}

// ---------------------------------------------------------------------------
// Custom Quote

/// Custom Quote's format unless one is written.
pub const QUOTE_FORMAT: &str = "{quote}\\n{mention} ";

/// `message` as Custom Quote writes it in the composer: `format` with
/// `{quote}` (the text, each line after "> "), `{text}`, `{author}`,
/// `{mention}`, `{time}` (a Discord timestamp), `{link}` and `\n` (a new
/// line) filled in.
pub fn quote(format: &str, message: &ChatMessage, link: &str) -> String {
    let format = if format.trim().is_empty() {
        QUOTE_FORMAT
    } else {
        format
    };
    let quoted = message
        .body
        .lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let user = backcord_core::discord::sender_user(&message.sender).unwrap_or(&message.sender);
    let mention = format!("<@{user}>");
    let time = format!("<t:{}:f>", message.timestamp);
    let fills: [(&str, &str); 7] = [
        ("\\n", "\n"),
        ("{quote}", &quoted),
        ("{text}", &message.body),
        ("{author}", &message.author),
        ("{mention}", &mention),
        ("{time}", &time),
        ("{link}", link),
    ];
    // One pass over the format, so a placeholder in what's filled in (a
    // message saying "{author}") stays as written.
    let mut written = String::with_capacity(format.len() + message.body.len() * 2);
    let mut rest = format;
    while !rest.is_empty() {
        if let Some((name, fill)) = fills.iter().find(|(name, _)| rest.starts_with(name)) {
            written.push_str(fill);
            rest = &rest[name.len()..];
        } else {
            let letter = rest.chars().next().unwrap_or_default();
            written.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    written
}

// ---------------------------------------------------------------------------
// Greentext

/// Greentext's green, as imageboards have it.
const GREEN: u32 = 0x789922;

/// Colours green the lines that start with `>` right before their text,
/// as `>be me`: Discord's quotes, with a space after the `>`, are parts
/// of their own and stay as they are.
pub fn greentext(body: &mut Body) {
    for part in &mut body.parts {
        if part.shape != Shape::Text || part.quoted || part.table.is_some() {
            continue;
        }
        let mut runs = Vec::with_capacity(part.runs.len());
        let (mut line_start, mut green) = (true, false);
        for run in std::mem::take(&mut part.runs) {
            if !run.text.contains('\n') && !line_start && !green {
                runs.push(run);
                continue;
            }
            for piece in run.text.split_inclusive('\n') {
                if line_start {
                    green = run.emoji.is_none()
                        && !run.code
                        && piece.starts_with('>')
                        && piece[1..]
                            .chars()
                            .next()
                            .is_some_and(|next| !next.is_whitespace() && next != '>');
                }
                line_start = piece.ends_with('\n');
                let plain = run.color.is_none() && run.link.is_none() && !run.code;
                runs.push(Run {
                    text: piece.to_owned(),
                    color: if green && plain && run.emoji.is_none() {
                        Some(GREEN)
                    } else {
                        run.color
                    },
                    ..run.clone()
                });
            }
        }
        part.runs = runs;
    }
}

// ---------------------------------------------------------------------------
// Highlight Words

/// Highlight Words' colour unless one is chosen.
pub const WORD_COLOUR: u32 = 0xf0b232;

/// Where `words` (lower-cased) stand in `text` as whole words, whatever
/// their case, in order and apart.
fn word_marks(text: &str, words: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut marks = Vec::new();
    let mut before: Option<char> = None;
    let mut skip_to = 0;
    for (at, character) in text.char_indices() {
        if at >= skip_to && before.is_none_or(|before| !before.is_alphanumeric()) {
            let found = words.iter().find_map(|word| {
                let mut rest = text[at..].char_indices();
                let mut end = at;
                for wanted in word.chars() {
                    let (offset, got) = rest.next()?;
                    if !got.to_lowercase().eq(std::iter::once(wanted)) {
                        return None;
                    }
                    end = at + offset + got.len_utf8();
                }
                text[end..]
                    .chars()
                    .next()
                    .is_none_or(|after| !after.is_alphanumeric())
                    .then_some(end)
            });
            if let Some(end) = found {
                marks.push(at..end);
                skip_to = end;
            }
        }
        before = Some(character);
    }
    marks
}

/// Colours the words chosen wherever they show in `body`, but in code,
/// links, mentions, emoji and covered spoilers.
pub fn highlight_words(body: &mut Body, words: &[String], colour: u32) {
    if words.is_empty() {
        return;
    }
    for part in &mut body.parts {
        if part.shape == Shape::Code || part.table.is_some() {
            continue;
        }
        if !part.runs.iter().any(markable) {
            continue;
        }
        let mut runs = Vec::with_capacity(part.runs.len());
        for run in std::mem::take(&mut part.runs) {
            let marks = if markable(&run) {
                word_marks(&run.text, words)
            } else {
                Vec::new()
            };
            if marks.is_empty() {
                runs.push(run);
                continue;
            }
            let mut at = 0;
            for mark in marks {
                if mark.start > at {
                    runs.push(Run {
                        text: run.text[at..mark.start].to_owned(),
                        ..run.clone()
                    });
                }
                runs.push(Run {
                    text: run.text[mark.clone()].to_owned(),
                    color: Some(colour),
                    bold: true,
                    ..run.clone()
                });
                at = mark.end;
            }
            if at < run.text.len() {
                runs.push(Run {
                    text: run.text[at..].to_owned(),
                    ..run
                });
            }
        }
        part.runs = runs;
    }
}

/// Whether Highlight Words may colour a run: plain text only.
fn markable(run: &Run) -> bool {
    !run.code && run.link.is_none() && run.emoji.is_none() && !run.hidden && run.color.is_none()
}

// ---------------------------------------------------------------------------
// Script Badge

/// A writing system Script Badge tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Latin,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Devanagari,
    Thai,
    Chinese,
    Japanese,
    Korean,
    Armenian,
    Georgian,
}

impl Script {
    pub const ALL: [Script; 12] = [
        Script::Latin,
        Script::Cyrillic,
        Script::Greek,
        Script::Arabic,
        Script::Hebrew,
        Script::Devanagari,
        Script::Thai,
        Script::Chinese,
        Script::Japanese,
        Script::Korean,
        Script::Armenian,
        Script::Georgian,
    ];

    /// Its name, which is also its word in the setting.
    pub fn name(self) -> &'static str {
        match self {
            Script::Latin => "Latin",
            Script::Cyrillic => "Cyrillic",
            Script::Greek => "Greek",
            Script::Arabic => "Arabic",
            Script::Hebrew => "Hebrew",
            Script::Devanagari => "Devanagari",
            Script::Thai => "Thai",
            Script::Chinese => "Chinese",
            Script::Japanese => "Japanese",
            Script::Korean => "Korean",
            Script::Armenian => "Armenian",
            Script::Georgian => "Georgian",
        }
    }

    /// What its badge says, in English for the translation table.
    pub fn badge(self) -> &'static str {
        match self {
            Script::Latin => "Written in the Latin alphabet",
            Script::Cyrillic => "Written in the Cyrillic alphabet",
            Script::Greek => "Written in the Greek alphabet",
            Script::Arabic => "Written in the Arabic alphabet",
            Script::Hebrew => "Written in the Hebrew alphabet",
            Script::Devanagari => "Written in Devanagari",
            Script::Thai => "Written in the Thai alphabet",
            Script::Chinese => "Written in Chinese characters",
            Script::Japanese => "Written in Japanese",
            Script::Korean => "Written in Korean (Hangul)",
            Script::Armenian => "Written in the Armenian alphabet",
            Script::Georgian => "Written in the Georgian alphabet",
        }
    }

    /// The script a letter belongs to; nothing for digits, signs and emoji.
    fn of(character: char) -> Option<Script> {
        if character.is_ascii() {
            return character.is_ascii_alphabetic().then_some(Script::Latin);
        }
        Some(match character as u32 {
            0xc0..=0x24f | 0x1e00..=0x1eff if character.is_alphabetic() => Script::Latin,
            0x370..=0x3ff | 0x1f00..=0x1fff => Script::Greek,
            0x400..=0x52f => Script::Cyrillic,
            0x531..=0x58f => Script::Armenian,
            0x590..=0x5ff => Script::Hebrew,
            0x600..=0x6ff | 0x750..=0x77f | 0xfb50..=0xfdff | 0xfe70..=0xfeff => Script::Arabic,
            0x900..=0x97f => Script::Devanagari,
            0xe00..=0xe7f => Script::Thai,
            0x10a0..=0x10ff => Script::Georgian,
            0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => Script::Korean,
            0x3040..=0x30ff => Script::Japanese,
            0x3400..=0x4dbf | 0x4e00..=0x9fff => Script::Chinese,
            _ => return None,
        })
    }
}

/// The scripts a setting names, apart by commas; Latin for none.
pub fn scripts_read(written: &str) -> Vec<Script> {
    let read: Vec<Script> = Script::ALL
        .into_iter()
        .filter(|script| {
            written
                .split(',')
                .any(|word| word.trim().eq_ignore_ascii_case(script.name()))
        })
        .collect();
    if read.is_empty() {
        vec![Script::Latin]
    } else {
        read
    }
}

/// The script most of the letters of `texts` are in, when there are at
/// least four letters and more than half are its own. Chinese characters
/// beside kana count as Japanese.
pub fn script_of<'t>(texts: impl Iterator<Item = &'t str>) -> Option<Script> {
    let mut counts = [0_usize; Script::ALL.len()];
    for character in texts.flat_map(str::chars) {
        if let Some(script) = Script::of(character) {
            counts[script as usize] += 1;
        }
    }
    let (chinese, japanese) = (Script::Chinese as usize, Script::Japanese as usize);
    if counts[japanese] > 0 {
        counts[japanese] += std::mem::take(&mut counts[chinese]);
    }
    let total: usize = counts.iter().sum();
    let (most, count) = counts
        .iter()
        .copied()
        .enumerate()
        .max_by_key(|(_, count)| *count)?;
    (total >= 4 && count * 2 > total).then(|| Script::ALL[most])
}

/// Script Badge: under a body mostly in a script not among `read`, a
/// small line naming it.
pub fn script_badge(body: &mut Body, read: &[Script]) {
    let texts = body
        .parts
        .iter()
        .filter(|part| part.shape != Shape::Code)
        .flat_map(|part| &part.runs)
        .filter(|run| !run.code && run.link.is_none() && run.emoji.is_none())
        .map(|run| run.text.as_str());
    let Some(script) = script_of(texts) else {
        return;
    };
    // Whoever reads Japanese reads Chinese characters too.
    let known =
        read.contains(&script) || (script == Script::Chinese && read.contains(&Script::Japanese));
    if !known {
        body.parts
            .push(note(backcord_iced_kit::i18n::tr(script.badge())));
        body.jumbo = false;
    }
}

/// A small line of BACKCORD's own under a message's text.
fn note(words: &str) -> Part {
    Part {
        shape: Shape::Subtext,
        quoted: false,
        quote_start: false,
        quote_end: false,
        margin: 2.0,
        padding: 0.0,
        runs: vec![Run {
            text: words.to_owned(),
            italic: true,
            ..Run::default()
        }],
        table: None,
        regex: false,
    }
}

// ---------------------------------------------------------------------------
// Bridge Names

/// The bridges Bridge Names knows unless others are written: each name and
/// its badge.
pub const ORIGINS: &str = "telegram=TG, matrix=MX, slack=SL, irc=IRC, whatsapp=WA, signal=SG, guilded=GD, revolt=RV, minecraft=MC, reddit=RD, twitch=TW, discord=DC";

/// `name=badge` pairs, apart by commas or lines: each found by its name
/// and by its badge, lower-cased.
pub fn origins(written: &str) -> Vec<(String, String)> {
    let written = if written.trim().is_empty() {
        ORIGINS
    } else {
        written
    };
    let mut origins = Vec::new();
    for pair in written.split([',', '\n']) {
        let Some((name, badge)) = pair.split_once('=') else {
            continue;
        };
        let (name, badge) = (name.trim().to_lowercase(), badge.trim());
        if name.is_empty() || badge.is_empty() {
            continue;
        }
        origins.push((badge.to_lowercase(), badge.to_owned()));
        origins.push((name, badge.to_owned()));
    }
    origins
}

/// A relayed message's author apart from its bridge: "[TG] Alice" or
/// "Alice (Telegram)" as "Alice" and the badge "TG". Only the bridges in
/// `origins` count, so "[Mod] Bob" stays as it is.
pub fn bridged<'n>(origins: &[(String, String)], name: &'n str) -> Option<(&'n str, String)> {
    let badge = |inner: &str| {
        let inner = inner.trim().to_lowercase();
        (inner.chars().count() <= 24)
            .then(|| origins.iter().find(|(known, _)| *known == inner))
            .flatten()
            .map(|(_, badge)| badge.clone())
    };
    let trimmed = name.trim();
    if trimmed.starts_with(['[', '(', '<', '{'])
        && let Some(end) = trimmed.find([']', ')', '>', '}'])
        && let Some(badge) = badge(&trimmed[1..end])
    {
        let rest = trimmed[end + 1..].trim();
        if !rest.is_empty() {
            return Some((rest, badge));
        }
    }
    if trimmed.ends_with([']', ')'])
        && let Some(start) = trimmed.rfind(['[', '('])
        && let Some(badge) = badge(&trimmed[start + 1..trimmed.len() - 1])
    {
        let rest = trimmed[..start].trim();
        if !rest.is_empty() {
            return Some((rest, badge));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// A message's text

/// The text Edit Messages Locally gave `message`, if any.
pub fn local_text<'c>(config: &'c Config, message: &ChatMessage) -> Option<&'c str> {
    if !config.local_on || config.local.is_empty() {
        return None;
    }
    config.local.get(&message.item).map(String::as_str)
}

/// What the plug-ins add to a message's body once it's laid out. `local`
/// says its text is Edit Messages Locally's.
pub fn dress(body: &mut Body, config: &Config, local: bool) {
    if config.greentext {
        greentext(body);
    }
    if !config.words.is_empty() {
        highlight_words(body, &config.words, config.word_colour);
    }
    if config.scripts {
        script_badge(body, &config.read);
    }
    if local {
        body.parts
            .push(note(backcord_iced_kit::i18n::tr("Edited only for you")));
        body.jumbo = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(markdown: &str) -> Body {
        crate::markdown::parse(markdown, &[], 0, "m", |_| true)
    }

    #[test]
    fn an_ansi_block_shows_its_colours_only_while_the_plugin_is_on() {
        let typed = "```ansi\n\u{1b}[1;31mred\u{1b}[0m plain \u{1b}[4;34;43mblue\u{1b}[0m\n```";
        let off = parsed(typed);
        assert!(off.parts[0].plain().contains('\u{1b}'), "as written");
        set(Config {
            ansi: true,
            ..Config::default()
        });
        let body = parsed(typed);
        let part = &body.parts[0];
        assert_eq!(part.shape, Shape::Code);
        assert_eq!(part.plain().trim_end(), "red plain blue");
        let red = &part.runs[0];
        assert_eq!(
            (red.text.as_str(), red.color, red.bold),
            ("red", Some(0xdc322f), true)
        );
        assert_eq!(part.runs[1].color, None);
        let blue = part.runs.iter().find(|run| run.text == "blue").unwrap();
        assert_eq!(blue.color, Some(0x268bd2));
        assert_eq!(blue.ground, Some(0x657b83));
        assert!(blue.underline && !blue.bold);
        // Another language's block is left to its own colours.
        let other = parsed("```rust\nlet a = 1;\n```");
        assert!(other.parts[0].runs.iter().all(|run| run.ground.is_none()));
        set(Config::default());
    }

    #[test]
    fn an_escape_that_is_no_colour_stays_without_breaking_the_text() {
        let runs = ansi_runs("a\u{1b}[2Jb\u{1b}c");
        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(text, "a[2Jbc");
        assert_eq!(ansi_runs("").len(), 1);
    }

    #[test]
    fn color_writes_an_ansi_block() {
        assert_eq!(
            coloured("/color red hello there").as_deref(),
            Some("```ansi\n\u{1b}[0;31mhello there\u{1b}[0m\n```")
        );
        assert_eq!(
            coloured("/colour bold Blue hi").as_deref(),
            Some("```ansi\n\u{1b}[1;34mhi\u{1b}[0m\n```")
        );
        assert_eq!(coloured("/color purple hi"), None, "not a colour it knows");
        assert_eq!(coloured("/color red"), None, "nothing to say");
        assert_eq!(coloured("/colorful red hi"), None);
        assert_eq!(coloured("hello /color red hi"), None);
        // What it writes reads back as the colour.
        let runs = ansi_runs(
            coloured("/color green ok")
                .unwrap()
                .trim_start_matches("```ansi\n")
                .trim_end_matches("\n```"),
        );
        assert_eq!(
            (runs[0].text.as_str(), runs[0].color),
            ("ok", Some(0x859900))
        );
    }

    #[test]
    fn greentext_colours_only_the_lines_that_start_with_an_arrow() {
        let mut body = parsed(">be me\nplain line\n>second **bold**\n> a quote");
        greentext(&mut body);
        let green: String = body
            .parts
            .iter()
            .flat_map(|part| &part.runs)
            .filter(|run| run.color == Some(GREEN))
            .map(|run| run.text.as_str())
            .collect();
        assert!(green.contains(">be me"), "{green:?}");
        assert!(
            green.contains(">second ") && green.contains("bold"),
            "{green:?}"
        );
        assert!(
            !green.contains("plain line") && !green.contains("a quote"),
            "{green:?}"
        );
        // An arrow in the middle of a line is no greentext.
        let mut body = parsed("a >b c");
        greentext(&mut body);
        assert!(body.parts[0].runs.iter().all(|run| run.color.is_none()));
    }

    #[test]
    fn chosen_words_are_coloured_as_whole_words_whatever_their_case() {
        let words = vec!["anna".to_owned(), "über cool".to_owned()];
        let mut body = parsed("Anna and ANNA, not annabelle or joanna. Über Cool! `anna`");
        highlight_words(&mut body, &words, 0x112233);
        let marked: Vec<&str> = body.parts[0]
            .runs
            .iter()
            .filter(|run| run.color == Some(0x112233))
            .map(|run| run.text.as_str())
            .collect();
        assert_eq!(marked, ["Anna", "ANNA", "Über Cool"]);
        assert_eq!(
            body.parts[0].plain(),
            "Anna and ANNA, not annabelle or joanna. Über Cool! anna",
            "the text itself is untouched"
        );
    }

    #[test]
    fn a_message_in_a_script_not_read_gets_its_badge() {
        assert_eq!(
            script_of(["Привет, как дела?"].into_iter()),
            Some(Script::Cyrillic)
        );
        assert_eq!(script_of(["hello world"].into_iter()), Some(Script::Latin));
        assert_eq!(
            script_of(["漢字とかな"].into_iter()),
            Some(Script::Japanese)
        );
        assert_eq!(script_of(["漢字漢字"].into_iter()), Some(Script::Chinese));
        assert_eq!(script_of(["ok 👍 12"].into_iter()), None, "too few letters");
        assert_eq!(scripts_read(""), [Script::Latin]);
        assert_eq!(
            scripts_read("latin, Cyrillic"),
            [Script::Latin, Script::Cyrillic]
        );

        let mut body = parsed("Привет, как дела?");
        script_badge(&mut body, &[Script::Latin]);
        assert_eq!(body.parts.len(), 2);
        assert_eq!(body.parts[1].shape, Shape::Subtext);
        assert_eq!(body.parts[1].plain(), "Written in the Cyrillic alphabet");
        let mut body = parsed("Привет, как дела?");
        script_badge(&mut body, &[Script::Latin, Script::Cyrillic]);
        assert_eq!(body.parts.len(), 1, "a script read gets none");
        let mut body = parsed("just some words");
        script_badge(&mut body, &[Script::Latin]);
        assert_eq!(body.parts.len(), 1);
    }

    #[test]
    fn a_bridge_name_comes_apart_from_its_author() {
        let known = origins("");
        assert_eq!(
            bridged(&known, "[TG] Alice"),
            Some(("Alice", "TG".to_owned()))
        );
        assert_eq!(
            bridged(&known, "Alice (Telegram)"),
            Some(("Alice", "TG".to_owned()))
        );
        assert_eq!(
            bridged(&known, "<matrix> Bob B"),
            Some(("Bob B", "MX".to_owned()))
        );
        assert_eq!(bridged(&known, "[Mod] Bob"), None, "not a bridge");
        assert_eq!(bridged(&known, "[TG]"), None, "no name left");
        assert_eq!(bridged(&known, "Alice"), None);
        let own = origins("zulip=ZU");
        assert_eq!(
            bridged(&own, "Carl [zulip]"),
            Some(("Carl", "ZU".to_owned()))
        );
        assert_eq!(
            bridged(&own, "[TG] Alice"),
            None,
            "only the bridges written"
        );
    }

    #[test]
    fn a_quote_fills_its_format() {
        let message = ChatMessage {
            body: "one\ntwo".into(),
            author: "Ann".into(),
            sender: "42".into(),
            timestamp: 1700000000,
            ..ChatMessage::default()
        };
        assert_eq!(quote("", &message, ""), "> one\n> two\n<@42> ");
        assert_eq!(
            quote(
                "{author} said at {time}: \"{text}\" {link}",
                &message,
                "https://x/1"
            ),
            "Ann said at <t:1700000000:f>: \"one\ntwo\" https://x/1"
        );
        // A placeholder the message itself says stays as it's written.
        let message = ChatMessage {
            body: "write {author} and {text}\\n".into(),
            ..message
        };
        assert_eq!(
            quote("{author}: {text}", &message, ""),
            "Ann: write {author} and {text}\\n"
        );
    }
}
