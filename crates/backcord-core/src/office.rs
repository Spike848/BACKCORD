//! Office Preview: the words of a Word, Excel, PowerPoint or OpenDocument
//! file, read out of the ZIP it is, for its card's preview as a text
//! file's. Nothing runs and nothing is drawn: only the text is kept.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::Read as _;

/// The largest Office file whose card shows its words, with Office Preview on.
pub const OFFICE_PREVIEW_LIMIT: u64 = 16 * 1024 * 1024;

/// The most bytes read out of one part of the file, against ZIP bombs.
const PART_MOST: u64 = 8 * 1024 * 1024;

/// How many slides or sheets are read, at most.
const MOST_PARTS: usize = 30;

/// An Office or OpenDocument file whose words can be shown, by its name's
/// extension.
pub fn is_office_file(name: &str) -> bool {
    kind(name).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Word,
    Excel,
    PowerPoint,
    OpenDocument,
}

fn kind(name: &str) -> Option<Kind> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "docx" | "docm" | "dotx" => Kind::Word,
        "xlsx" | "xlsm" => Kind::Excel,
        "pptx" | "pptm" | "ppsx" => Kind::PowerPoint,
        "odt" | "ods" | "odp" => Kind::OpenDocument,
        _ => return None,
    })
}

/// The words of the Office file `name` whose bytes are `bytes`, as its
/// preview keeps them (at most [`crate::chat::FILE_PREVIEW_KEPT`] bytes), and
/// whether they were cut; none when it doesn't read. Reading stops once it
/// has that many: a small sheet can name one long string in every cell, and
/// its text whole would take terabytes.
pub fn office_text(name: &str, bytes: &[u8]) -> Option<(String, bool)> {
    let kind = kind(name)?;
    let most = crate::chat::FILE_PREVIEW_KEPT;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut part = |path: &str| -> Option<String> {
        let entry = archive.by_name(path).ok()?;
        let mut text = Vec::new();
        entry.take(PART_MOST).read_to_end(&mut text).ok()?;
        // Cut at that many bytes, it may end inside a letter.
        let whole = text.utf8_chunks().next().map_or(0, |run| run.valid().len());
        if whole + 4 <= text.len() {
            return None;
        }
        text.truncate(whole);
        String::from_utf8(text).ok()
    };
    let text = match kind {
        Kind::Word => words(
            &part("word/document.xml")?,
            &["w:t"],
            &["w:p", "w:br", "w:cr"],
            &["w:tab"],
            most,
        ),
        Kind::OpenDocument => {
            let content = part("content.xml")?;
            // A spreadsheet's cells hold paragraphs: its rows make the lines.
            let sheet = name.to_ascii_lowercase().ends_with(".ods");
            let lines: &[&str] = if sheet {
                &["table:table-row"]
            } else {
                &["text:p", "text:h", "text:line-break"]
            };
            words(
                &content,
                &["text:p", "text:h"],
                lines,
                &["text:tab", "table:table-cell"],
                most,
            )
        }
        Kind::PowerPoint => {
            let mut text = String::new();
            for number in 1..=MOST_PARTS {
                if text.len() > most {
                    break;
                }
                let Some(slide) = part(&format!("ppt/slides/slide{number}.xml")) else {
                    break;
                };
                writeln!(text, "--- {number} ---").ok();
                text.push_str(words(&slide, &["a:t"], &["a:p", "a:br"], &[], most).trim_end());
                text.push_str("\n\n");
            }
            text
        }
        Kind::Excel => {
            let shared = part("xl/sharedStrings.xml")
                .map(|xml| shared_strings(&xml))
                .unwrap_or_default();
            let mut text = String::new();
            for number in 1..=MOST_PARTS {
                if text.len() > most {
                    break;
                }
                let Some(sheet) = part(&format!("xl/worksheets/sheet{number}.xml")) else {
                    break;
                };
                writeln!(text, "--- {number} ---").ok();
                text.push_str(sheet_text(&sheet, &shared, most).trim_end());
                text.push_str("\n\n");
            }
            text
        }
    };
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.len() <= most {
        return Some((text.to_owned(), false));
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Some((text[..end].to_owned(), true))
}

/// A tag's name and whether it closes (`</a>`) or closes itself (`<a/>`).
fn tag(inside: &str) -> (&str, bool, bool) {
    let closing = inside.starts_with('/');
    let selfclosing = inside.ends_with('/');
    let inside = inside.trim_start_matches('/').trim_end_matches('/');
    let name = inside
        .split(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default();
    (name, closing, selfclosing)
}

/// The text of `xml` inside the elements named in `texts`, a line break
/// after each of `lines` and a tab for each of `tabs`. It stops once it has
/// more than `most` bytes.
fn words(xml: &str, texts: &[&str], lines: &[&str], tabs: &[&str], most: usize) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut rest = xml;
    while out.len() <= most
        && let Some(open) = rest.find('<')
    {
        if depth > 0 {
            out.push_str(&unescape(&rest[..open]));
        }
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let (name, closing, selfclosing) = tag(&rest[open + 1..open + close]);
        if texts.contains(&name) && !selfclosing {
            if closing {
                depth = depth.saturating_sub(1);
            } else {
                depth += 1;
            }
        }
        if (closing || selfclosing) && lines.contains(&name) {
            out.push('\n');
        } else if !closing
            && tabs.contains(&name)
            && (selfclosing || !texts.contains(&name))
            && !out.ends_with('\n')
            && !out.is_empty()
        {
            out.push('\t');
        } else if !closing && depth > 0 && name == "text:s" {
            // An OpenDocument file's spaces after the first.
            out.push(' ');
        }
        rest = &rest[open + close + 1..];
    }
    out
}

/// An Excel file's shared strings, in order.
fn shared_strings(xml: &str) -> Vec<String> {
    xml.split("<si>")
        .skip(1)
        .map(|item| {
            let item = item.split("</si>").next().unwrap_or_default();
            // Each is as long as its piece of the part at most.
            words(item, &["t"], &[], &[], usize::MAX)
        })
        .collect()
}

/// An Excel sheet's cells, a tab between them and a line for each row. It
/// stops once it has more than `most` bytes.
fn sheet_text(xml: &str, shared: &[String], most: usize) -> String {
    let mut out = String::new();
    for row in xml.split("<row").skip(1) {
        let row = row.split("</row>").next().unwrap_or_default();
        // The tabs before the next cell with something in it: a row's last
        // empty cells take none.
        let mut tabs = 0;
        for cell in row.split("<c ").skip(1) {
            if out.len() > most {
                return out;
            }
            let (head, body) = cell.split_once('>').unwrap_or((cell, ""));
            if head.ends_with('/') {
                continue;
            }
            let body = body.split("</c>").next().unwrap_or_default();
            let shared_string = head.contains("t=\"s\"");
            let value = if let Some(value) = between(body, "<v>", "</v>") {
                let value = unescape(value);
                if shared_string {
                    // Borrowed: every cell may name the same long one.
                    let at = value.trim().parse::<usize>().ok();
                    Cow::Borrowed(at.and_then(|at| shared.get(at)).map_or("", String::as_str))
                } else {
                    value
                }
            } else {
                Cow::Owned(words(body, &["t"], &[], &[], most))
            };
            if !value.is_empty() {
                out.extend(std::iter::repeat_n('\t', tabs));
                out.push_str(&value);
                tabs = 0;
            }
            tabs += 1;
        }
        out.push('\n');
    }
    out
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    let to = text[from..].find(end)? + from;
    Some(&text[from..to])
}

/// XML's escapes read back.
fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(end) = after.bytes().take(11).position(|byte| byte == b';') else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_word_files_paragraphs_read_as_lines() {
        let docx = zipped(&[(
            "word/document.xml",
            r#"<w:document><w:body><w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t xml:space="preserve"> world &amp; co</w:t></w:r></w:p><w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t></w:r></w:p></w:body></w:document>"#,
        )]);
        assert_eq!(
            office_text("letter.DOCX", &docx),
            Some(("Hello world & co\nA\tB".to_owned(), false))
        );
        assert!(is_office_file("x.xlsx") && is_office_file("x.odt") && !is_office_file("x.doc"));
        assert_eq!(office_text("broken.docx", b"not a zip"), None);
    }

    #[test]
    fn an_excel_sheet_reads_its_shared_strings_and_numbers() {
        let xlsx = zipped(&[
            (
                "xl/sharedStrings.xml",
                "<sst><si><t>Name</t></si><si><t>Ann</t></si></sst>",
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>42</v></c></row><row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2" t="inlineStr"><is><t>x</t></is></c></row></sheetData></worksheet>"#,
            ),
        ]);
        assert_eq!(
            office_text("book.xlsx", &xlsx).unwrap().0,
            "--- 1 ---\nName\t42\nAnn\tx"
        );
    }

    /// A few KB of cells that each name one long string would come to
    /// gigabytes: the text stops at what the preview keeps.
    #[test]
    fn a_long_string_named_by_every_cell_stops_at_the_previews_length() {
        let long = "x".repeat(1024 * 1024);
        let shared = format!("<sst><si><t>{long}</t></si></sst>");
        let cell = r#"<c t="s"><v>0</v></c>"#;
        let sheet = format!("<sheetData><row>{}</row></sheetData>", cell.repeat(20_000));
        let xlsx = zipped(&[
            ("xl/sharedStrings.xml", shared.as_str()),
            ("xl/worksheets/sheet1.xml", sheet.as_str()),
            ("xl/worksheets/sheet2.xml", sheet.as_str()),
        ]);
        let (text, cut) = office_text("book.xlsx", &xlsx).unwrap();
        assert!(cut);
        assert_eq!(text.len(), crate::chat::FILE_PREVIEW_KEPT);
        // One string past the length at most is ever held.
        let most = crate::chat::FILE_PREVIEW_KEPT;
        assert!(sheet_text(&sheet, &[long], most).len() <= most + 1024 * 1024 + 1);
    }

    #[test]
    fn an_excel_rows_last_empty_cells_take_no_tabs() {
        let row = r#"<row><c r="A1"/><c r="B1"><v></v></c><c r="C1"><v>3</v></c><c r="D1"><v></v></c></row><row></row>"#;
        assert_eq!(sheet_text(row, &[], 100), "\t3\n\n");
    }

    #[test]
    fn fix_file_extensions_names_formats_as_discord_shows_them() {
        use crate::extras::fixed_extension;
        assert_eq!(fixed_extension("photo.JFIF").as_deref(), Some("photo.jpg"));
        assert_eq!(fixed_extension("a.b.apng").as_deref(), Some("a.b.png"));
        assert_eq!(fixed_extension("clip.m4v").as_deref(), Some("clip.mp4"));
        assert_eq!(fixed_extension("photo.jpg"), None);
        assert_eq!(fixed_extension(".jfif"), None);
        assert_eq!(fixed_extension("README"), None);
    }

    #[test]
    fn slides_and_open_documents_read_too() {
        let pptx = zipped(&[(
            "ppt/slides/slide1.xml",
            "<p:sld><a:p><a:r><a:t>Title</a:t></a:r></a:p></p:sld>",
        )]);
        assert_eq!(
            office_text("deck.pptx", &pptx).unwrap().0,
            "--- 1 ---\nTitle"
        );
        let odt = zipped(&[(
            "content.xml",
            "<office:text><text:h>Head</text:h><text:p>Body <text:span>text</text:span></text:p></office:text>",
        )]);
        assert_eq!(office_text("notes.odt", &odt).unwrap().0, "Head\nBody text");
    }

    #[test]
    fn a_line_break_in_a_paragraph_breaks_the_line() {
        let docx = zipped(&[(
            "word/document.xml",
            "<w:p><w:r><w:t>first</w:t><w:br/><w:t>second</w:t></w:r></w:p>",
        )]);
        assert_eq!(office_text("a.docx", &docx).unwrap().0, "first\nsecond");
        let odt = zipped(&[(
            "content.xml",
            "<text:p>one<text:s/>two<text:line-break/>three</text:p>",
        )]);
        assert_eq!(office_text("a.odt", &odt).unwrap().0, "one two\nthree");
    }

    #[test]
    fn a_part_cut_inside_a_letter_still_reads() {
        let long = format!(
            "<w:p><w:t>aéé</w:t></w:p><w:p><w:t>{}</w:t></w:p>",
            "é".repeat(PART_MOST as usize / 2)
        );
        let long = if long.is_char_boundary(PART_MOST as usize) {
            format!(" {long}")
        } else {
            long
        };
        let docx = zipped(&[("word/document.xml", long.as_str())]);
        assert!(office_text("a.docx", &docx).unwrap().0.starts_with("aéé"));
    }
}
