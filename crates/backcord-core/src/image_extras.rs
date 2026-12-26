//! What the "image_extras" plug-ins of the window (`image_extras.rs` there) need of the core,
//! each off until the window turns it on: More Image Formats draws an SVG,
//! BMP, ICO or TIFF attachment for its card; GIF Provider asks Tenor or
//! Giphy for the GIF picker's GIFs, with the person's own key and nothing
//! of the account; Fake Messages keeps messages, reactions and tags that
//! show only here, until BACKCORD closes; Image Markup crops a picture
//! and draws on it before it's sent.

use std::sync::Arc;

use crate::chat::{ChatMessage, Picture};
use crate::shared::Shared;

static ODD_IMAGES: Shared<bool> = Shared::<bool>::new(false);

/// More Image Formats: an SVG, BMP, ICO or TIFF file's card draws it.
pub fn set_odd_images(on: bool) {
    ODD_IMAGES.store(on);
}

pub fn odd_images() -> bool {
    ODD_IMAGES.load()
}

/// The largest file More Image Formats downloads to draw.
pub const ODD_IMAGE_LIMIT: u64 = 16 * 1024 * 1024;
/// The most pixels across or down it's drawn at.
const ODD_IMAGE_SIDE: u32 = 1600;

/// The format More Image Formats reads a file as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OddImage {
    Svg,
    Bmp,
    Ico,
    Tiff,
}

/// Which of them a file of this name is, by its extension.
pub fn odd_image_kind(name: &str) -> Option<OddImage> {
    let (_, extension) = name.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "svg" => OddImage::Svg,
        "bmp" | "dib" => OddImage::Bmp,
        "ico" | "cur" => OddImage::Ico,
        "tif" | "tiff" => OddImage::Tiff,
        _ => return None,
    })
}

/// Whether More Image Formats is on and draws a file of this name.
pub fn is_odd_image(name: &str) -> bool {
    odd_images() && odd_image_kind(name).is_some()
}

/// The file drawn, at most 1600 pixels across; none when it doesn't
/// read. An SVG is drawn by resvg, which runs no script, loads nothing
/// from the network or the disk, and leaves out its text.
pub fn odd_image(name: &str, bytes: &[u8]) -> Option<Picture> {
    let format = match odd_image_kind(name)? {
        OddImage::Svg => return odd_svg(bytes),
        OddImage::Bmp => image::ImageFormat::Bmp,
        OddImage::Ico => image::ImageFormat::Ico,
        OddImage::Tiff => image::ImageFormat::Tiff,
    };
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.limits(crate::decode_limits::sent());
    let decoded = reader.decode().ok()?;
    let small = if decoded.width() > ODD_IMAGE_SIDE || decoded.height() > ODD_IMAGE_SIDE {
        decoded.thumbnail(ODD_IMAGE_SIDE, ODD_IMAGE_SIDE)
    } else {
        decoded
    };
    let mut png = Vec::new();
    small
        .to_rgba8()
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    crate::chat::decode_picture(&png, ODD_IMAGE_SIDE, ODD_IMAGE_SIDE)
}

/// An SVG anyone sent: only what's in the file is drawn.
fn odd_svg(bytes: &[u8]) -> Option<Picture> {
    use resvg::usvg;
    // A picture it links to isn't loaded, from the disk or anywhere.
    let tree = usvg::Tree::from_data(bytes, &crate::decode_limits::svg()).ok()?;
    let size = tree.size();
    if size.width() <= 0.0 || size.height() <= 0.0 {
        return None;
    }
    // Small ones are drawn larger, up to 640 across, as they're made to scale.
    let side = ODD_IMAGE_SIDE as f32;
    let scale = (640.0 / size.width().max(size.height()))
        .max(1.0)
        .min(side / size.width())
        .min(side / size.height());
    let (width, height) = (
        ((size.width() * scale).round() as u32).max(1),
        ((size.height() * scale).round() as u32).max(1),
    );
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let png = pixmap.encode_png().ok()?;
    crate::chat::decode_picture(&png, ODD_IMAGE_SIDE, ODD_IMAGE_SIDE)
}

/// GIF Provider: who the GIF picker's GIFs come from in place of
/// Discord's own provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifProvider {
    Tenor,
    Giphy,
}

impl GifProvider {
    pub fn name(self) -> &'static str {
        match self {
            GifProvider::Tenor => "Tenor",
            GifProvider::Giphy => "Giphy",
        }
    }
}

