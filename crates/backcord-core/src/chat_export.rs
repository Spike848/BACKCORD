//! Export Chat: a Discord channel's, DM's or group's history saved to a
//! file, as readable text, a simple web page or Discord's own JSON. The
//! window asks for the format, how much and where; the backend
//! (`discord_text/export.rs`) fetches the messages a page at a time into a
//! [`Spool`], which writes the file. See "Export Chat" in
//! docs/discord/messages.md.

use std::path::PathBuf;

use chrono::{Local, NaiveDate, TimeZone};

/// What the file holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    /// One line a message, `[dd/mm/yyyy hh:mm] Author: text`, its files
    /// under it.
    #[default]
    Text,
    /// A web page with a simple style, pictures as links.
    Html,
    /// Discord's message objects, oldest first.
    Json,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [Self::Text, Self::Html, Self::Json];

    /// The file's extension, without its dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Html => "html",
            Self::Json => "json",
        }
    }
}

/// How much of the history goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportRange {
    All,
    /// The newest this many.
    Last(u32),
    /// From this time on, in Unix milliseconds.
    Since(u64),
}

/// An export the backend carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExport {
    /// The channel's, DM's or group's room id.
    pub room: String,
    /// What the file's title says: the channel's or the DM's name.
    pub title: String,
    pub format: ExportFormat,
    pub range: ExportRange,
    /// Its files and pictures, as links.
    pub attachments: bool,
    /// Its files and pictures downloaded too, into [`files_folder`].
    pub save_files: bool,
    /// Where the file goes.
    pub path: PathBuf,
}

/// How an export ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportEnd {
    /// The file was written here.
    Saved(PathBuf),
    /// It was stopped, and wrote nothing.
    Stopped,
    /// It failed, and why.
    Failed(String),
}

/// The file's suggested name: the place's name, then the day, as
/// `general-2026-11-25.txt`, without what file systems refuse in one.
pub fn file_name(title: &str, format: ExportFormat, today: NaiveDate) -> String {
    let name = crate::saved_files::safe_name(title.trim().trim_start_matches('#'), "chat");
    format!("{name}-{}.{}", today.format("%Y-%m-%d"), format.extension())
}

/// A day typed as `dd/mm/yyyy`, `dd-mm-yyyy`, `dd.mm.yyyy` or
/// `yyyy-mm-dd`.
pub fn parse_day(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    ["%d/%m/%Y", "%d-%m-%Y", "%d.%m.%Y", "%Y-%m-%d"]
        .iter()
        .find_map(|format| NaiveDate::parse_from_str(text, format).ok())
}

/// The start of a day in the local time zone, in Unix milliseconds.
pub fn day_start_ms(day: NaiveDate) -> u64 {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    let at = Local.from_local_datetime(&midnight).earliest().map_or_else(
        || midnight.and_utc().timestamp_millis(),
        |at| at.timestamp_millis(),
    );
    u64::try_from(at).unwrap_or_default()
}

/// Where an export to `path` downloads the chat's files and pictures: a
/// folder beside it, named as the file with `_files` after.
pub fn files_folder(path: &std::path::Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map_or_else(|| "chat".into(), |stem| stem.to_string_lossy().into_owned());
    path.with_file_name(format!("{stem}_files"))
}

/// A downloaded file's name: the message's id first, so files of the same
/// name stay apart and come in the chat's order, then its own name made
/// safe for any system.
pub fn saved_name(message: &str, name: &str) -> String {
    let name = crate::saved_files::safe_name(name, "file");
    // Long names are cut, by characters, for Windows' path limit.
    let name: String = name
        .chars()
        .rev()
        .take(120)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{message}-{name}")
}

/// The files and pictures of Discord's message objects, oldest first, as
/// the names to save them under and their addresses: attached files,
/// stickers, embeds' large pictures and the components' media. Files of one
/// message with the same name, as pasted pictures all are `image.png`, get
/// names apart, the same ones each time the chat is exported.
#[cfg(feature = "discord")]
#[derive(Default)]
struct Media {
    found: Vec<(String, String)>,
    seen: std::collections::HashSet<String>,
    names: std::collections::HashSet<String>,
}

