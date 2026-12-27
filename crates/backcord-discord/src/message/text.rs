//! A message's text: custom emoji, tags, timestamps and escapes.

use super::*;

/// A custom emoji a message shows: in its text as `<:name:id>`, or `<a:name:id>`
/// when animated, or as a reaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomEmoji {
    pub name: String,
    pub id: String,
    pub animated: bool,
}

/// The custom emoji in a message's text, each once, in order. One in code
/// is text, as is one after a backslash.
pub fn custom_emoji(content: &str) -> Vec<CustomEmoji> {
    let mut found: Vec<CustomEmoji> = Vec::new();
    read_tags(content, |part| {
        if let Part::Tag(tag) = part
            && let Some((name, id, animated)) = emoji_tag(tag)
            && !found.iter().any(|known| known.id == id)
        {
            found.push(CustomEmoji {
                name: name.to_owned(),
                id: id.to_owned(),
                animated,
            });
        }
        false
    });
    found
}

/// The name and id of the custom emoji `tag` is, without its `<` and `>`,
/// and whether it moves.
pub(super) fn emoji_tag(tag: &str) -> Option<(&str, &str, bool)> {
    let (emoji, animated) = match tag.strip_prefix("a:") {
        Some(emoji) => (emoji, true),
        None => (tag.strip_prefix(':')?, false),
    };
    let (name, id) = emoji.split_once(':')?;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    (!name.is_empty()
        && name.bytes().all(word)
        && !id.is_empty()
        && id.bytes().all(|byte| byte.is_ascii_digit()))
    .then_some((name, id, animated))
}

/// A stretch of a message's text, as [`read_tags`] tells it apart.
pub(super) enum Part<'a> {
    Text(&'a str),
    /// Code with its backticks, whose tags are text.
    Code(&'a str),
    /// What's between a `<` and the next `>`, which may be a tag.
    Tag(&'a str),
}

/// Reads `content` through, in order: its text, its code, and each tag it
/// may have, which `read` says whether it took. One it didn't is text, as is
/// one after a backslash.
pub(super) fn read_tags<'a>(content: &'a str, mut read: impl FnMut(Part<'a>) -> bool) {
    // Where the text not read yet starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = content[at..].find(['<', '`', '\\']) {
        at += found;
        let rest = &content[at..];
        match rest.as_bytes()[0] {
            b'\\' => {
                at += 1 + usize::from(rest[1..].starts_with(|c: char| c.is_ascii_punctuation()));
            }
            b'`' => {
                read(Part::Text(&content[from..at]));
                let end = at + code_length(rest);
                read(Part::Code(&content[at..end]));
                (from, at) = (end, end);
            }
            _ => {
                let Some(end) = rest.find('>') else {
                    at += 1;
                    continue;
                };
                read(Part::Text(&content[from..at]));
                if read(Part::Tag(&rest[1..end])) {
                    from = at + end + 1;
                    at = from;
                } else {
                    from = at;
                    at += 1;
                }
            }
        }
    }
    read(Part::Text(&content[from..]));
}

/// How long the code at the start of `text`, a backtick, is: a fenced block,
/// or inline code, which as many backticks close, or else the most there are
/// of fewer, as Discord's client reads it (the core's `blocks::past_code`,
/// which this crate can't use); its backticks when they open none.
fn code_length(text: &str) -> usize {
    let ticks = |text: &str| text.bytes().take_while(|&byte| byte == b'`').count();
    let run = ticks(text);
    if run >= 3 {
        let inner = text[3..].trim_start_matches('\n');
        let first = inner.chars().next().map_or(0, char::len_utf8);
        if let Some(close) = inner[first..].find("```") {
            return text.len() - inner.len() + first + close + 3;
        }
    }
    let (mut most, mut end) = (0, run);
    let mut from = run;
    while let Some(found) = text[from..].find('`') {
        let close = from + found;
        let length = ticks(&text[close..]);
        if length <= run && length > most {
            (most, end) = (length, close + length);
            if length == run {
                break;
            }
        }
        from = close + length;
    }
    end
}

/// `content` with each spoiler replaced as the core's `spoiler::hide` does,
/// which this crate can't use: before a text is cut, as one whose closing
/// `||` was cut off would show. One in code, or after a backslash, is text.
pub(crate) fn hide_spoilers(content: &str) -> String {
    let mut shown = String::with_capacity(content.len());
    // Where the text not taken yet starts.
    let mut from = 0;
    let mut at = 0;
    while let Some(found) = content[at..].find(['|', '`', '\\']) {
        at += found;
        let rest = &content[at..];
        match rest.as_bytes()[0] {
            b'\\' => at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            b'`' => at += code_length(rest),
            _ if rest.starts_with("||") => {
                let first = rest[2..].chars().next().map_or(0, char::len_utf8);
                let Some(length) = rest[2 + first..].find("||") else {
                    break;
                };
                shown.push_str(&content[from..at]);
                shown.push_str("(spoiler)");
                at += 2 + first + length + 2;
                from = at;
            }
            _ => at += 1,
        }
    }
    shown.push_str(&content[from..]);
    shown
}

/// Whether two emoji in the API's form are one: a custom one, `name:id`, by
/// its id, whatever its name is now.
pub fn same_emoji(one: &str, other: &str) -> bool {
    match (one.split_once(':'), other.split_once(':')) {
        (Some((_, one)), Some((_, other))) => one == other,
        (None, None) => one == other,
        _ => false,
    }
}

/// A reaction's emoji object as BACKCORD's key and the API's form.
pub fn emoji(emoji: &Value) -> Option<(String, String)> {
    let name = emoji["name"].as_str()?;
    Some(match emoji["id"].as_str() {
        Some(id) => (format!(":{name}:"), format!("{name}:{id}")),
        None => (name.to_owned(), name.to_owned()),
    })
}

/// A reaction's `burst_colors`: hex strings such as `#f0ca59`.
pub fn colors(colors: &Value) -> Vec<String> {
    colors
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|color| color.as_str().map(str::to_owned))
        .collect()
}

