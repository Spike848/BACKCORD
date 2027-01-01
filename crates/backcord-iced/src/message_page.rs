//! Messages picked together (`timeline/picks.rs`) as a clean page: Save as
//! Picture draws them on the dark ground Quote as Image has, Save as PDF in
//! ink on white A4 sheets. Each has its author's picture, name and time, its
//! text in any script and with its emoji, the pictures already loaded and the
//! other files' names; nothing is asked of Discord, no button or reaction
//! shows, and covered pictures stay out. They're drawn off the window's thread
//! once the system's dialog said where they go, page after page, so many
//! messages don't take their pages' pixels at once.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use backcord_core::{
    chat::{self, ChatMessage, Picture, Sensitive},
    page_pdf::PagePdf,
};
use backcord_iced_kit::i18n::tr;
use iced::{Task, advanced::graphics::text::cosmic_text};
use image::{Rgb, RgbImage};

use crate::app::{App, Message};

/// Messages of one author closer than this, in seconds, share their name.
const TOGETHER: u64 = 7 * 60;
/// How much taller than its letters a line is.
const LINE: f32 = 1.4;

/// A message as the page has it.
pub struct Said {
    sender: String,
    author: String,
    colour: Option<u32>,
    at: u64,
    text: String,
    avatar: Option<Arc<Picture>>,
    pictures: Vec<Arc<Picture>>,
    /// The files that aren't drawn: their names, and how large they are.
    files: Vec<String>,
}

/// What the page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Pdf,
}

/// How a page looks: its size, how large its words are, and its colours.
struct Look {
    width: u32,
    height: u32,
    /// Pixels to each of the interface's.
    scale: f32,
    ground: [u8; 3],
    ink: [u8; 3],
    muted: [u8; 3],
    /// Names in their roles' colours, chosen for a dark ground.
    colours: bool,
    /// The last page ends where its messages do.
    trims: bool,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Picture => "png",
            Self::Pdf => "pdf",
        }
    }

    fn look(self) -> Look {
        match self {
            Self::Picture => Look {
                width: 1200,
                // Past it another picture starts: few programs open taller.
                height: 8000,
                scale: 1.6,
                ground: [0x1e, 0x1f, 0x22],
                ink: [0xdb, 0xde, 0xe1],
                muted: [0x94, 0x9b, 0xa4],
                colours: true,
                trims: true,
            },
            // A4 at 200 dots an inch.
            Self::Pdf => Look {
                width: 1654,
                height: 2339,
                scale: 1.9,
                ground: [0xff; 3],
                ink: [0x1e, 0x1f, 0x22],
                muted: [0x6b, 0x6f, 0x76],
                colours: false,
                trims: false,
            },
        }
    }
}

/// A message's words as a picture or a page of it has them: its spoilers
/// stay covered while the chat covers them, and one covered whole says why.
pub fn words(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage) -> String {
    if let Some(line) = crate::message::covered_on_card(ctx, message) {
        return line.to_owned();
    }
    let link = crate::theme::rgb(ctx.look.theme.mention);
    let plain = |body: &str, mentions: &[_]| {
        crate::markdown::parse(body, mentions, link, &message.item, |_| true).plain()
    };
    if ctx.spoilers_shown() {
        return plain(&message.body, &message.mentions);
    }
    let (covered, mentions) = backcord_core::spoiler::hide_with(&message.body, &message.mentions);
    plain(&covered, &mentions)
}