#[cfg(feature = "discord")]
impl Media {
    fn add(&mut self, value: &serde_json::Value) {
        use backcord_discord::message::{self, Shown};
        let Some(parsed) = message::parse(value) else {
            return;
        };
        for file in &parsed.attachments {
            if !matches!(
                file.shown,
                Shown::Message | Shown::Sticker | Shown::Embed(_) | Shown::Component(_)
            ) {
                continue;
            }
            let url = file.url.to_string();
            if url.is_empty() || !self.seen.insert(url.clone()) {
                continue;
            }
            let mut name = saved_name(&parsed.id, &file.name);
            let mut count = 1;
            // In lower case: Windows takes `A.png` and `a.png` for one file.
            while !self.names.insert(name.to_lowercase()) {
                count += 1;
                name = saved_name(&format!("{}-{count}", parsed.id), &file.name);
            }
            self.found.push((name, url));
        }
    }
}

/// The folder files are saved to: the system's Downloads, else the home
/// folder.
pub fn downloads() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().to_owned(), ToOwned::to_owned),
    )
}

/// An export's messages as they come, newest first, kept in a temporary
/// file, which the system deletes with this: a long history would take
/// gigabytes of memory. The export is written from it, oldest first.
#[cfg(feature = "discord")]
pub struct Spool {
    file: std::fs::File,
    /// Where each page starts in the file, and its length.
    pages: Vec<(u64, usize)>,
    end: u64,
    count: usize,
    /// The names of the people the messages mention or are by, by user id,
    /// as the newest message says them; and, once [`Self::know`] has them,
    /// its server's channels' and roles', by `#id` and `&id`.
    names: std::collections::HashMap<String, String>,
}

#[cfg(feature = "discord")]
impl Spool {
    /// One in `folder`, where the export goes: its disk has to have room.
    pub fn new(folder: &std::path::Path) -> std::io::Result<Self> {
        Ok(Self {
            file: tempfile::tempfile_in(folder)?,
            pages: Vec::new(),
            end: 0,
            count: 0,
            names: std::collections::HashMap::new(),
        })
    }

    /// Takes in the names of `server`'s channels, threads and roles, which the
    /// messages mention by id alone.
    pub fn know(&mut self, server: &backcord_discord::ready::Server) {
        let channels = server.text_channels.iter().chain(&server.voice_channels);
        for channel in channels.chain(&server.threads) {
            self.names
                .insert(format!("#{}", channel.id), channel.name.clone());
        }
        for (id, name) in server.role_names.iter() {
            self.names.insert(format!("&{id}"), name.clone());
        }
    }

    /// How many messages came.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Takes in the page before those that came, newest first.
    pub fn add(&mut self, mut page: Vec<serde_json::Value>) -> std::io::Result<()> {
        for value in &page {
            let mentioned = value["mentions"].as_array().into_iter().flatten();
            for person in std::iter::once(&value["author"]).chain(mentioned) {
                if let (Some(id), Some(name)) = (
                    person["id"].as_str(),
                    backcord_discord::ready::display_name(person),
                ) && !self.names.contains_key(id)
                {
                    self.names.insert(id.to_owned(), name.to_owned());
                }
            }
        }
        page.reverse();
        let bytes = serde_json::to_vec(&page)?;
        std::io::Write::write_all(&mut self.file, &bytes)?;
        self.pages.push((self.end, bytes.len()));
        self.end += bytes.len() as u64;
        self.count += page.len();
        Ok(())
    }

    /// Writes the file `export` asks for, oldest first, with times in the
    /// local time zone, once every page is in; the files and pictures to
    /// save beside it, when it asks for them.
    pub fn write(
        &mut self,
        export: &ChatExport,
        out: &mut impl std::io::Write,
    ) -> std::io::Result<Vec<(String, String)>> {
        self.write_in(export, out, &Local)
    }