/// Pushes text outside tags onto `rendered`, telling `rendered_tag` of each
/// `@everyone` and `@here` in it that no backslash escapes.
pub(super) fn push_text(
    rendered: &mut String,
    text: &str,
    rendered_tag: &mut impl FnMut(&str, usize, &str),
) {
    for (at, _) in text.match_indices('@') {
        let escaped = text[..at]
            .bytes()
            .rev()
            .take_while(|&byte| byte == b'\\')
            .count()
            % 2
            == 1;
        let group = ["@everyone", "@here"]
            .into_iter()
            .find(|group| text[at..].starts_with(group));
        if let Some(group) = group
            && !escaped
        {
            rendered_tag(group, rendered.len() + at, group);
        }
    }
    rendered.push_str(text);
}

/// Someone or something a message mentions, as [`Names::render_mentions`]
/// finds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// The text the message shows for them, such as `@Ann`.
    pub text: String,
    pub target: MentionTarget,
    /// Where the text starts in the rendered message, a byte offset each
    /// time it mentions them.
    pub at: Vec<usize>,
}

/// Who a [`Mention`] is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionTarget {
    /// A user, by id.
    User(String),
    /// A role, by id.
    Role(String),
    /// A channel of the server the message is in, by id.
    Channel(String),
    /// `@everyone` or `@here`.
    Everyone,
    /// A `<t:SECONDS:STYLE>` timestamp, its style `f` when it names none.
    Time { seconds: i64, style: char },
    /// An app's slash command, `</name:id>`, as `name:id`, its name with
    /// any subcommand, such as `role add:77`.
    Command(String),
    /// Any other tag shown as text, whole, such as `<id:customize>`, or a
    /// channel's or role's the server doesn't have: an edit writes it back.
    Tag(String),
}

/// What in a name would open or close a style, code, a spoiler or a link.
pub(super) const NAME_MARKS: [char; 8] = ['\\', '*', '_', '~', '`', '|', '[', ']'];

