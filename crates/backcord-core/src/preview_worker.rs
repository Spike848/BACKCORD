//! Files' previews are read in a process of their own, `backcord --preview-worker`:
//! a PDF, an Office file, a ZIP or a picture of a rarer format anyone sent.
//! What reads them is large, and the main process holds the login. The worker
//! takes one file, with the limits [`crate::confine`] sets, and ends; BACKCORD ends
//! it if it takes too long.
//!
//! BACKCORD writes one [`Asked`] as a JSON line on its standard input, then the
//! file's bytes, and reads an [`Answer`] line back, with the pages' pixels
//! after it.

use std::{
    io::{BufRead, Read as _, Write},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::chat::{Picture, Pixels};

/// The argument that starts BACKCORD as a preview worker.
pub const ARGUMENT: &str = "--preview-worker";

/// The longest a file takes to read before its preview is given up.
const LONGEST: Duration = Duration::from_secs(30);
/// The most bytes of an answer: a PDF's three pages at their tallest fit.
const MOST_ANSWERED: u64 = 48 * 1024 * 1024;
/// The largest side a page is taken at, and how many are.
const MOST_SIDE: u32 = 4096;
const MOST_PAGES: usize = 3;

/// The file asked about: its name says what it's read as.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Asked {
    name: String,
    size: u64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Text {
        text: String,
        cut: bool,
    },
    /// Each page's width and height; their RGBA pixels follow the line, one
    /// page after the other. A PDF may have more pages than are drawn.
    Pages {
        sizes: Vec<(u32, u32)>,
        total: usize,
    },
    Unreadable,
}

/// What a file's preview shows.
pub(crate) enum Read {
    /// Its words, or what a ZIP lists, and whether they were cut.
    Text(String, bool),
    /// Its first pages, and how many it has.
    Pages(Vec<Picture>, usize),
}

/// Reads the file `name` whose bytes are `bytes`, as its name says.
fn read(name: &str, bytes: Vec<u8>) -> Option<Read> {
    if crate::chat::is_pdf_file(name) {
        let (pages, total) = crate::chat::pdf_pages(bytes)?;
        return Some(Read::Pages(pages, total));
    }
    if crate::image_extras::odd_image_kind(name).is_some() {
        let picture = crate::image_extras::odd_image(name, &bytes)?;
        return Some(Read::Pages(vec![picture], 1));
    }
    let (mut text, mut cut) = if crate::chat::is_zip_file(name) {
        crate::chat::zip_listing(&bytes)?
    } else {
        crate::office::office_text(name, &bytes)?
    };
    // A ZIP's names can be 64 KB each.
    let kept = text.floor_char_boundary(crate::chat::FILE_PREVIEW_KEPT);
    cut |= kept < text.len();
    text.truncate(kept);
    Some(Read::Text(text, cut))
}

/// Runs this process as a preview worker: one file, then it ends.
pub fn run() -> Result<()> {
    crate::confine::preview()?;
    serve(std::io::stdin().lock(), std::io::stdout().lock())
}

fn serve(mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let asked: Asked = serde_json::from_str(&line).context("unknown file")?;
    let mut bytes = Vec::new();
    input.take(asked.size).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == asked.size, "the file was cut short");
    let (answer, pages) = match read(&asked.name, bytes) {
        Some(Read::Text(text, cut)) => (Answer::Text { text, cut }, Vec::new()),
        Some(Read::Pages(pages, total)) => {
            let sizes = pages.iter().map(|page| (page.width, page.height)).collect();
            (Answer::Pages { sizes, total }, pages)
        }
        None => (Answer::Unreadable, Vec::new()),
    };
    writeln!(output, "{}", serde_json::to_string(&answer)?)?;
    for page in pages {
        output.write_all(&page.rgba)?;
    }
    output.flush()?;
    Ok(())
}

/// What a worker answered. It read what a stranger sent, so its sizes are
/// checked against what came.
fn answered(answer: &[u8]) -> Result<Option<Read>> {
    let end = answer
        .iter()
        .position(|&byte| byte == b'\n')
        .context("the preview worker said nothing")?;
    let (line, mut pixels) = (&answer[..end], &answer[end + 1..]);
    let (sizes, total) = match serde_json::from_slice::<Answer>(line)? {
        Answer::Unreadable => return Ok(None),
        Answer::Text { text, cut } => {
            ensure!(
                text.len() <= crate::chat::FILE_PREVIEW_KEPT,
                "a longer text than a preview keeps"
            );
            return Ok(Some(Read::Text(text, cut)));
        }
        Answer::Pages { sizes, total } => (sizes, total),
    };
    ensure!(
        (1..=MOST_PAGES).contains(&sizes.len()) && total >= sizes.len(),
        "not a preview's pages"
    );
    let mut pages = Vec::with_capacity(sizes.len());
    for (width, height) in sizes {
        ensure!(
            (1..=MOST_SIDE).contains(&width) && (1..=MOST_SIDE).contains(&height),
            "not a page's size"
        );
        let (page, rest) = pixels
            .split_at_checked(width as usize * height as usize * 4)
            .context("a page was cut short")?;
        pixels = rest;
        pages.push(Picture {
            width,
            height,
            rgba: Pixels::new(width, height, page.to_vec()),
            animation: None,
        });
    }
    ensure!(pixels.is_empty(), "more than the pages came");
    Ok(Some(Read::Pages(pages, total)))
}