    /// [`Self::write`], with times in `zone`.
    fn write_in<Tz: TimeZone>(
        &mut self,
        export: &ChatExport,
        out: &mut impl std::io::Write,
        zone: &Tz,
    ) -> std::io::Result<Vec<(String, String)>>
    where
        Tz::Offset: std::fmt::Display,
    {
        let mut media = Media::default();
        match export.format {
            ExportFormat::Json => {
                use serde::ser::{SerializeSeq, Serializer};
                let mut json = serde_json::Serializer::pretty(&mut *out);
                let mut list = json.serialize_seq(None)?;
                self.each(|mut value, _| {
                    if export.save_files {
                        media.add(&value);
                    }
                    if !export.attachments
                        && let Some(object) = value.as_object_mut()
                    {
                        object.remove("attachments");
                    }
                    Ok(list.serialize_element(&value)?)
                })?;
                list.end()?;
                out.write_all(b"\n")?;
            }
            ExportFormat::Text | ExportFormat::Html => {
                let page = export.format == ExportFormat::Html;
                if page {
                    html_start(&export.title, out)?;
                }
                self.each(|value, names| {
                    if export.save_files {
                        media.add(&value);
                    }
                    match line(&value, names, export.attachments, zone) {
                        Some(line) if page => html(&line, out),
                        Some(line) => text(&line, out),
                        None => Ok(()),
                    }
                })?;
                if page {
                    out.write_all(b"</body>\n</html>\n")?;
                }
            }
        }
        Ok(media.found)
    }

    /// Gives `act` each message, oldest first, with the people's names, a
    /// page in memory at a time.
    fn each(
        &mut self,
        mut act: impl FnMut(
            serde_json::Value,
            &std::collections::HashMap<String, String>,
        ) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use std::io::{Read, Seek, SeekFrom};
        let mut bytes = Vec::new();
        for &(start, length) in self.pages.iter().rev() {
            bytes.resize(length, 0);
            self.file.seek(SeekFrom::Start(start))?;
            self.file.read_exact(&mut bytes)?;
            let page: Vec<serde_json::Value> = serde_json::from_slice(&bytes)?;
            for value in page {
                act(value, &self.names)?;
            }
        }
        Ok(())
    }
}

/// A message as the text and the page show it.
#[cfg(feature = "discord")]
struct Line {
    when: String,
    author: String,
    /// What it says, or a notice's words after the author's name.
    text: String,
    notice: bool,
    /// Its files, by name and address.
    files: Vec<(String, String)>,
}