/// What the page has of `message`; none for one hidden, or with nothing.
fn said(app: &App, message: &ChatMessage) -> Option<Said> {
    if message.blocked {
        return None;
    }
    let (state, ctx) = (app.client.state(), app.ctx());
    let hidden = crate::message::covered_on_card(ctx, message);
    let text = words(ctx, message);
    let (mut pictures, mut files) = (Vec::new(), Vec::new());
    let shown = message.attachments.get(..).filter(|_| hidden.is_none());
    for (at, file) in shown.unwrap_or_default().iter().enumerate() {
        // Covered in the chat, or it would be on another's screen.
        let covered = file.spoiler
            || file.sensitive != Sensitive::default()
            || crate::message::attachments::covered(ctx, message, at);
        match &file.preview {
            Some(preview) if file.image && !covered => pictures.push(preview.clone()),
            _ => files.push(match file.size {
                Some(size) => format!("{} ({})", file.name, chat::file_size(size)),
                None => file.name.clone(),
            }),
        }
    }
    if text.trim().is_empty() && pictures.is_empty() && files.is_empty() {
        return None;
    }
    Some(Said {
        sender: message.sender.clone(),
        author: message.author.clone(),
        colour: message.color,
        at: message.timestamp,
        text,
        avatar: message
            .avatar
            .as_deref()
            .and_then(|url| state.pictures.get(url))
            .cloned(),
        pictures,
        files,
    })
}

/// Whether any of `messages` has something to draw.
pub fn drawable(messages: &[Arc<ChatMessage>]) -> bool {
    messages.iter().any(|message| {
        !message.blocked && !(message.body.trim().is_empty() && message.attachments.is_empty())
    })
}

/// Asks where, then draws `messages` there.
pub fn save(app: &App, messages: &[Arc<ChatMessage>], kind: Kind) -> Task<Message> {
    let said: Vec<Said> = messages
        .iter()
        .filter_map(|message| said(app, message))
        .collect();
    if said.is_empty() {
        return Task::none();
    }
    let room = app.client.state().selected_room();
    let name = backcord_core::saved_files::safe_name(
        room.map_or("", |room| room.name.trim().trim_start_matches('#')),
        "chat",
    );
    let day = chrono::Local::now().format("%Y-%m-%d");
    let name = format!("{name}-{day}.{}", kind.extension());
    Task::perform(
        async move {
            let mut asked = crate::file_dialog::new()
                .set_title(tr(match kind {
                    Kind::Picture => "Save as Picture",
                    Kind::Pdf => "Save as PDF",
                }))
                .add_filter(kind.extension().to_uppercase(), &[kind.extension()])
                .set_file_name(name);
            if let Some(folder) = backcord_core::chat_export::downloads() {
                asked = asked.set_directory(folder);
            }
            let path = asked.save_file().await?.path().to_owned();
            tokio::task::spawn_blocking(move || write(&said, kind, &path))
                .await
                .unwrap_or_else(|_| Err(std::io::Error::other("the drawing stopped")))
                .inspect_err(|error| tracing::warn!(%error, "could not save the messages picked"))
                .err()
        },
        |failed| match failed {
            Some(_) => {
                Message::RiskyNotice(tr("The file couldn't be written. Try again.").to_owned())
            }
            None => Message::Nothing,
        },
    )
}

/// Draws `said` at `path`: a PDF, or a PNG and, past its height, others
/// beside it, numbered.
pub fn write(said: &[Said], kind: Kind, path: &Path) -> std::io::Result<()> {
    match kind {
        Kind::Pdf => {
            let mut pdf = PagePdf::default();
            draw(said, &kind.look(), &mut |page| pdf.page(&page))?;
            std::fs::write(path, pdf.finish())
        }
        Kind::Picture => {
            let mut next = Some(path.to_owned());
            draw(said, &kind.look(), &mut |page| {
                let to = next.take().unwrap_or_else(|| beside(path));
                page.save_with_format(to, image::ImageFormat::Png)
                    .map_err(std::io::Error::other)
            })
        }
    }
}

/// `path` with the first number no file beside it has.
fn beside(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (2..)
        .map(|number| path.with_file_name(format!("{stem} ({number}).png")))
        .find(|path| !path.exists())
        .unwrap_or_else(|| path.to_owned())
}

/// Where the finished pages go.
type Out<'a> = &'a mut dyn FnMut(RgbImage) -> std::io::Result<()>;

/// The page being drawn, how far down it is, and where those done go.
struct Sheet<'a> {
    look: &'a Look,
    page: RgbImage,
    y: f32,
    fonts: cosmic_text::FontSystem,
    glyphs: cosmic_text::SwashCache,
    out: Out<'a>,
}