/// The program to start as the worker. None in tests, whose own program
/// isn't BACKCORD: they read the file in their process.
fn program() -> Result<Option<PathBuf>> {
    if cfg!(any(test, feature = "test-fixtures")) {
        return Ok(None);
    }
    crate::stream_worker::running_backcord().map(Some)
}

/// The preview of the file `name` whose bytes are `bytes`, read in a worker;
/// none when it doesn't read, takes too much memory or too long.
pub(crate) async fn preview(name: String, bytes: Vec<u8>) -> Option<Read> {
    let asking = async {
        match program()? {
            Some(program) => ask(program, name, bytes).await,
            None => Ok(tokio::task::spawn_blocking(move || read(&name, bytes)).await?),
        }
    };
    match tokio::time::timeout(LONGEST, asking).await {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => {
            tracing::warn!(error = format!("{error:#}"), "a file's preview wasn't read");
            None
        }
        // The worker ended as its handle dropped.
        Err(_) => {
            tracing::warn!("a file's preview took too long to read");
            None
        }
    }
}

/// [`preview`] for a file drawn as pages: them, and how many it has.
pub(crate) async fn pages(name: String, bytes: Vec<u8>) -> Option<(Vec<Arc<Picture>>, usize)> {
    match preview(name, bytes).await? {
        Read::Pages(pages, total) => Some((pages.into_iter().map(Arc::new).collect(), total)),
        Read::Text(..) => None,
    }
}

async fn ask(program: PathBuf, name: String, bytes: Vec<u8>) -> Result<Option<Read>> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut command = tokio::process::Command::new(program);
    command
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(crate::logging::for_worker())
        .kill_on_drop(true);
    // No console window (CREATE_NO_WINDOW).
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .spawn()
        .context("could not start the preview worker")?;
    let mut line = serde_json::to_vec(&Asked {
        name,
        size: bytes.len() as u64,
    })?;
    line.push(b'\n');
    let mut input = child.stdin.take().context("no way to the preview worker")?;
    input.write_all(&line).await?;
    input.write_all(&bytes).await?;
    input.flush().await?;
    drop((input, bytes));
    let output = child
        .stdout
        .take()
        .context("no way from the preview worker")?;
    let mut answer = Vec::new();
    output.take(MOST_ANSWERED).read_to_end(&mut answer).await?;
    let status = child.wait().await?;
    ensure!(status.success(), "the preview worker ended with {status}");
    answered(&answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn served(name: &str, file: &[u8]) -> Result<Vec<u8>> {
        let asked = Asked {
            name: name.into(),
            size: file.len() as u64,
        };
        let mut input = serde_json::to_vec(&asked)?;
        input.push(b'\n');
        input.extend_from_slice(file);
        let mut output = Vec::new();
        serve(input.as_slice(), &mut output)?;
        Ok(output)
    }

    #[test]
    fn a_files_words_and_pages_come_back_from_the_worker() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"<w:p><w:t>One\ntwo</w:t></w:p>").unwrap();
        let file = zip.finish().unwrap().into_inner();
        let Some(Read::Text(text, false)) = answered(&served("a.docx", &file).unwrap()).unwrap()
        else {
            panic!("its words");
        };
        assert_eq!(text, "One\ntwo");
        let Some(Read::Text(listed, false)) = answered(&served("a.zip", &file).unwrap()).unwrap()
        else {
            panic!("its files");
        };
        assert!(listed.contains("word/document.xml"));

        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="320"><rect width="640" height="320" fill="#f00"/></svg>"##;
        let Some(Read::Pages(pages, 1)) = answered(&served("a.svg", svg).unwrap()).unwrap() else {
            panic!("its picture");
        };
        assert_eq!((pages[0].width, pages[0].height), (640, 320));
        assert_eq!(pages[0].rgba[..4], [255, 0, 0, 255]);

        let none = answered(&served("a.pdf", b"not a PDF").unwrap()).unwrap();
        assert!(none.is_none());
    }

    /// A file cut short on its way isn't read.
    #[test]
    fn a_file_that_ends_early_is_refused() {
        let input: &[u8] = b"{\"name\":\"a.pdf\",\"size\":10}\nfour";
        assert!(serve(input, &mut Vec::new()).is_err());
    }

    /// What a worker taken over could say of its pages.
    #[test]
    fn an_answer_that_doesnt_add_up_is_refused() {
        let answer = |sizes: &[(u32, u32)], total, pixels: usize| {
            let mut answer = serde_json::to_vec(&Answer::Pages {
                sizes: sizes.to_vec(),
                total,
            })
            .unwrap();
            answer.push(b'\n');
            answer.resize(answer.len() + pixels, 0);
            answered(&answer)
        };
        assert!(answer(&[(2, 1)], 1, 8).is_ok());
        assert!(answer(&[(2, 1)], 1, 7).is_err(), "cut short");
        assert!(answer(&[(2, 1)], 1, 9).is_err(), "too much");
        assert!(answer(&[(2, 1)], 0, 8).is_err(), "fewer than drawn");
        assert!(answer(&[(0, 1)], 1, 0).is_err(), "no width");
        assert!(answer(&[(u32::MAX, u32::MAX)], 1, 8).is_err());
        assert!(answer(&[(1, 1); 4], 4, 16).is_err(), "too many");
        assert!(answer(&[], 0, 0).is_err());
        assert!(answered(b"").is_err());
    }
}