#[cfg(feature = "discord")]
fn line<Tz: TimeZone>(
    value: &serde_json::Value,
    names: &std::collections::HashMap<String, String>,
    attachments: bool,
    zone: &Tz,
) -> Option<Line>
where
    Tz::Offset: std::fmt::Display,
{
    use backcord_discord::message::{self, Shown};
    let parsed = message::parse(value)?;
    let time = |ms: u64| {
        zone.timestamp_millis_opt(i64::try_from(ms).unwrap_or_default())
            .single()
            .map(|at| at.format("%d/%m/%Y %H:%M").to_string())
            .unwrap_or_default()
    };
    let when = time(message::snowflake_ms(&parsed.id));
    let author = backcord_discord::ready::display_name(&value["author"])
        .map_or_else(|| parsed.author.clone(), str::to_owned);
    let reader = message::Reader {
        server: None,
        me: None,
        time: &time,
    };
    // A notice's words follow its author's name, unless the name has
    // another place in them or none.
    let (author, text, notice) = match parsed.said(&author, None, &reader) {
        Some(line) => match line.strip_prefix(author.as_str()) {
            Some(words) => (author.clone(), words.trim_start().to_owned(), true),
            None => (String::new(), line, true),
        },
        None => (author, readable(&parsed.content, names), false),
    };
    let files = if attachments {
        parsed
            .attachments
            .iter()
            .filter(|file| matches!(file.shown, Shown::Message | Shown::Sticker))
            .map(|file| (file.name.clone(), file.url.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    Some(Line {
        when,
        author,
        text,
        notice,
        files,
    })
}

/// What a tag other than a person's or an emoji's, `inside` its angle
/// brackets, reads as: a role's, a channel's, a game's, an app command's or
/// one of the server's own pages.
#[cfg(feature = "discord")]
fn place(inside: &str, names: &std::collections::HashMap<String, String>) -> Option<String> {
    let digits = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    let named =
        |key: &str, unknown: &str| names.get(key).map_or(unknown, String::as_str).to_owned();
    if let Some(id) = inside.strip_prefix("@&") {
        return digits(id).then(|| format!("@{}", named(&inside[1..], "unknown-role")));
    }
    if let Some(id) = inside.strip_prefix('#') {
        return digits(id).then(|| format!("#{}", named(inside, "unknown")));
    }
    if let Some(id) = inside.strip_prefix("@$") {
        return digits(id).then(|| "@game".to_owned());
    }
    if let Some(command) = inside.strip_prefix('/') {
        let (name, id) = command.rsplit_once(':')?;
        return (digits(id) && !name.trim().is_empty()).then(|| format!("/{}", name.trim()));
    }
    let page = match inside.strip_prefix("id:")?.split(':').next()? {
        "customize" => "Channels & Roles",
        "browse" => "Browse Channels",
        "guide" => "Server Guide",
        "linked-roles" => "Linked Roles",
        _ => return None,
    };
    Some(page.to_owned())
}

/// Discord Markdown made readable: mentions as `@name` or `#name`, custom
/// emoji as `:name:`, timestamps as times.
#[cfg(feature = "discord")]
fn readable(content: &str, names: &std::collections::HashMap<String, String>) -> String {
    let content = crate::clock::render_timestamps(content);
    let mut out = String::with_capacity(content.len());
    let mut rest = content.as_str();
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let inside = &rest[1..end];
        let shown = if let Some(id) = inside
            .strip_prefix("@!")
            .or_else(|| inside.strip_prefix('@'))
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        {
            Some(format!("@{}", names.get(id).map_or(id, String::as_str)))
        } else if let Some(place) = place(inside, names) {
            Some(place)
        } else {
            let emoji = inside.strip_prefix("a:").unwrap_or(inside);
            emoji
                .strip_prefix(':')
                .and_then(|emoji| emoji.split_once(':'))
                .filter(|(name, id)| {
                    !name.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                })
                .map(|(name, _)| format!(":{name}:"))
        };
        match shown {
            Some(shown) => {
                out.push_str(&shown);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Writes a message as the text shows it.
#[cfg(feature = "discord")]
fn text(line: &Line, out: &mut impl std::io::Write) -> std::io::Result<()> {
    let between = match (line.notice, line.author.is_empty()) {
        (true, true) => "",
        (true, false) => " ",
        (false, _) => ": ",
    };
    writeln!(out, "[{}] {}{between}{}", line.when, line.author, line.text)?;
    for (name, url) in &line.files {
        writeln!(out, "    {name}: {url}")?;
    }
    Ok(())
}

/// Text made safe to put in a web page.
#[cfg(feature = "discord")]
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Writes the page up to its messages.
#[cfg(feature = "discord")]
fn html_start(title: &str, out: &mut impl std::io::Write) -> std::io::Result<()> {
    const STYLE: &str = "body{font-family:sans-serif;background:#313338;color:#dbdee1;margin:0;padding:24px}\
h1{font-size:20px;color:#f2f3f5}\
.m{padding:4px 0;line-height:1.4}\
.t{color:#949ba4;font-size:12px;margin-right:8px}\
.a{color:#f2f3f5;font-weight:600;margin-right:6px}\
.n{color:#949ba4;font-style:italic}\
.x{white-space:pre-wrap;word-wrap:break-word}\
.f{margin-left:24px;font-size:14px}\
a{color:#00a8fc}";
    let title = escape(title);
    write!(
        out,
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<h1>{title}</h1>\n"
    )
}

/// Writes a message as the page shows it.
#[cfg(feature = "discord")]
fn html(line: &Line, out: &mut impl std::io::Write) -> std::io::Result<()> {
    let class = if line.notice { "x n" } else { "x" };
    write!(
        out,
        "<div class=\"m\"><span class=\"t\">{}</span><span class=\"a\">{}</span><span class=\"{class}\">{}</span>",
        escape(&line.when),
        escape(&line.author),
        escape(&line.text)
    )?;
    for (name, url) in &line.files {
        write!(
            out,
            "<div class=\"f\"><a href=\"{}\">{}</a></div>",
            escape(url),
            escape(name)
        )?;
    }
    out.write_all(b"</div>\n")
}

#[cfg(test)]
mod tests;