/// Draws `said`, handing each page to `out` once it's done.
fn draw(said: &[Said], look: &Look, out: Out<'_>) -> std::io::Result<()> {
    // The window's fonts in a font system of its own: the window goes on
    // laying its text out meanwhile.
    let fonts = {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .map_err(|_| std::io::Error::other("the fonts can't be read"))?;
        let fonts = fonts.raw();
        cosmic_text::FontSystem::new_with_locale_and_db(
            fonts.locale().to_owned(),
            fonts.db().clone(),
        )
    };
    let mut sheet = Sheet {
        look,
        page: blank(look),
        y: 0.0,
        fonts,
        glyphs: cosmic_text::SwashCache::new(),
        out,
    };
    sheet.y = sheet.px(PAD);
    let mut before: Option<&Said> = None;
    for one in said {
        let follows = before.is_some_and(|before| {
            before.sender == one.sender
                && before.author == one.author
                && one.at.saturating_sub(before.at) < TOGETHER
        });
        sheet.message(one, before.is_some(), follows)?;
        before = Some(one);
    }
    sheet.finish()
}

/// The interface's pixels: a page's edge, a face, and where the words start.
const PAD: f32 = 28.0;
const FACE: f32 = 40.0;
const WORDS: f32 = PAD + FACE + 16.0;

fn blank(look: &Look) -> RgbImage {
    RgbImage::from_pixel(look.width, look.height, Rgb(look.ground))
}