/// What the picker asks a provider for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GifAsk<'a> {
    Search(&'a str),
    Trending,
    Categories,
    Suggest(&'a str),
}

#[cfg(not(feature = "test-fixtures"))]
static GIF_PROVIDER: std::sync::RwLock<Option<(GifProvider, String)>> =
    std::sync::RwLock::new(None);

#[cfg(feature = "test-fixtures")]
thread_local! {
    /// A test's own, on its thread: the others ask Discord's.
    static GIF_PROVIDER: std::cell::RefCell<Option<(GifProvider, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// GIF Provider's provider and the person's key for it; none while it's
/// off, Discord's is chosen, or no key is written.
pub fn set_gif_provider(provider: Option<(GifProvider, String)>) {
    let provider = provider.filter(|(_, key)| !key.trim().is_empty());
    #[cfg(not(feature = "test-fixtures"))]
    {
        *GIF_PROVIDER
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = provider;
    }
    #[cfg(feature = "test-fixtures")]
    GIF_PROVIDER.with(|kept| *kept.borrow_mut() = provider);
}

pub fn gif_provider() -> Option<(GifProvider, String)> {
    #[cfg(not(feature = "test-fixtures"))]
    {
        GIF_PROVIDER
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    #[cfg(feature = "test-fixtures")]
    GIF_PROVIDER.with(|kept| kept.borrow().clone())
}

fn percent(text: &str) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Where a provider answers what's asked, with the person's key: Tenor's
/// v2 API and Giphy's v1, as each documents them.
pub fn gif_address(provider: GifProvider, key: &str, ask: GifAsk<'_>) -> String {
    let key = percent(key.trim());
    match provider {
        GifProvider::Tenor => {
            let base = "https://tenor.googleapis.com/v2";
            let tail = "&client_key=backcord&media_filter=tinygif,gif&limit=40";
            match ask {
                GifAsk::Search(query) => {
                    format!("{base}/search?key={key}&q={}{tail}", percent(query))
                }
                GifAsk::Trending => format!("{base}/featured?key={key}{tail}"),
                GifAsk::Categories => format!("{base}/categories?key={key}&type=featured"),
                GifAsk::Suggest(query) => format!(
                    "{base}/search_suggestions?key={key}&q={}&limit=5",
                    percent(query)
                ),
            }
        }
        GifProvider::Giphy => {
            let base = "https://api.giphy.com/v1/gifs";
            match ask {
                GifAsk::Search(query) => {
                    format!("{base}/search?api_key={key}&q={}&limit=40", percent(query))
                }
                GifAsk::Trending => format!("{base}/trending?api_key={key}&limit=40"),
                GifAsk::Categories => format!("{base}/categories?api_key={key}"),
                GifAsk::Suggest(query) => format!(
                    "{base}/search/tags?api_key={key}&q={}&limit=5",
                    percent(query)
                ),
            }
        }
    }
}

#[cfg(feature = "discord")]
mod provider {
    use backcord_discord::gifs::{Category, Gif, Trending};
    use serde_json::Value;

    use super::{GifAsk, GifProvider, gif_address};

    fn number(value: &Value) -> u32 {
        match value {
            Value::Number(number) => number
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            Value::String(text) => text.parse().unwrap_or(0),
            _ => 0,
        }
    }

    fn text(value: &Value) -> Option<String> {
        value
            .as_str()
            .filter(|text| text.starts_with("https://"))
            .map(str::to_owned)
    }

    fn id(value: &Value) -> Option<String> {
        match value {
            Value::String(id) => Some(id.clone()),
            Value::Number(id) => Some(id.to_string()),
            _ => None,
        }
    }

    fn tenor_gif(item: &Value) -> Option<Gif> {
        let formats = &item["media_formats"];
        let small = if formats["tinygif"]["url"].is_string() {
            &formats["tinygif"]
        } else {
            &formats["gif"]
        };
        let src = text(&small["url"])?;
        Some(Gif {
            id: id(&item["id"]),
            url: text(&item["itemurl"]).or_else(|| text(&item["url"]))?,
            gif_src: text(&formats["gif"]["url"]).unwrap_or_else(|| src.clone()),
            src,
            width: number(&small["dims"][0]),
            height: number(&small["dims"][1]),
        })
    }

    fn giphy_gif(item: &Value) -> Option<Gif> {
        let images = &item["images"];
        let small = &images["fixed_height"];
        let src = text(&small["webp"]).or_else(|| text(&small["url"]))?;
        Some(Gif {
            id: id(&item["id"]),
            url: text(&item["url"])?,
            gif_src: text(&images["original"]["url"]).unwrap_or_else(|| src.clone()),
            src,
            width: number(&small["width"]),
            height: number(&small["height"]),
        })
    }

    /// The GIFs of a search's or the trending ones' answer.
    pub fn gifs(provider: GifProvider, answer: &Value) -> Vec<Gif> {
        let (list, read): (&Value, fn(&Value) -> Option<Gif>) = match provider {
            GifProvider::Tenor => (&answer["results"], tenor_gif),
            GifProvider::Giphy => (&answer["data"], giphy_gif),
        };
        list.as_array()
            .into_iter()
            .flatten()
            .filter_map(read)
            .collect()
    }

    /// The picker's home, of the categories' answer.
    pub fn categories(provider: GifProvider, answer: &Value) -> Trending {
        let categories: Vec<Category> = match provider {
            GifProvider::Tenor => answer["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|tag| {
                    Some(Category {
                        name: tag["searchterm"].as_str()?.to_owned(),
                        src: text(&tag["image"])?,
                    })
                })
                .collect(),
            GifProvider::Giphy => answer["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|category| {
                    let images = &category["gif"]["images"];
                    Some(Category {
                        name: category["name"].as_str()?.to_owned(),
                        src: text(&images["fixed_height"]["url"])
                            .or_else(|| text(&images["original"]["url"]))?,
                    })
                })
                .collect(),
        };
        Trending {
            preview: categories.first().map(|first| Gif {
                url: first.src.clone(),
                src: first.src.clone(),
                gif_src: first.src.clone(),
                ..Gif::default()
            }),
            categories,
        }
    }

    /// The terms of a suggestions' answer.
    pub fn suggestions(provider: GifProvider, answer: &Value) -> Vec<String> {
        match provider {
            GifProvider::Tenor => answer["results"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|term| term.as_str().map(str::to_owned))
                .collect(),
            GifProvider::Giphy => answer["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|term| term["name"].as_str().map(str::to_owned))
                .collect(),
        }
    }

    /// What a provider answers: only the address goes, with the key and
    /// nothing of the Discord account.
    pub async fn ask(provider: GifProvider, key: &str, ask: GifAsk<'_>) -> Result<Value, String> {
        let address = gif_address(provider, key, ask);
        let bytes = backcord_discord::plugin_fetch::get(address).await?;
        serde_json::from_slice(&bytes).map_err(|_| format!("{} sent no answer.", provider.name()))
    }
}

#[cfg(feature = "discord")]
pub use provider::{
    ask as gif_ask, categories as gif_categories, gifs as gif_list, suggestions as gif_suggestions,
};

/// Fake Messages: what shows only here.
#[derive(Default)]
struct Fakes {
    /// Each fake message, the room it's in and the message it follows
    /// (none: the room's last).
    messages: Vec<(String, Option<String>, Arc<ChatMessage>)>,
    /// A message's reaction's count as shown: its item, the reaction's
    /// key, how many.
    reactions: Vec<(String, String, usize)>,
    /// The tag by a person's name: their id, its text.
    tags: Vec<(String, String)>,
    made: u64,
}

#[cfg(not(feature = "test-fixtures"))]
static FAKES: std::sync::Mutex<Option<Fakes>> = std::sync::Mutex::new(None);

#[cfg(feature = "test-fixtures")]
thread_local! {
    /// A test's own, on its thread.
    static FAKES: std::cell::RefCell<Option<Fakes>> = const { std::cell::RefCell::new(None) };
}

fn fakes<T>(with: impl FnOnce(&mut Fakes) -> T) -> T {
    #[cfg(not(feature = "test-fixtures"))]
    {
        let mut fakes = FAKES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        with(fakes.get_or_insert_with(Fakes::default))
    }
    #[cfg(feature = "test-fixtures")]
    FAKES.with(|fakes| with(fakes.borrow_mut().get_or_insert_with(Fakes::default)))
}

/// The start of a fake message's item, which no real one has.
pub const FAKE_ITEM: &str = "mq1-fake:";

/// Whether this is a fake message's item.
pub fn is_fake(item: &str) -> bool {
    item.starts_with(FAKE_ITEM)
}

/// A fake message in a room, after the message given (none: at the end,
/// whatever comes later), with a body, as the message `like` reads: its
/// author, avatar, colour and tag are that one's. A `notice`, it reads as
/// one of Discord's own lines instead ("{author} {body}").
pub fn add_fake_message(
    room: &str,
    after: Option<&str>,
    like: &ChatMessage,
    body: &str,
    notice: bool,
) -> String {
    fakes(|fakes| {
        fakes.made += 1;
        let item = format!("{FAKE_ITEM}{}", fakes.made);
        let timestamp = crate::clock::now_ms() / 1000;
        let message = ChatMessage {
            id: item.clone(),
            item: item.clone(),
            author: like.author.clone(),
            sender: like.sender.clone(),
            avatar: like.avatar.clone(),
            decoration: like.decoration.clone(),
            style: like.style.clone(),
            color: like.color,
            gradient: like.gradient,
            bot: like.bot,
            tag: like.tag.clone(),
            own: like.own,
            body: if notice {
                String::new()
            } else {
                body.to_owned()
            },
            formatted: !notice,
            time: crate::clock::time(timestamp),
            timestamp,
            notice: notice.then(|| crate::chat::Notice {
                kind: crate::chat::NoticeKind::Joined,
                text: body.to_owned(),
            }),
            ..ChatMessage::default()
        };
        fakes
            .messages
            .push((room.to_owned(), after.map(str::to_owned), Arc::new(message)));
        item
    })
}

/// A message's reaction shown this many times (0: as it really is).
pub fn set_fake_reaction(item: &str, key: &str, count: usize) {
    fakes(|fakes| {
        fakes
            .reactions
            .retain(|(known, reaction, _)| !(known == item && reaction == key));
        if count > 0 {
            fakes
                .reactions
                .push((item.to_owned(), key.to_owned(), count));
        }
    });
}

/// The tag by a person's name in chat (empty: their own again).
pub fn set_fake_tag(person: &str, text: &str) {
    fakes(|fakes| {
        fakes.tags.retain(|(known, _)| known != person);
        if !text.trim().is_empty() {
            fakes.tags.push((person.to_owned(), text.trim().to_owned()));
        }
    });
}

/// Takes a fake message away; whether it was one.
pub fn remove_fake(item: &str) -> bool {
    fakes(|fakes| {
        let before = fakes.messages.len();
        fakes
            .messages
            .retain(|(_, _, message)| message.item != item);
        fakes.reactions.retain(|(known, _, _)| known != item);
        fakes.messages.len() != before
    })
}

/// Every fake goes: how many there were.
pub fn clear_fakes() -> usize {
    fakes(|fakes| {
        let count = fakes.messages.len() + fakes.reactions.len() + fakes.tags.len();
        fakes.messages.clear();
        fakes.reactions.clear();
        fakes.tags.clear();
        count
    })
}

/// How many fakes there are.
pub fn fake_count() -> usize {
    fakes(|fakes| fakes.messages.len() + fakes.reactions.len() + fakes.tags.len())
}

/// The messages a room shows, with its fakes: none when there are none
/// to add, so nothing is copied. What's given may already have them: the
/// fake messages are taken out first, and a reaction's count is set, not
/// added to.
pub fn with_fakes(
    room: Option<&str>,
    messages: &Arc<Vec<Arc<ChatMessage>>>,
) -> Option<Arc<Vec<Arc<ChatMessage>>>> {
    let room = room?;
    fakes(|fakes| {
        let had = messages.iter().any(|message| is_fake(&message.item));
        let here = fakes.messages.iter().any(|(known, _, _)| known == room);
        let touched = |message: &ChatMessage| {
            fakes
                .reactions
                .iter()
                .any(|(item, _, _)| *item == message.item)
                || fakes
                    .tags
                    .iter()
                    .any(|(person, _)| *person == message.sender)
        };
        if !had && !here && !messages.iter().any(|message| touched(message)) {
            return None;
        }
        let mut shown: Vec<Arc<ChatMessage>> = Vec::with_capacity(messages.len() + 4);
        for message in messages.iter().filter(|message| !is_fake(&message.item)) {
            if touched(message) {
                let mut changed = ChatMessage::clone(message);
                for (item, key, count) in &fakes.reactions {
                    if *item != changed.item {
                        continue;
                    }
                    match changed.reactions.iter_mut().find(|known| known.key == *key) {
                        Some(reaction) => reaction.count = *count,
                        None => changed.reactions.push(crate::chat::Reaction {
                            key: key.clone(),
                            count: *count,
                            mine: false,
                            burst: 0,
                            burst_mine: false,
                            burst_colors: Vec::new(),
                        }),
                    }
                }
                if let Some((_, text)) = fakes
                    .tags
                    .iter()
                    .find(|(person, _)| *person == changed.sender)
                {
                    changed.tag = Some(crate::chat::ServerTag {
                        text: text.as_str().into(),
                        badge: None,
                        guild: None,
                    });
                }
                shown.push(Arc::new(changed));
            } else {
                shown.push(message.clone());
            }
            for (known, anchor, fake) in &fakes.messages {
                if known == room && anchor.as_deref() == Some(message.item.as_str()) {
                    shown.push(fake.clone());
                }
            }
        }
        // Those that follow a message no longer here, or none, close it.
        for (known, anchor, fake) in &fakes.messages {
            let placed = anchor.as_deref().is_some_and(|anchor| {
                // One that follows another fake closes it too.
                !is_fake(anchor) && messages.iter().any(|message| message.item == anchor)
            });
            if known == room && !placed {
                shown.push(fake.clone());
            }
        }
        Some(Arc::new(shown))
    })
}

/// Image Markup: what's drawn on a picture, each between two of its
/// corners as fractions of its sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The picture cut to this part: what follows is placed on the whole
    /// picture still.
    Crop,
    /// This part in mosaic, unreadable.
    Blur,
    /// A frame around this part.
    Frame,
    /// An arrow from the first corner to the second.
    Arrow,
}

/// One of them: where it starts and ends, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marked {
    pub mark: Mark,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub colour: [u8; 3],
}

impl Marked {
    /// Its corners in a picture this large: left, top, right, bottom,
    /// in order, inside the picture.
    fn corners(&self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let at = |share: f32, side: u32| -> u32 {
            ((share.clamp(0.0, 1.0) * side as f32).round() as u32).min(side)
        };
        let (x0, x1) = (at(self.from.0, width), at(self.to.0, width));
        let (y0, y1) = (at(self.from.1, height), at(self.to.1, height));
        (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
    }
}

/// How thick a frame's and an arrow's line is in a picture this large.
fn stroke(width: u32, height: u32) -> u32 {
    (width.max(height) / 200).clamp(3, 24)
}

fn mosaic(picture: &mut image::RgbaImage, (left, top, right, bottom): (u32, u32, u32, u32)) {
    let block = ((right - left).min(bottom - top) / 8).clamp(6, 64);
    let mut y = top;
    while y < bottom {
        let mut x = left;
        let down = (y + block).min(bottom);
        while x < right {
            let across = (x + block).min(right);
            let (mut sum, mut count) = ([0u64; 4], 0u64);
            for py in y..down {
                for px in x..across {
                    let pixel = picture.get_pixel(px, py).0;
                    for channel in 0..4 {
                        sum[channel] += u64::from(pixel[channel]);
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let mean = image::Rgba([
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                (sum[3] / count) as u8,
            ]);
            for py in y..down {
                for px in x..across {
                    picture.put_pixel(px, py, mean);
                }
            }
            x = across;
        }
        y = down;
    }
}

fn fill(
    picture: &mut image::RgbaImage,
    (left, top, right, bottom): (u32, u32, u32, u32),
    colour: [u8; 3],
) {
    let ink = image::Rgba([colour[0], colour[1], colour[2], 255]);
    for y in top..bottom.min(picture.height()) {
        for x in left..right.min(picture.width()) {
            picture.put_pixel(x, y, ink);
        }
    }
}

/// A line this thick between two points, by each nearby pixel's distance
/// from it.
fn line(
    picture: &mut image::RgbaImage,
    from: (f32, f32),
    to: (f32, f32),
    thick: f32,
    colour: [u8; 3],
) {
    let ink = image::Rgba([colour[0], colour[1], colour[2], 255]);
    let half = thick / 2.0;
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let left = (from.0.min(to.0) - half).floor().clamp(0.0, width) as u32;
    let right = (from.0.max(to.0) + half).ceil().clamp(0.0, width) as u32;
    let top = (from.1.min(to.1) - half).floor().clamp(0.0, height) as u32;
    let bottom = (from.1.max(to.1) + half).ceil().clamp(0.0, height) as u32;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx * dx + dy * dy;
    for y in top..bottom {
        for x in left..right {
            let (px, py) = (x as f32 + 0.5 - from.0, y as f32 + 0.5 - from.1);
            let along = if length > 0.0 {
                ((px * dx + py * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (ox, oy) = (px - dx * along, py - dy * along);
            if ox * ox + oy * oy <= half * half {
                picture.put_pixel(x, y, ink);
            }
        }
    }
}

/// The picture with the marks drawn on it in order, then cut to the last
/// Crop among them.
pub fn marked(mut picture: image::RgbaImage, marks: &[Marked]) -> image::RgbaImage {
    let (width, height) = picture.dimensions();
    let thick = stroke(width, height);
    for marked in marks {
        let corners = marked.corners(width, height);
        let (left, top, right, bottom) = corners;
        match marked.mark {
            Mark::Crop => {}
            Mark::Blur => {
                if right > left && bottom > top {
                    mosaic(&mut picture, corners);
                }
            }
            Mark::Frame => {
                let colour = marked.colour;
                fill(
                    &mut picture,
                    (left, top, right, (top + thick).min(bottom)),
                    colour,
                );
                fill(
                    &mut picture,
                    (left, bottom.saturating_sub(thick).max(top), right, bottom),
                    colour,
                );
                fill(
                    &mut picture,
                    (left, top, (left + thick).min(right), bottom),
                    colour,
                );
                fill(
                    &mut picture,
                    (right.saturating_sub(thick).max(left), top, right, bottom),
                    colour,
                );
            }
            Mark::Arrow => {
                let point = |(x, y): (f32, f32)| {
                    (
                        x.clamp(0.0, 1.0) * width as f32,
                        y.clamp(0.0, 1.0) * height as f32,
                    )
                };
                let (from, to) = (point(marked.from), point(marked.to));
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let length = dx.hypot(dy);
                if length < 1.0 {
                    continue;
                }
                let thick = thick as f32;
                line(&mut picture, from, to, thick, marked.colour);
                // Its head: two strokes back from the tip, 30 degrees apart.
                let head = (thick * 5.0).min(length * 0.6);
                let (ux, uy) = (dx / length, dy / length);
                for turn in [std::f32::consts::FRAC_PI_6, -std::f32::consts::FRAC_PI_6] {
                    let (sin, cos) = turn.sin_cos();
                    let back = (
                        to.0 - head * (ux * cos - uy * sin),
                        to.1 - head * (ux * sin + uy * cos),
                    );
                    line(&mut picture, to, back, thick, marked.colour);
                }
            }
        }
    }
    match marks.iter().rev().find(|marked| marked.mark == Mark::Crop) {
        Some(crop) => {
            let (left, top, right, bottom) = crop.corners(width, height);
            if right > left && bottom > top {
                image::imageops::crop_imm(&picture, left, top, right - left, bottom - top)
                    .to_image()
            } else {
                picture
            }
        }
        None => picture,
    }
}

/// The picture in a file, to draw on; none when it isn't one BACKCORD
/// reads.
pub fn open_picture(path: &std::path::Path) -> Option<image::RgbaImage> {
    use crate::decode_limits;
    use image::ImageDecoder as _;
    let bytes = std::fs::read(path).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(decode_limits::own());
    let mut decoder = reader.into_decoder().ok()?;
    // The decoder's limits don't count the picture made from it below.
    if decoder.total_bytes() > decode_limits::OWN_BYTES {
        return None;
    }
    // Saved without its EXIF, a phone's photo has to be turned here.
    let orientation = decoder.orientation().ok();
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Some(picture.to_rgba8())
}

/// How a picture is turned before it's drawn on: mirrored left to right,
/// if it is, then turned clockwise by so many quarters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub flipped: bool,
    pub quarters: u8,
}

impl Turn {
    /// A quarter further clockwise.
    pub fn rotated(self) -> Self {
        Self {
            quarters: (self.quarters + 1) % 4,
            ..self
        }
    }

    /// Mirrored left to right as it shows now.
    pub fn flipped(self) -> Self {
        Self {
            flipped: !self.flipped,
            quarters: (4 - self.quarters) % 4,
        }
    }
}

impl Marked {
    /// Where it is once the picture under it is turned a quarter clockwise.
    pub fn rotated(self) -> Self {
        let turn = |(x, y): (f32, f32)| (1.0 - y, x);
        Self {
            from: turn(self.from),
            to: turn(self.to),
            ..self
        }
    }

    /// Where it is once the picture under it is mirrored left to right.
    pub fn flipped(self) -> Self {
        let turn = |(x, y): (f32, f32)| (1.0 - x, y);
        Self {
            from: turn(self.from),
            to: turn(self.to),
            ..self
        }
    }
}

/// A picture open in Image Markup.
pub struct Sheet(image::RgbaImage);

impl std::fmt::Debug for Sheet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Sheet({}x{})", self.0.width(), self.0.height())
    }
}

impl Sheet {
    pub fn open(path: &std::path::Path) -> Option<Self> {
        open_picture(path).map(Self)
    }

    /// A blank one, for the tests.
    pub fn blank(width: u32, height: u32) -> Self {
        Self(image::RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([255, 255, 255, 255]),
        ))
    }

    /// A copy at most this many pixels across and down.
    pub fn fitted(&self, side: u32) -> Self {
        if self.0.width() <= side && self.0.height() <= side {
            return Self(self.0.clone());
        }
        Self(image::imageops::thumbnail(
            &self.0,
            (u64::from(self.0.width()) * u64::from(side)
                / u64::from(self.0.width().max(self.0.height())))
            .max(1) as u32,
            (u64::from(self.0.height()) * u64::from(side)
                / u64::from(self.0.width().max(self.0.height())))
            .max(1) as u32,
        ))
    }

    /// A copy turned.
    pub fn turned(&self, turn: Turn) -> Self {
        Self(self.0.clone()).into_turned(turn)
    }

    /// It turned, with no copy made of a large one that isn't.
    pub fn into_turned(self, turn: Turn) -> Self {
        use image::imageops;
        let mut picture = self.0;
        if turn.flipped {
            imageops::flip_horizontal_in_place(&mut picture);
        }
        Self(match turn.quarters % 4 {
            1 => imageops::rotate90(&picture),
            2 => imageops::rotate180(&picture),
            3 => imageops::rotate270(&picture),
            _ => picture,
        })
    }

    /// It with the marks drawn, and cut to the last Crop.
    pub fn with(self, marks: &[Marked]) -> Self {
        Self(marked(self.0, marks))
    }

    pub fn size(&self) -> (u32, u32) {
        self.0.dimensions()
    }

    /// Its pixels, as RGBA.
    pub fn rgba(self) -> Vec<u8> {
        self.0.into_raw()
    }

    /// Written as a PNG in a folder of its own under this one: where.
    pub fn save(&self, folder: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
        write_marked(&self.0, folder, name)
    }
}

/// The picture written as a PNG in a folder of its own under this one,
/// named after the file it came from: where.
pub fn write_marked(
    picture: &image::RgbaImage,
    folder: &std::path::Path,
    name: &str,
) -> Option<std::path::PathBuf> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let stem: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_ ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    let folder = folder.join(format!("{:x}", crate::clock::now_ms()));
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(format!(
        "{}.png",
        if stem.trim().is_empty() {
            "image"
        } else {
            stem.trim()
        }
    ));
    picture
        .save_with_format(&path, image::ImageFormat::Png)
        .ok()?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_larger_than_the_drawing_tool_takes_isnt_opened() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("wide.png");
        let most = crate::decode_limits::OWN_SIDE;
        image::GrayImage::new(most, 1).save(&path).unwrap();
        assert_eq!(open_picture(&path).unwrap().dimensions(), (most, 1));
        image::GrayImage::new(most + 1, 1).save(&path).unwrap();
        assert!(open_picture(&path).is_none());
    }

    /// A picture turned with its marks shows as the marked picture turned.
    #[test]
    fn marks_turn_with_the_picture_under_them() {
        let mut picture = image::RgbaImage::from_pixel(40, 20, image::Rgba([255; 4]));
        picture.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
        let sheet = Sheet(picture);
        let crop = Marked {
            mark: Mark::Crop,
            from: (0.0, 0.0),
            to: (0.25, 0.5),
            colour: [0; 3],
        };
        let corner = |sheet: &Sheet, x, y| sheet.0.get_pixel(x, y).0[0];
        let turned = sheet
            .turned(Turn::default().rotated())
            .with(&[crop.rotated()]);
        assert_eq!(turned.size(), (10, 10));
        assert_eq!(corner(&turned, 9, 0), 1, "the top left goes top right");
        let flipped = sheet
            .turned(Turn::default().rotated().flipped())
            .with(&[crop.rotated().flipped()]);
        assert_eq!(flipped.size(), (10, 10));
        assert_eq!(corner(&flipped, 0, 0), 1, "mirrored as it showed");
        // Four quarters, or two mirrors, are none.
        let round = (0..4).fold(Turn::default(), |turn, _| turn.rotated());
        assert_eq!(round, Turn::default());
        assert_eq!(round.rotated().flipped().flipped(), round.rotated());
    }

    #[test]
    fn odd_images_are_told_by_their_names() {
        assert_eq!(odd_image_kind("logo.SVG"), Some(OddImage::Svg));
        assert_eq!(odd_image_kind("scan.tiff"), Some(OddImage::Tiff));
        assert_eq!(odd_image_kind("favicon.ico"), Some(OddImage::Ico));
        assert_eq!(odd_image_kind("old.bmp"), Some(OddImage::Bmp));
        assert_eq!(odd_image_kind("cat.png"), None);
        assert_eq!(odd_image_kind("svg"), None);
    }

    #[test]
    fn an_svg_and_a_bmp_are_drawn() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let drawn = odd_image("a.svg", svg).expect("drawn");
        assert_eq!((drawn.width, drawn.height), (640, 320), "scaled up");
        let mut bmp = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([0, 255, 0, 255]))
            .write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp)
            .expect("a bmp");
        let drawn = odd_image("a.bmp", &bmp).expect("drawn");
        assert_eq!((drawn.width, drawn.height), (3, 2));
        let mut tiff = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut tiff),
                image::ImageFormat::Tiff,
            )
            .expect("a tiff");
        assert!(odd_image("a.tif", &tiff).is_some());
        assert!(odd_image("a.svg", b"not an svg").is_none());
        assert!(odd_image("a.png", &bmp).is_none(), "not one of them");
    }

    #[test]
    fn a_provider_is_asked_with_the_key_alone() {
        assert_eq!(
            gif_address(GifProvider::Tenor, " k1 ", GifAsk::Search("cat nap")),
            "https://tenor.googleapis.com/v2/search?key=k1&q=cat%20nap&client_key=backcord&media_filter=tinygif,gif&limit=40"
        );
        assert_eq!(
            gif_address(GifProvider::Giphy, "k2", GifAsk::Suggest("a&b")),
            "https://api.giphy.com/v1/gifs/search/tags?api_key=k2&q=a%26b&limit=5"
        );
    }

    #[cfg(feature = "discord")]
    #[test]
    fn providers_answers_are_read() {
        let tenor = serde_json::json!({"results": [{
            "id": "77", "itemurl": "https://tenor.com/view/cat-77",
            "media_formats": {
                "tinygif": {"url": "https://media.tenor.com/a/tiny.gif", "dims": [220, 124]},
                "gif": {"url": "https://media.tenor.com/a/full.gif", "dims": [498, 280]}
            }
        }, {"id": "78"}]});
        let gifs = gif_list(GifProvider::Tenor, &tenor);
        assert_eq!(gifs.len(), 1);
        assert_eq!(gifs[0].url, "https://tenor.com/view/cat-77");
        assert_eq!(gifs[0].src, "https://media.tenor.com/a/tiny.gif");
        assert_eq!(gifs[0].gif_src, "https://media.tenor.com/a/full.gif");
        assert_eq!((gifs[0].width, gifs[0].height), (220, 124));
        let giphy = serde_json::json!({"data": [{
            "id": "abc", "url": "https://giphy.com/gifs/cat-abc",
            "images": {
                "fixed_height": {"url": "https://media1.giphy.com/media/abc/200.gif",
                    "webp": "https://media1.giphy.com/media/abc/200.webp", "width": "356", "height": "200"},
                "original": {"url": "https://media1.giphy.com/media/abc/giphy.gif"}
            }
        }]});
        let gifs = gif_list(GifProvider::Giphy, &giphy);
        assert_eq!(gifs[0].src, "https://media1.giphy.com/media/abc/200.webp");
        assert_eq!((gifs[0].width, gifs[0].height), (356, 200));
        let home = gif_categories(
            GifProvider::Tenor,
            &serde_json::json!({"tags": [{"searchterm": "happy", "image": "https://media.tenor.com/h.gif"}]}),
        );
        assert_eq!(home.categories[0].name, "happy");
        assert!(home.preview.is_some());
        assert_eq!(
            gif_suggestions(
                GifProvider::Giphy,
                &serde_json::json!({"data": [{"name": "cat nap"}]})
            ),
            ["cat nap"]
        );
        assert_eq!(
            gif_suggestions(
                GifProvider::Tenor,
                &serde_json::json!({"results": ["cat", "cats"]})
            ),
            ["cat", "cats"]
        );
    }

    fn said(item: &str, sender: &str) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            id: item.into(),
            item: item.into(),
            author: sender.to_uppercase(),
            sender: sender.into(),
            body: "hello".into(),
            ..ChatMessage::default()
        })
    }

    #[test]
    fn fakes_show_only_where_they_were_put_and_go() {
        clear_fakes();
        let real = Arc::new(vec![said("e:1", "ann"), said("e:2", "bob")]);
        assert!(with_fakes(Some("room"), &real).is_none(), "nothing to add");
        let fake = add_fake_message("room", Some("e:1"), &real[1], "I owe you 5", false);
        let note = add_fake_message("room", None, &real[0], "left the group.", true);
        set_fake_reaction("e:2", "👍", 12);
        set_fake_tag("ann", "BOSS");
        let shown = with_fakes(Some("room"), &real).expect("fakes");
        let items: Vec<&str> = shown.iter().map(|message| message.item.as_str()).collect();
        assert_eq!(items, ["e:1", fake.as_str(), "e:2", note.as_str()]);
        assert_eq!(shown[1].author, "BOB");
        assert_eq!(shown[1].body, "I owe you 5");
        assert!(shown[3].notice.is_some());
        assert_eq!(shown[2].reactions[0].count, 12);
        assert_eq!(shown[0].tag.as_ref().map(|tag| &*tag.text), Some("BOSS"));
        // Given what it made, it makes the same.
        let again = with_fakes(Some("room"), &shown).expect("fakes");
        assert_eq!(again.len(), 4);
        assert_eq!(again[2].reactions[0].count, 12);
        // Another room has the tag and nothing else.
        let other = with_fakes(Some("other"), &real).expect("the tag");
        assert_eq!(other.len(), 2);
        assert!(remove_fake(&fake));
        assert!(!remove_fake("e:1"));
        assert_eq!(clear_fakes(), 3);
        assert!(with_fakes(Some("room"), &real).is_none());
        // What was shown with fakes loses them.
        assert_eq!(with_fakes(Some("room"), &shown).expect("cleaned").len(), 2);
    }

    #[test]
    fn marks_are_drawn_and_the_picture_cut() {
        let white = image::Rgba([255, 255, 255, 255]);
        let mut picture = image::RgbaImage::from_pixel(200, 100, white);
        picture.put_pixel(150, 50, image::Rgba([0, 0, 0, 255]));
        let red = [255, 0, 0];
        let mark = |mark, from, to| Marked {
            mark,
            from,
            to,
            colour: red,
        };
        let out = marked(
            picture,
            &[
                mark(Mark::Frame, (0.0, 0.0), (0.5, 1.0)),
                mark(Mark::Blur, (0.6, 0.2), (0.9, 0.8)),
                mark(Mark::Arrow, (0.1, 0.75), (0.4, 0.75)),
                mark(Mark::Crop, (1.0, 1.0), (0.0, 0.5)),
            ],
        );
        assert_eq!(out.dimensions(), (200, 50), "cut to the lower half");
        // The frame's left edge, and the arrow's shaft.
        assert_eq!(out.get_pixel(1, 10).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(50, 25).0, [255, 0, 0, 255]);
        // The black point is spread into its block: no longer black.
        let blurred = out.get_pixel(150, 0).0;
        assert!(blurred[0] > 200 && blurred[0] < 255, "{blurred:?}");
        assert_eq!(out.get_pixel(190, 40).0, [255, 255, 255, 255]);
    }
}