/// A name with those of [`NAME_MARKS`] in it escaped by backslashes.
pub(super) fn escape_marks(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len() + 8);
    for character in name.chars() {
        if NAME_MARKS.contains(&character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `text` with Markdown's punctuation escaped by backslashes.
pub(super) fn escape_markdown(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        if character.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `text` with each `<t:SECONDS>` or `<t:SECONDS:STYLE>` written as the
/// time it names, as [`Names::render`] writes them in messages; for text
/// that isn't rendered otherwise, such as a bio being written.
pub fn render_timestamps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<t:") {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 3..];
        let parsed = tag
            .find('>')
            .and_then(|end| Some((timestamp_tag(&tag[..end])?, end)));
        match parsed {
            Some((time, end)) => {
                out.push_str(&time);
                rest = &tag[end + 1..];
            }
            None => {
                out.push_str("<t:");
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A timestamp tag's inside, `SECONDS` or `SECONDS:STYLE`, as the time it
/// names; none for anything else, which Discord's client shows as written:
/// another style, or a time it can't place.
pub(super) fn timestamp_tag(tag: &str) -> Option<String> {
    let mut parts = tag.split(':');
    let seconds = parts.next()?;
    let digits = seconds.strip_prefix('-').unwrap_or(seconds);
    if digits.is_empty() || digits.len() > 17 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds = seconds.parse::<i64>().ok()?;
    chrono::DateTime::from_timestamp(seconds, 0)?;
    let style = parts.next();
    if style
        .is_some_and(|style| !matches!(style, "t" | "T" | "d" | "D" | "f" | "F" | "s" | "S" | "R"))
    {
        return None;
    }
    parts.next().is_none().then(|| timestamp(seconds, style))
}

/// How `<t:…>` timestamps write times and dates, as the app's settings
/// say: on a 12-hour clock or not, and a date's short and long forms, as
/// chrono formats such as `%d/%m/%Y` and `%-d %B %Y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimestampFormat {
    pub twelve_hour: bool,
    pub short_date: &'static str,
    pub long_date: &'static str,
}

impl TimestampFormat {
    /// Until the app says otherwise: day first, on a 24-hour clock.
    const DEFAULT: Self = Self {
        twelve_hour: false,
        short_date: "%d/%m/%Y",
        long_date: "%-d %B %Y",
    };
}

static TIMESTAMP_FORMAT: std::sync::RwLock<TimestampFormat> =
    std::sync::RwLock::new(TimestampFormat::DEFAULT);

/// Writes `<t:…>` timestamps in `format` from now on; the UI sets it at
/// start and when the clock or date format setting changes.
pub fn set_timestamp_format(format: TimestampFormat) {
    *TIMESTAMP_FORMAT
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = format;
}

/// A `<t:SECONDS:STYLE>` timestamp in the local time zone, as Discord's
/// client shows each style, here with dates day first on a 24-hour clock:
/// `t` 14:05, `T` 14:05:09, `d` 06/10/2026, `D` 6 October 2026, `f` (and no
/// style) 6 October 2026 14:05, `F` Tuesday, 6 October 2026 14:05, `s`
/// 06/10/2026 14:05, `S` 06/10/2026 14:05:09, `R` 3 hours ago. A
/// message's text renders once, but the window writes its timestamps again
/// as it lays the text out, and its `R` ones each minute.
pub fn timestamp(seconds: i64, style: Option<&str>) -> String {
    let format = *TIMESTAMP_FORMAT
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = chrono::Local::now().timestamp();
    if let Some(words) = language_words() {
        return timestamp_worded(seconds, style, now, format, words);
    }
    let italian = ITALIAN_DATES.load(std::sync::atomic::Ordering::Relaxed);
    timestamp_in(seconds, style, now, format, italian)
}

/// How a language with a table of its own, the window's, says what's
/// written here: `fixed` for a label, `made` for a text with a date or a
/// count in it.
#[derive(Clone, Copy)]
pub struct LanguageWords {
    pub fixed: fn(&'static str) -> &'static str,
    pub made: fn(&str) -> String,
    /// Between the day of the week and the date: ", " or " ".
    pub after_weekday: &'static str,
}

static LANGUAGE_WORDS: std::sync::RwLock<Option<LanguageWords>> = std::sync::RwLock::new(None);

/// Dates and unknown names in `words`' language from now on; none leaves
/// them in English, or in the Italian [`set_italian_dates`] asks for.
pub fn set_language_words(words: Option<LanguageWords>) {
    *LANGUAGE_WORDS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = words;
}

fn language_words() -> Option<LanguageWords> {
    *LANGUAGE_WORDS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// [`timestamp_in`], its English said again by `words`: the table has a
/// line for each month, day and length of time.
fn timestamp_worded(
    seconds: i64,
    style: Option<&str>,
    now: i64,
    format: TimestampFormat,
    words: LanguageWords,
) -> String {
    if style != Some("F") {
        return (words.made)(&timestamp_in(seconds, style, now, format, false));
    }
    let weekday = (words.made)(&local(seconds).format("%A").to_string()).to_lowercase();
    let date = (words.made)(&timestamp_in(seconds, Some("f"), now, format, false));
    format!("{weekday}{}{date}", words.after_weekday)
}

/// Dates written in Italian, as Discord's client writes them in its
/// Italian: `lunedì 14 dicembre 2026 19:08`.
static ITALIAN_DATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Writes the days' and months' names in Italian from now on, or in
/// English; the UI sets it with its language.
pub fn set_italian_dates(on: bool) {
    ITALIAN_DATES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `english`, or Discord's own `italian` while dates are in Italian, or
/// what the window's language has for it.
pub(super) fn in_language(english: &'static str, italian: &'static str) -> &'static str {
    if let Some(words) = language_words() {
        (words.fixed)(english)
    } else if ITALIAN_DATES.load(std::sync::atomic::Ordering::Relaxed) {
        italian
    } else {
        english
    }
}

#[cfg(test)]
fn timestamp_at(seconds: i64, style: Option<&str>, now: i64, format: TimestampFormat) -> String {
    timestamp_in(seconds, style, now, format, false)
}

/// `pattern` with its days' and months' names written in Italian, for
/// chrono, which knows only English's.
fn in_italian(pattern: &str, at: &chrono::DateTime<chrono::Local>) -> String {
    use chrono::Datelike;
    const DAYS: [&str; 7] = [
        "lunedì",
        "martedì",
        "mercoledì",
        "giovedì",
        "venerdì",
        "sabato",
        "domenica",
    ];
    const MONTHS: [&str; 12] = [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ];
    let day = DAYS[at.weekday().num_days_from_monday() as usize];
    let month = MONTHS[at.month0() as usize];
    pattern
        .replace("%A", day)
        .replace("%a", &day[..3])
        .replace("%B", month)
        .replace("%b", &month[..3])
}

fn timestamp_in(
    seconds: i64,
    style: Option<&str>,
    now: i64,
    format: TimestampFormat,
    italian: bool,
) -> String {
    let at = local(seconds);
    // Discord's client writes them in moment's LT, LTS, L, LL, LLL and
    // LLLL, in the user's locale.
    let (time, time_seconds) = if format.twelve_hour {
        ("%-I:%M %p", "%-I:%M:%S %p")
    } else {
        ("%H:%M", "%H:%M:%S")
    };
    let TimestampFormat {
        short_date,
        long_date,
        ..
    } = format;
    let pattern = match style {
        Some("t") => time.to_owned(),
        Some("T") => time_seconds.to_owned(),
        Some("d") => short_date.to_owned(),
        Some("D") => long_date.to_owned(),
        // Italian has no comma after the day: `lunedì 14 dicembre`.
        Some("F") if italian => format!("%A {long_date} {time}"),
        Some("F") => format!("%A, {long_date} {time}"),
        Some("s") => format!("{short_date} {time}"),
        Some("S") => format!("{short_date} {time_seconds}"),
        Some("R") => return relative(seconds - now, italian),
        _ => format!("{long_date} {time}"),
    };
    let pattern = if italian {
        in_italian(&pattern, &at)
    } else {
        pattern
    };
    at.format(&pattern).to_string()
}

/// ImageLink: a message of nothing but a picture's link keeps its link
/// over the picture, rather than Discord's client's leaving it out.
static KEEP_IMAGE_LINKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_keep_image_links(on: bool) {
    KEEP_IMAGE_LINKS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn keep_image_links() -> bool {
    KEEP_IMAGE_LINKS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Don't Round My Timestamps: relative times count whole units, rounded
/// down, rather than Discord's rounding.
static FLOOR_RELATIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_floor_relative(on: bool) {
    FLOOR_RELATIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `seconds` from now in Discord's words: `in 5 minutes`, `2 days ago`.
/// Discord's client asks moment's `fromNow` with its thresholds for seconds
/// and minutes moved up, so minutes count to 59 and seconds don't show:
/// each unit is rounded, and the next one starts where that rounds to its
/// threshold. In Italian: `tra 5 minuti`, `2 giorni fa`.
fn relative(seconds: i64, italian: bool) -> String {
    let span = seconds.unsigned_abs() as f64;
    let days = span / 86_400.0;
    // moment's lengths of a month and a year, in days.
    let floor = FLOOR_RELATIVE.load(std::sync::atomic::Ordering::Relaxed);
    let rounded = |units: f64| {
        if floor {
            units.floor() as u64
        } else {
            units.round() as u64
        }
    };
    let (minutes, hours, whole_days) =
        (rounded(span / 60.0), rounded(span / 3600.0), rounded(days));
    let (months, years) = (rounded(days / 30.436_875), rounded(days / 365.242_5));
    let one =
        |english: &str, in_italian: &str| if italian { in_italian } else { english }.to_owned();
    let many = |count: u64, english: &str, in_italian: &str| {
        format!("{count} {}", if italian { in_italian } else { english })
    };
    let words = if rounded(span) < 60 {
        one("a few seconds", "alcuni secondi")
    } else if minutes <= 1 {
        one("a minute", "un minuto")
    } else if minutes < 60 {
        many(minutes, "minutes", "minuti")
    } else if hours <= 1 {
        one("an hour", "un'ora")
    } else if hours < 22 {
        many(hours, "hours", "ore")
    } else if whole_days <= 1 {
        one("a day", "un giorno")
    } else if whole_days < 26 {
        many(whole_days, "days", "giorni")
    } else if months <= 1 {
        one("a month", "un mese")
    } else if months < 11 {
        many(months, "months", "mesi")
    } else if years <= 1 {
        one("a year", "un anno")
    } else {
        many(years, "years", "anni")
    };
    match (seconds >= 0, italian) {
        (true, false) => format!("in {words}"),
        (false, false) => format!("{words} ago"),
        (true, true) => format!("tra {words}"),
        (false, true) => format!("{words} fa"),
    }
}

/// A day in Unix milliseconds as profiles show it, in the local time zone: `6 Oct 2026`.
pub fn date(ms: u64) -> String {
    local(i64::try_from(ms / 1000).unwrap_or(i64::MAX))
        .format("%-d %b %Y")
        .to_string()
}

fn local(seconds: i64) -> chrono::DateTime<chrono::Local> {
    chrono::DateTime::from_timestamp(seconds, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_iso_times() {
        assert_eq!(iso_ms("2026-10-06T14:05:00+00:00"), Some(1_791_295_500_000));
        assert_eq!(iso_ms("2026-10-06T14:05:00.25Z"), Some(1_791_295_500_250));
        assert_eq!(
            iso_ms("2026-10-06T16:05:00.000000+02:00"),
            Some(1_791_295_500_000)
        );
        assert_eq!(iso_ms("soon"), None);
        assert_eq!(
            snowflake_ms(&snowflake_at(1_791_295_500_000).to_string()),
            1_791_295_500_000
        );
    }

    #[test]
    fn spoilers_are_hidden_as_the_core_does() {
        for (content, shown) in [
            ("So: ||é it was|| wow ||x||", "So: (spoiler) wow (spoiler)"),
            ("`||a||` ||b||", "`||a||` (spoiler)"),
            (r"\||not|| one", r"\||not|| one"),
            ("a || b", "a || b"),
            ("a |||| b", "a |||| b"),
            ("|||é||", "(spoiler)"),
        ] {
            assert_eq!(hide_spoilers(content), shown, "{content}");
        }
    }

    #[test]
    fn renders_mentions_emoji_and_times() {
        let mut names = Names::default();
        names.learn_message(
            Some("10"),
            &json!({
                "author": {"id": "1", "username": "me"},
                "mentions": [{"id": "2", "username": "ann", "global_name": "Ann", "member": {"nick": "Annie"}}],
            }),
        );
        let server = Server {
            id: "10".into(),
            role_names: HashMap::from([("30".into(), "Mods".into())]).into(),
            text_channels: vec![ready::Channel {
                id: "11".into(),
                name: "general".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            names.render(
                Some(&server),
                "<@2> <@!1> <@&30> in <#11> <:pog:5> <a:dance:6> <t:1791295500:t> <@9> a < b"
            ),
            format!(
                "@Annie @me @Mods in #general :pog: :dance: {} <@9> a < b",
                local(1_791_295_500).format("%H:%M")
            )
        );
        // Commands, the server's pages and a game's profile, as Discord's
        // reference writes them; anything else stays as typed.
        assert_eq!(
            names.render(
                Some(&server),
                "</airhorn:816437322781949972> </foo group bar:12> <id:customize> <id:browse> <id:guide> <id:linked-roles:5> <@$14> <id:nope> </x:y>"
            ),
            "/airhorn /foo group bar Channels & Roles Browse Channels Server Guide Linked Roles @game <id:nope> </x:y>"
        );
        assert_eq!(
            custom_emoji("<:pog:5> <a:dance:6> <:pog:5> <@2> <:bad:x> `<:x:>`"),
            [
                CustomEmoji {
                    name: "pog".into(),
                    id: "5".into(),
                    animated: false
                },
                CustomEmoji {
                    name: "dance".into(),
                    id: "6".into(),
                    animated: true
                },
            ]
        );
        // Code shows its tags, as does one after a backslash, and no
        // @everyone in it is a mention. A stray backtick is no code.
        for text in [
            "`<@2> @everyone <:pog:5>`",
            "```\n<@2> @here\n```",
            "`` a`<@2> ``",
            "\\<@2> \\<:pog:5>",
        ] {
            assert_eq!(
                names.render_mentions(Some(&server), text),
                (text.to_owned(), vec![])
            );
            assert_eq!(custom_emoji(text), []);
        }
        assert_eq!(names.render(Some(&server), "it`s <@2>"), "it`s @Annie");
        // Two emoji of one name are told apart.
        assert_eq!(
            names.render(None, "<:pog:5><:pog:7> <:pog:5><a:hi:8><:pog:7>"),
            ":pog::pog~1: :pog::hi::pog~1:"
        );
        // So they are from those of the message's other texts.
        let known = ["5", "7"].map(|id| ("pog".to_owned(), id.to_owned()));
        assert_eq!(
            names
                .render_mentions_among(None, "<:pog:7> <:pog:9>", &known)
                .0,
            ":pog~1: :pog~2:"
        );
        assert!(names.knows_member("10", "2") && !names.knows_member("10", "1"));
        // Those with no name yet, to ask for: no role, game, or one in code.
        assert_eq!(
            names.unnamed("10", "<@9> <@2> <@!8> `<@7>` \\<@6> <@&5> <@$4> <@x> <@>"),
            [9, 8]
        );
        // A sound's tag, `<sound:GUILD:SOUND>`, shows as the text it is.
        assert_eq!(
            names.render_mentions(None, "hi <sound:0:77>"),
            ("hi <sound:0:77>".to_owned(), vec![])
        );
        let mention = |text: &str, target, at: &[usize]| Mention {
            text: text.into(),
            target,
            at: at.to_vec(),
        };
        assert_eq!(
            names.render_mentions(Some(&server), "<@2> and <@!2>, <@&30>, <#11> <@x"),
            (
                "@Annie and @Annie, @Mods, #general <@x".to_owned(),
                vec![
                    mention("@Annie", MentionTarget::User("2".into()), &[0, 11]),
                    mention("@Mods", MentionTarget::Role("30".into()), &[19]),
                    mention("#general", MentionTarget::Channel("11".into()), &[26])
                ]
            )
        );
        // A game's profile shows as `@game` and is no user's mention, and
        // neither it nor one of the server's pages loses its tag.
        let tag = |tag: &str| MentionTarget::Tag(tag.into());
        assert_eq!(
            names.render_mentions(Some(&server), "<@$1234> <id:guide>"),
            (
                "@game Server Guide".to_owned(),
                vec![
                    mention("@game", tag("<@$1234>"), &[0]),
                    mention("Server Guide", tag("<id:guide>"), &[6]),
                ]
            )
        );
        // A channel or role the server doesn't list keeps its tag alone.
        assert_eq!(
            names.render_mentions(Some(&server), "<#99> <@&98>"),
            (
                "#unknown @unknown-role".to_owned(),
                vec![
                    mention("#unknown", tag("<#99>"), &[0]),
                    mention("@unknown-role", tag("<@&98>"), &[9]),
                ]
            )
        );
        assert_eq!(
            names.render_mentions(None, "<#11>"),
            (
                "#unknown".to_owned(),
                vec![mention("#unknown", tag("<#11>"), &[0])]
            )
        );
        assert_eq!(
            names.render_mentions(
                Some(&server),
                "@here <@2>@everyone x@everyones \\@here @heresy"
            ),
            (
                "@here @Annie@everyone x@everyones \\@here @heresy".to_owned(),
                vec![
                    mention("@here", MentionTarget::Everyone, &[0, 41]),
                    mention("@Annie", MentionTarget::User("2".into()), &[6]),
                    mention("@everyone", MentionTarget::Everyone, &[12, 23]),
                ]
            )
        );
        // A timestamp and an app's command are mentions too, which the
        // window draws on a pill: the time with its full date over it, the
        // command written in the composer when clicked.
        let (rendered, found) =
            names.render_mentions(None, "<t:1791295500:R> then </role add:77> <t:1791295500>");
        assert_eq!(
            found.iter().map(|found| &found.target).collect::<Vec<_>>(),
            [
                &MentionTarget::Time {
                    seconds: 1_791_295_500,
                    style: 'R'
                },
                &MentionTarget::Command("role add:77".into()),
                &MentionTarget::Time {
                    seconds: 1_791_295_500,
                    style: 'f'
                },
            ]
        );
        assert_eq!(
            &rendered[found[1].at[0]..],
            "/role add ".to_owned() + &found[2].text
        );
        names.learn_member("10", &json!({"user_id": "2", "roles": ["30"]}));
        names.learn_member("10", &json!({"user_id": "3", "roles": ["31"]}));
        assert_eq!(names.members_with_role("10", "30"), ["2"]);
    }

    #[test]
    fn an_italian_date_names_its_day_and_month_in_italian() {
        // Monday 14 December 2026, at noon UTC: the same day in any zone
        // but the furthest.
        let at = 1_797_249_600;
        let day = local(at);
        let shown = timestamp_in(at, Some("F"), at, TimestampFormat::DEFAULT, true);
        let names = shown.split_whitespace().take(3).collect::<Vec<_>>();
        if day.format("%-d").to_string() == "14" {
            assert_eq!(names, ["lunedì", "14", "dicembre"], "{shown}");
        }
        assert!(!shown.contains(','), "no comma after the day: {shown}");
        assert!(
            timestamp_in(at, Some("D"), at, TimestampFormat::DEFAULT, true)
                .ends_with("dicembre 2026")
                || day.format("%-d").to_string() != "14"
        );
        assert!(
            timestamp_at(at, Some("F"), at, TimestampFormat::DEFAULT)
                .starts_with(&day.format("%A,").to_string())
        );
    }

    /// Another language's dates are the English ones, said by its table: the
    /// day of the week apart, as it's joined in its own way.
    #[test]
    fn another_languages_date_is_said_by_its_words() {
        let words = LanguageWords {
            fixed: |label| label,
            made: |text| format!("<{text}>"),
            after_weekday: " ",
        };
        let at = 1_797_249_600;
        let worded =
            |style, at| timestamp_worded(at, style, 1_797_249_600, TimestampFormat::DEFAULT, words);
        let day = local(at);
        assert_eq!(
            worded(Some("F"), at),
            format!(
                "<{}> <{}>",
                day.format("%A").to_string().to_lowercase(),
                day.format("%-d %B %Y %H:%M")
            )
        );
        assert_eq!(worded(Some("R"), at - 300), "<5 minutes ago>");
    }

    #[test]
    fn timestamps_in_plain_text_become_times() {
        let at = 1_791_295_500;
        let time = timestamp(at, Some("t"));
        assert_eq!(
            render_timestamps(&format!("My 12AM is your <t:{at}:t>!")),
            format!("My 12AM is your {time}!")
        );
        assert_eq!(render_timestamps("<t:nope> and <t:1"), "<t:nope> and <t:1");
        // As Discord's client leaves them: another style, a time past 17
        // digits, or one it can't place.
        for tag in [
            "<t:1:x>",
            "<t:1:R:x>",
            "<t:123456789012345678>",
            "<t:99999999999999999>",
            "<t:+1>",
        ] {
            assert_eq!(render_timestamps(tag), tag);
        }
        assert_ne!(render_timestamps("<t:-86400:d>"), "<t:-86400:d>");
    }

    #[test]
    fn timestamps_show_their_style() {
        let at = 1_791_295_500;
        let local = local(at);
        let day_first = TimestampFormat::DEFAULT;
        let month_first = TimestampFormat {
            twelve_hour: true,
            short_date: "%m/%d/%Y",
            long_date: "%B %-d, %Y",
        };
        let shown = |style, format| timestamp_at(at, style, at, format);
        let written = |pattern: &str| local.format(pattern).to_string();
        assert_eq!(shown(Some("t"), day_first), written("%H:%M"));
        assert_eq!(shown(Some("T"), day_first), written("%H:%M:%S"));
        assert_eq!(shown(Some("d"), day_first), written("%d/%m/%Y"));
        assert_eq!(shown(Some("D"), day_first), written("%-d %B %Y"));
        assert_eq!(shown(Some("f"), day_first), written("%-d %B %Y %H:%M"));
        assert_eq!(shown(None, day_first), shown(Some("f"), day_first));
        assert_eq!(shown(Some("F"), day_first), written("%A, %-d %B %Y %H:%M"));
        assert_eq!(shown(Some("s"), day_first), written("%d/%m/%Y %H:%M"));
        assert_eq!(shown(Some("S"), day_first), written("%d/%m/%Y %H:%M:%S"));
        // As en-US writes them: month first, on a 12-hour clock.
        assert_eq!(shown(Some("t"), month_first), written("%-I:%M %p"));
        assert_eq!(shown(Some("T"), month_first), written("%-I:%M:%S %p"));
        assert_eq!(shown(Some("d"), month_first), written("%m/%d/%Y"));
        assert_eq!(shown(Some("D"), month_first), written("%B %-d, %Y"));
        assert_eq!(
            shown(Some("f"), month_first),
            written("%B %-d, %Y %-I:%M %p")
        );
        assert_eq!(
            shown(Some("F"), month_first),
            written("%A, %B %-d, %Y %-I:%M %p")
        );
        assert_eq!(shown(Some("s"), month_first), written("%m/%d/%Y %-I:%M %p"));
    }

    #[test]
    fn relative_timestamps_use_discords_thresholds() {
        let at = 1_791_295_500;
        let ago =
            |seconds: i64| timestamp_at(at, Some("R"), at + seconds, TimestampFormat::DEFAULT);
        let (minute, hour, day) = (60, 3600, 86_400);
        assert_eq!(ago(10), "a few seconds ago");
        assert_eq!(ago(55), "a few seconds ago", "under a minute");
        assert_eq!(ago(-60), "in a minute");
        assert_eq!(ago(89), "a minute ago");
        assert_eq!(ago(5 * minute), "5 minutes ago");
        assert_eq!(ago(50 * minute), "50 minutes ago", "minutes count to 59");
        assert_eq!(ago(59 * minute), "59 minutes ago");
        assert_eq!(ago(60 * minute), "an hour ago");
        assert_eq!(ago(-3 * hour), "in 3 hours");
        assert_eq!(ago(21 * hour), "21 hours ago");
        assert_eq!(ago(22 * hour), "a day ago");
        assert_eq!(ago(10 * day), "10 days ago");
        assert_eq!(ago(25 * day), "25 days ago");
        assert_eq!(ago(26 * day), "a month ago");
        assert_eq!(ago(-90 * day), "in 3 months");
        assert_eq!(ago(320 * day), "a year ago");
        assert_eq!(ago(3 * 365 * day), "3 years ago");
        let fa = |seconds: i64| {
            timestamp_in(at, Some("R"), at + seconds, TimestampFormat::DEFAULT, true)
        };
        assert_eq!(fa(10), "alcuni secondi fa");
        assert_eq!(fa(-5 * minute), "tra 5 minuti");
        assert_eq!(fa(hour), "un'ora fa");
        assert_eq!(fa(10 * day), "10 giorni fa");
    }

    #[test]
    fn replies_preserve_static_and_animated_custom_emoji_markup() {
        let message = parse(&json!({
            "id": "1300000000000000010",
            "channel_id": "11",
            "type": 19,
            "content": "replying",
            "author": {"id": "1", "username": "me"},
            "referenced_message": {
                "id": "1300000000000000001",
                "author": {"id": "2", "username": "desu"},
                "content": "<:AMkiss:123> and <a:party:7>",
            },
        }))
        .unwrap();
        let Some(Reply::Message { content, .. }) = message.reply else {
            panic!("expected reply message");
        };
        assert_eq!(content, "<:AMkiss:123> and <a:party:7>");
        assert_eq!(
            custom_emoji(&content),
            [
                CustomEmoji {
                    name: "AMkiss".into(),
                    id: "123".into(),
                    animated: false,
                },
                CustomEmoji {
                    name: "party".into(),
                    id: "7".into(),
                    animated: true,
                },
            ]
        );
        let original = Message {
            id: "42".into(),
            author_id: "2".into(),
            author: "desu".into(),
            content,
            ..Default::default()
        };
        assert!(matches!(
            Reply::quoting(&original),
            Reply::Message { content, .. } if content == "<:AMkiss:123> and <a:party:7>"
        ));
    }
}