impl Sheet<'_> {
    fn px(&self, size: f32) -> f32 {
        size * self.look.scale
    }

    /// How far down the page its words may go.
    fn bottom(&self) -> f32 {
        self.look.height as f32 - self.px(PAD)
    }

    /// The next page, where `tall` more doesn't fit on this one.
    fn room(&mut self, tall: f32) -> std::io::Result<()> {
        let top = self.px(PAD);
        if self.y + tall <= self.bottom() || self.y <= top {
            return Ok(());
        }
        let done = std::mem::replace(&mut self.page, blank(self.look));
        self.y = top;
        (self.out)(done)
    }

    fn finish(self) -> std::io::Result<()> {
        let mut page = self.page;
        if self.look.trims {
            let tall = (self.y + PAD * self.look.scale).ceil() as u32;
            let tall = tall.clamp(1, page.height());
            page = image::imageops::crop_imm(&page, 0, 0, page.width(), tall).to_image();
        }
        (self.out)(page)
    }

    fn message(&mut self, said: &Said, spaced: bool, follows: bool) -> std::io::Result<()> {
        if follows {
            self.y += self.px(4.0);
        } else {
            if spaced {
                self.y += self.px(18.0);
            }
            // The name isn't left alone at a page's end.
            self.room(self.px(FACE + 8.0))?;
            if let Some(face) = &said.avatar {
                let side = self.px(FACE) as u32;
                let at = (self.px(PAD) as i64, self.y as i64);
                self.picture(face, (side, side), at, true);
            }
            let name = self.look.colours.then_some(said.colour).flatten();
            let ink = name.map_or(self.look.ink, |rgb| {
                [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
            });
            self.text(&said.author, 16.0, 700, ink)?;
            if let Some(at) = i64::try_from(said.at)
                .ok()
                // Zero when nobody says.
                .filter(|&at| at > 0)
                .and_then(|at| chrono::DateTime::from_timestamp(at, 0))
            {
                let at = at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
                self.text(&at.to_string(), 12.0, 400, self.look.muted)?;
            }
            self.y += self.px(2.0);
        }
        self.text(&said.text, 16.0, 400, self.look.ink)?;
        for picture in &said.pictures {
            let (width, height) = (picture.width.max(1) as f32, picture.height.max(1) as f32);
            let most = self.look.width as f32 - self.px(WORDS + PAD);
            // As large as the chat shows it, within the page.
            let scale = (most.min(self.px(550.0)) / width)
                .min(self.px(350.0) / height)
                .min(self.look.scale);
            let size = (
                ((width * scale) as u32).max(1),
                ((height * scale) as u32).max(1),
            );
            self.y += self.px(6.0);
            self.room(size.1 as f32)?;
            let at = (self.px(WORDS) as i64, self.y as i64);
            self.picture(picture, size, at, false);
            self.y += size.1 as f32;
        }
        for file in &said.files {
            self.y += self.px(2.0);
            self.text(file, 14.0, 400, self.look.muted)?;
        }
        Ok(())
    }

    /// Writes `text` from the words' edge, in as many lines as it takes.
    fn text(&mut self, text: &str, size: f32, weight: u16, ink: [u8; 3]) -> std::io::Result<()> {
        use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight};
        if text.trim().is_empty() {
            return Ok(());
        }
        let size = self.px(size);
        let left = self.px(WORDS);
        let wide = self.look.width as f32 - left - self.px(PAD);
        let attrs = Attrs::new()
            .family(Family::Name(crate::fonts::UI))
            .weight(Weight(weight));
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * LINE));
        buffer.set_size(&mut self.fonts, Some(wide), None);
        buffer.set_text(
            &mut self.fonts,
            text.trim_end(),
            &attrs,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        for run in buffer.layout_runs() {
            self.room(run.line_height)?;
            let baseline = self.y + run.line_y - run.line_top;
            for glyph in run.glyphs {
                self.glyph(glyph, (left, baseline), ink);
            }
            self.y += run.line_height;
        }
        Ok(())
    }

    fn glyph(&mut self, glyph: &cosmic_text::LayoutGlyph, at: (f32, f32), ink: [u8; 3]) {
        use cosmic_text::SwashContent;
        let physical = glyph.physical(at, 1.0);
        let Some(drawn) = self
            .glyphs
            .get_image_uncached(&mut self.fonts, physical.cache_key)
        else {
            return;
        };
        let left = i64::from(physical.x) + i64::from(drawn.placement.left);
        let top = i64::from(physical.y) - i64::from(drawn.placement.top);
        let wide = drawn.placement.width as usize;
        for index in 0..wide * drawn.placement.height as usize {
            let (colour, alpha) = match drawn.content {
                SwashContent::Mask => (ink, drawn.data[index]),
                SwashContent::Color | SwashContent::SubpixelMask => {
                    let from = &drawn.data[index * 4..index * 4 + 4];
                    if matches!(drawn.content, SwashContent::Color) {
                        ([from[0], from[1], from[2]], from[3])
                    } else {
                        (ink, from[0])
                    }
                }
            };
            let (x, y) = ((index % wide) as i64, (index / wide) as i64);
            self.over(left + x, top + y, colour, f32::from(alpha) / 255.0);
        }
    }

    /// Lays a colour over the page's pixel at `x`, `y`, if it's on it.
    fn over(&mut self, x: i64, y: i64, colour: [u8; 3], alpha: f32) {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return;
        };
        let Some(pixel) = self.page.get_pixel_mut_checked(x, y) else {
            return;
        };
        for (under, over) in pixel.0.iter_mut().zip(colour) {
            let before = f32::from(*under);
            *under = (before + (f32::from(over) - before) * alpha).round() as u8;
        }
    }

    /// Draws `picture` at `at`, `size` large, in a circle when it's `round`.
    fn picture(&mut self, picture: &Picture, size: (u32, u32), at: (i64, i64), round: bool) {
        let pixels = crate::pictures::straight_pixels(picture);
        let Some(whole) =
            image::RgbaImage::from_raw(picture.width, picture.height, pixels.into_owned())
        else {
            return;
        };
        let filter = image::imageops::FilterType::CatmullRom;
        let fitted = image::imageops::resize(&whole, size.0, size.1, filter);
        let radius = size.0 as f32 / 2.0;
        for (x, y, pixel) in fitted.enumerate_pixels() {
            let [red, green, blue, alpha] = pixel.0;
            let inside = if round {
                let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
                (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
            } else {
                1.0
            };
            self.over(
                at.0 + i64::from(x),
                at.1 + i64::from(y),
                [red, green, blue],
                f32::from(alpha) / 255.0 * inside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(author: &str, at: u64, text: &str) -> Said {
        Said {
            sender: author.into(),
            author: author.into(),
            colour: Some(0x00ff_8800),
            at,
            text: text.into(),
            avatar: None,
            pictures: Vec::new(),
            files: Vec::new(),
        }
    }

    /// The rows of `picture` with anything on its ground.
    fn inked(picture: &RgbImage) -> Vec<u32> {
        let ground = *picture.get_pixel(0, 0);
        (0..picture.height())
            .filter(|&y| (0..picture.width()).any(|x| *picture.get_pixel(x, y) != ground))
            .collect()
    }

    /// A few messages make one picture that ends with them, inside its
    /// edges; one soon after another of the same author has no name again.
    #[test]
    fn a_few_messages_make_one_picture() {
        crate::tests::install_fonts();
        let folder = tempfile::tempdir().expect("a folder");
        let tall = |name: &str, said: &[Said]| {
            let path = folder.path().join(name);
            write(said, Kind::Picture, &path).expect("written");
            let picture = image::open(&path).expect("a PNG").into_rgb8();
            assert_eq!(picture.width(), 1200);
            let rows = inked(&picture);
            assert!(!rows.is_empty(), "its words are there");
            assert!(rows.last() < Some(&(picture.height() - 10)));
            let ground = *picture.get_pixel(0, 0);
            assert!((0..picture.height()).all(|y| *picture.get_pixel(1199, y) == ground));
            picture.height()
        };
        let long = "word ".repeat(200);
        let one = tall("one.png", &[line("Ada", 100, "Hello")]);
        let same = [line("Ada", 100, "Hello"), line("Ada", 160, "again")];
        let other = [line("Ada", 100, "Hello"), line("Bob", 160, "again")];
        let (same, other) = (tall("same.png", &same), tall("other.png", &other));
        assert!(one < same && same < other, "{one} {same} {other}");
        assert!(tall("long.png", &[line("Ada", 100, &long)]) > other);
        assert_eq!(std::fs::read_dir(folder.path()).expect("read").count(), 4);
    }

    /// More messages than a sheet holds go on over others: a PDF's pages, or
    /// pictures beside the first.
    #[test]
    fn many_messages_go_on_over_more_pages() {
        crate::tests::install_fonts();
        let folder = tempfile::tempdir().expect("a folder");
        let said: Vec<Said> = (0..60)
            .map(|at| line("Ada", at * 3600, "One line of a long talk."))
            .collect();
        let path = folder.path().join("talk.pdf");
        write(&said, Kind::Pdf, &path).expect("written");
        let bytes = std::fs::read(&path).expect("read");
        let (_, pages) = backcord_core::chat::pdf_pages(bytes).expect("a PDF");
        assert!(pages > 1, "{pages}");
        let said: Vec<Said> = (0..120)
            .map(|at| line("Ada", at * 3600, "One line of a long talk."))
            .collect();
        let path = folder.path().join("talk.png");
        write(&said, Kind::Picture, &path).expect("written");
        assert!(folder.path().join("talk (2).png").exists());
    }

    /// A picture sent is drawn in its place, its colours kept.
    #[test]
    fn a_sent_picture_is_drawn() {
        crate::tests::install_fonts();
        let folder = tempfile::tempdir().expect("a folder");
        let mut said = line("Ada", 100, "Look");
        said.pictures.push(Arc::new(Picture {
            width: 20,
            height: 10,
            rgba: chat::Pixels::new(20, 10, [0, 200, 0, 255].repeat(200)),
            animation: None,
        }));
        let path = folder.path().join("look.png");
        write(&[said], Kind::Picture, &path).expect("written");
        let picture = image::open(&path).expect("a PNG").into_rgb8();
        let green = |pixel: &Rgb<u8>| pixel.0[1] > 190 && pixel.0[0] < 10 && pixel.0[2] < 10;
        assert!(picture.pixels().any(green));
    }
}
