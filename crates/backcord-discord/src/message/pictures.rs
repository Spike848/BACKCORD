//! A message's files, and the addresses and sizes their pictures show at.

use super::*;

/// The attachment flag that marks a spoiler.
pub(crate) const IS_SPOILER: u64 = 1 << 3;
/// The attachment and embed flags of media Discord marked as sexual, gore
/// and self-harm:
/// <https://docs.discord.food/resources/message#attachment-flags>.
const CONTAINS_EXPLICIT_MEDIA: u64 = 1 << 4;
const CONTAINS_GORE: u64 = 1 << 6;
const CONTAINS_SELF_HARM: u64 = 1 << 7;
/// The flag of an attachment, or an embed's picture, that moves.
const IS_ANIMATED: u64 = 1 << 5;

/// Whether an attachment or an embed's picture moves: Discord marks it
/// animated, or it's a GIF.
/// Whether a file plays in BACKCORD's player, as Discord's own plays it:
/// one Discord types as an MP4, QuickTime, WebM or Matroska video, or, typed
/// as nothing or only as bytes, one named so (`.mp4`, `.m4v`, `.mov`,
/// `.webm`, `.mkv`, in any case). Other videos, such as an AVI, are files.
pub(crate) fn plays_as_video(content_type: Option<&str>, name: &str) -> bool {
    let kind = content_type
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match kind.as_str() {
        "video/mp4" | "video/quicktime" | "video/webm" | "video/x-matroska" | "video/matroska"
        | "video/x-m4v" => true,
        "" | "application/octet-stream" | "binary/octet-stream" => name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .is_some_and(|extension| {
                matches!(extension.as_str(), "mp4" | "m4v" | "mov" | "webm" | "mkv")
            }),
        _ => false,
    }
}

pub(crate) fn animated(media: &Value) -> bool {
    media["flags"].as_u64().unwrap_or_default() & IS_ANIMATED != 0
        || media["content_type"].as_str() == Some("image/gif")
}

/// What Discord marked a picture or video as showing, in its `flags` or
/// its embed's.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Sensitive {
    pub sexual: bool,
    pub gore: bool,
    pub self_harm: bool,
}

impl Sensitive {
    /// The marks of an attachment, an embed or an unfurled media item.
    pub(crate) fn of(value: &Value) -> Self {
        let flags = value["flags"].as_u64().unwrap_or_default();
        Self {
            sexual: flags & CONTAINS_EXPLICIT_MEDIA != 0,
            gore: flags & CONTAINS_GORE != 0,
            self_harm: flags & CONTAINS_SELF_HARM != 0,
        }
    }

    /// Whether Discord marked it at all.
    pub fn any(self) -> bool {
        self.sexual || self.gore || self.self_harm
    }

    /// What either of the two says.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            sexual: self.sexual || other.sexual,
            gore: self.gore || other.gore,
            self_harm: self.self_harm || other.self_harm,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Attachment {
    pub name: String,
    pub size: Option<u64>,
    pub url: Arc<str>,
    pub image: bool,
    /// The image's width and height.
    pub dimensions: Option<(u32, u32)>,
    /// The image scaled down by Discord's media proxy, for previews.
    pub preview_url: Option<String>,
    /// The image scaled down to fit the viewer, by the same proxy.
    pub view_url: Option<String>,
    /// A still picture to show when the preview, a video, can't be shown:
    /// a Tenor or Giphy GIF's first frame.
    #[serde(default)]
    pub still_url: Option<String>,
    /// A tiny blurred copy to show while the preview comes: a thumbhash, in
    /// base64.
    #[serde(default)]
    pub placeholder: Option<String>,
    /// The size its preview shows at, which is fetched at more of the
    /// display's pixels.
    #[serde(default)]
    pub shown_size: Option<(u32, u32)>,
    /// A video that plays in place of the picture, which is its poster: an
    /// attached video, or a link's through the media proxy.
    #[serde(default)]
    pub video_url: Option<String>,
    /// The address a GIF or moving picture linked on its own was sent as,
    /// which Discord's client keeps it among the favourites by: a GIF's page,
    /// or the picture's own address.
    #[serde(default, alias = "page_url")]
    pub link_url: Option<Arc<str>>,
    /// It moves: Discord marks it animated, or it's a GIF.
    #[serde(default)]
    pub animated: bool,
    pub shown: Shown,
    /// Marked as a spoiler: by a name starting `SPOILER_`, or by its flags.
    pub spoiler: bool,
    /// What Discord marked it as showing, which the account's content
    /// filters cover.
    #[serde(default)]
    pub sensitive: Sensitive,
    /// Its alt text, which a screen reader reads in place of the picture.
    #[serde(default)]
    pub description: Option<String>,
}

impl Attachment {
    /// Asks for its pictures at the display's scale now, when that's sharper
    /// than they were asked for at: the preview's address before and after,
    /// when it changed.
    pub fn sharpen(&mut self) -> Option<(String, String)> {
        let (width, height) = self.dimensions?;
        if !self.animated
            && let Some(view) = &mut self.view_url
            && let Some(size) = fit_in(
                (u64::from(width), u64::from(height)),
                at_scale((VIEW_WIDTH, VIEW_HEIGHT)),
            )
            && let Some(sharper) = asked_larger(view, size)
        {
            *view = sharper;
        }
        // Small ones are asked for at twice the size they show at already.
        let shown = self.shown_size?;
        let small = match self.shown {
            Shown::Thumbnail(_) | Shown::Sticker => true,
            Shown::Component(_) => {
                u64::from(shown.0.max(shown.1)) <= crate::components::THUMBNAIL_SIZE
            }
            Shown::Message | Shown::Embed(_) | Shown::Poster(_) => false,
        };
        if small {
            return None;
        }
        let across = f64::from(shown.0) / f64::from(width.max(1));
        let down = f64::from(shown.1) / f64::from(height.max(1));
        let scale = (across.max(down) * picture_scale()).min(1.0);
        let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        let preview = self.preview_url.as_mut()?;
        let sharper = asked_larger(preview, (side(width), side(height)))?;
        Some((std::mem::replace(preview, sharper.clone()), sharper))
    }
}

/// `url`, as [`scaled_url`] made it, asking for `width` by `height` instead,
/// when that's larger by more than rounding.
fn asked_larger(url: &str, (width, height): (u32, u32)) -> Option<String> {
    let (start, size) = url.rsplit_once("width=")?;
    let (across, down) = size.split_once("&height=")?;
    let across: u32 = across.parse().ok()?;
    let down: u32 = down.parse().ok()?;
    (width > across + 2 || height > down + 2)
        .then(|| format!("{start}width={width}&height={height}"))
}

/// Where a message's picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shown {
    /// With the message's attached files and images.
    #[default]
    Message,
    /// Large, in the embed at this index.
    Embed(usize),
    /// Small, beside the text of the embed at this index.
    Thumbnail(usize),
    /// Large, as the poster of the video embed at this index.
    Poster(usize),
    /// On its own, without a frame: a sticker.
    Sticker,
    /// In the component row with this slot: [`crate::components::Row::Media`]
    /// or a section's thumbnail.
    Component(usize),
}

/// The size BACKCORD shows image previews at, at most: Discord's own cap for
/// an attached picture, scaled by its aspect ratio.
pub const PREVIEW_WIDTH: u64 = 550;
pub const PREVIEW_HEIGHT: u64 = 400;

/// The image viewer's largest size.
pub const VIEW_WIDTH: u64 = 1920;
pub const VIEW_HEIGHT: u64 = 1200;

/// How many of the display's pixels a preview has for each it shows at, in
/// quarters: see [`set_picture_scale`].
static PICTURE_SCALE: AtomicU32 = AtomicU32::new(4);

/// Has the previews of messages read from now on asked for at `scale` times
/// the size they show at, the display's scale and the zoom, as Discord's
/// client asks. Rounded up to a quarter, so few sizes of a picture are kept,
/// and at most 2, which bounds their memory.
pub fn set_picture_scale(scale: f32) {
    let quarters = (scale * 4.0).ceil().clamp(4.0, 8.0) as u32;
    PICTURE_SCALE.store(quarters, Relaxed);
}

/// The scale previews are asked for at.
pub fn picture_scale() -> f64 {
    f64::from(PICTURE_SCALE.load(Relaxed)) / 4.0
}

/// The thumbhash Discord sent with a picture, in the one version there is.
pub(crate) fn placeholder(media: &Value) -> Option<String> {
    media["placeholder"]
        .as_str()
        .filter(|hash| media["placeholder_version"] == 1 && hash.len() <= 64)
        .map(str::to_owned)
}

/// Alt text Discord gave a picture or file, when it has any.
pub(crate) fn alt_text(description: &Value) -> Option<String> {
    description
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A picture's size fitted into `max_width` by `max_height`, never enlarged,
/// when Discord gave its size.
pub(crate) fn fitted(media: &Value, max_width: u64, max_height: u64) -> Option<(u32, u32)> {
    fit_in(
        (media["width"].as_u64()?, media["height"].as_u64()?),
        (max_width, max_height),
    )
}

/// `width` by `height` fitted into `max_width` by `max_height`, never
/// enlarged; none for a side of nothing.
fn fit_in((width, height): (u64, u64), (max_width, max_height): (u64, u64)) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let scale = f64::min(
        1.0,
        f64::min(
            max_width as f64 / width as f64,
            max_height as f64 / height as f64,
        ),
    );
    let side = |side: u64| ((side as f64 * scale).round() as u32).max(1);
    Some((side(width), side(height)))
}

/// The address of a picture's preview, which shows within `max_width` by
/// `max_height`: [`scaled_url`] at the display's pixels, a moving picture's
/// too. Only a few of its frames are held at once, so its pixels cost
/// little, and asked for smaller it would be stretched, and blur.
pub(crate) fn shown_url(
    media: &Value,
    max_width: u64,
    max_height: u64,
    moves: bool,
) -> Option<String> {
    let (width, height) = at_scale((max_width, max_height));
    let url = scaled_url(media, width, height, moves)?;
    Some(lighter(
        url,
        SMALLER_PREVIEWS.load(std::sync::atomic::Ordering::Relaxed),
    ))
}

static SMALLER_PREVIEWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Smaller pictures on disk, in Settings › Advanced: a still PNG's preview in
/// a message comes compressed as the other pictures' do, not without loss.
/// The viewer's stays without loss.
pub fn set_smaller_previews(on: bool) {
    SMALLER_PREVIEWS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `url` without the media proxy's `quality=lossless`, with the switch `on`.
fn lighter(url: String, on: bool) -> String {
    if on {
        url.replacen("format=webp&quality=lossless&", "format=webp&", 1)
    } else {
        url
    }
}

/// The address the viewer shows a picture from, at most [`VIEW_WIDTH`] by
/// [`VIEW_HEIGHT`]: at the display's pixels for a still, as
/// [`shown_url`]'s, but a moving one at that size, as its whole file would
/// grow with it.
pub(crate) fn viewed_url(media: &Value, moves: bool) -> Option<String> {
    let gif = media["proxy_url"].as_str().is_some_and(|url| {
        let path = url.split('?').next().unwrap_or(url);
        path.to_ascii_lowercase().ends_with(".gif")
    });
    let (width, height) = if gif || animated(media) {
        (VIEW_WIDTH, VIEW_HEIGHT)
    } else {
        at_scale((VIEW_WIDTH, VIEW_HEIGHT))
    };
    scaled_url(media, width, height, moves)
}

/// A size at the display's pixels.
fn at_scale((width, height): (u64, u64)) -> (u64, u64) {
    let scale = picture_scale();
    let side = |side: u64| (side as f64 * scale) as u64;
    (side(width), side(height))
}

/// Asks Discord's media proxy for the image fitted into `max_width` by
/// `max_height` and never enlarged, as the official client does, so a phone
/// photo doesn't download in full. It comes as WebP, but a GIF stays a GIF,
/// so it moves. With `moves`, as Discord's client asks, an animated
/// picture, such as an AVIF, comes as an animated WebP rather than its first
/// frame; a video's poster asks without, for its first frame alone. A still
/// PNG comes without loss, as Discord's client asks, so a screenshot's text
/// and flat colours keep their edges.
pub(crate) fn scaled_url(
    attachment: &Value,
    max_width: u64,
    max_height: u64,
    moves: bool,
) -> Option<String> {
    let url = attachment["proxy_url"].as_str()?;
    let (width, height) = fitted(attachment, max_width, max_height)?;
    let separator = if url.contains('?') { '&' } else { '?' };
    let path = url.split('?').next().unwrap_or(url);
    let named = |ending: &str| {
        path.len()
            .checked_sub(ending.len())
            .and_then(|start| path.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(ending))
    };
    let format = if attachment["content_type"] == "image/gif" || named(".gif") {
        ""
    } else if named(".png") && !animated(attachment) {
        "format=webp&quality=lossless&"
    } else if moves {
        "animated=true&format=webp&"
    } else {
        "format=webp&"
    };
    // A GIF at its own size comes as its file is, as Discord's client asks:
    // the proxy would write its colours again.
    if format.is_empty() && attachment["width"] == width && attachment["height"] == height {
        return Some(url.to_owned());
    }
    Some(format!(
        "{url}{separator}{format}width={width}&height={height}"
    ))
}

static UNLOCK_EMBEDS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_unlock_embeds(on: bool) {
    UNLOCK_EMBEDS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn unlock_embeds() -> bool {
    UNLOCK_EMBEDS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a link's path, lowercased, ends as a picture's or a video's.
fn media_kind(path: &str) -> (bool, bool) {
    let picture = [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|end| path.ends_with(end));
    let video = [".mp4", ".webm", ".mov"]
        .iter()
        .any(|end| path.ends_with(end));
    (picture, video)
}

/// A picture or video Unlock Embeds may fetch from outside Discord.
pub(crate) fn unlocked_media(url: &str) -> bool {
    if !unlock_embeds() || !url.starts_with("https://") {
        return false;
    }
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (picture, video) = media_kind(&path);
    picture || video
}

/// The pictures and videos `content` links to by their own address, at
/// most four, as attachments shown with the message.
pub(super) fn linked_media(content: &str, spoiler: bool) -> Vec<Attachment> {
    let mut found = Vec::new();
    for word in
        content.split(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '(' || c == ')')
    {
        if found.len() == 4 {
            break;
        }
        let word = word.trim_matches(|c: char| c == '|' || c == '*' || c == '_');
        if !word.starts_with("https://") {
            continue;
        }
        let path = word
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (picture, video) = media_kind(&path);
        if !picture && !video {
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or("link").to_owned();
        found.push(Attachment {
            name,
            size: None,
            url: word.into(),
            image: picture,
            dimensions: None,
            preview_url: picture.then(|| word.to_owned()),
            view_url: picture.then(|| word.to_owned()),
            still_url: None,
            placeholder: None,
            shown_size: None,
            video_url: video.then(|| word.to_owned()),
            link_url: Some(word.into()),
            animated: path.ends_with(".gif"),
            shown: Shown::Message,
            spoiler,
            description: None,
            ..Default::default()
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stills_come_as_webp_a_png_without_loss_and_what_moves_moving() {
        let asked = |name: &str, more: Value, moves: bool| {
            let mut media =
                json!({"proxy_url": format!("https://media/{name}"), "width": 1100, "height": 800});
            for (key, value) in more.as_object().unwrap() {
                media[key] = value.clone();
            }
            let url = scaled_url(&media, 550, 400, moves).unwrap();
            let (_, query) = url.rsplit_once('?').unwrap();
            query
                .strip_suffix("width=550&height=400")
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            asked("a.PNG", json!({}), true),
            "format=webp&quality=lossless&"
        );
        assert_eq!(
            asked("a.png", json!({"flags": 32}), true),
            "animated=true&format=webp&"
        );
        assert_eq!(asked("a.jpg", json!({}), false), "format=webp&");
        assert_eq!(asked("a.gif", json!({}), true), "");
        assert_eq!(asked("a", json!({"content_type": "image/gif"}), true), "");
    }

    #[test]
    fn a_png_previews_smaller_only_when_asked_and_opens_without_loss() {
        let media = json!({
            "proxy_url": "https://media/a.png?ex=1", "width": 1100, "height": 800
        });
        let url = scaled_url(&media, 550, 400, true).unwrap();
        assert_eq!(lighter(url.clone(), false), url);
        assert_eq!(
            lighter(url, true),
            "https://media/a.png?ex=1&format=webp&width=550&height=400"
        );
        let moving = "https://media/a.png?animated=true&format=webp&width=5&height=4";
        assert_eq!(lighter(moving.into(), true), moving);
        let viewed = viewed_url(&media, true).unwrap();
        assert!(viewed.contains("quality=lossless"), "{viewed}");
    }

    #[test]
    fn sensitive_media_is_marked_by_its_flags_or_its_embeds() {
        let message = parse(&json!({
            "id": "1300000000000000000",
            "type": 0,
            "content": "https://example.com/a",
            "author": {"id": "1", "username": "me"},
            "attachments": [
                {"filename": "a.png", "flags": 16, "url": "https://cdn/a.png", "content_type": "image/png"},
                {"filename": "b.png", "flags": 192, "url": "https://cdn/b.png", "content_type": "image/png"},
                {"filename": "c.png", "flags": 32, "url": "https://cdn/c.png", "content_type": "image/png"},
            ],
            "embeds": [{"type": "image", "url": "https://example.com/a", "flags": 16,
                "thumbnail": {"url": "https://example.com/a", "proxy_url": "https://media/a", "width": 100, "height": 100}}],
        }))
        .unwrap();
        let marks: Vec<Sensitive> = message.attachments.iter().map(|a| a.sensitive).collect();
        let sexual = Sensitive {
            sexual: true,
            ..Default::default()
        };
        let graphic = Sensitive {
            gore: true,
            self_harm: true,
            ..Default::default()
        };
        assert_eq!(marks, [sexual, graphic, Sensitive::default(), sexual]);
    }

    #[test]
    fn a_message_of_components_shows_its_files_only_through_them() {
        let file = |name: &str| {
            json!({"url": format!("https://cdn/{name}"), "proxy_url": format!("https://media/{name}"),
                   "width": 10, "height": 10, "content_type": "image/png"})
        };
        let message = parse(&json!({
            "id": "1", "channel_id": "2", "author": {"id": "3", "username": "discord"},
            "content": "", "flags": 1 << 15,
            "attachments": [{"filename": "a.png", "size": 1, "url": "https://cdn/a.png",
                             "proxy_url": "https://media/a.png", "content_type": "image/png"}],
            "components": [{"type": 17, "components": [
                {"type": 10, "content": "Hi"},
                {"type": 12, "items": [{"media": file("a.png")}]},
            ]}],
        }))
        .unwrap();
        assert_eq!(message.components.len(), 1);
        let shown: Vec<_> = message.attachments.iter().map(|a| a.shown).collect();
        assert_eq!(shown, [Shown::Component(0)]);
        // An older message's buttons show under its own files.
        let message = parse(&json!({
            "id": "1", "channel_id": "2", "author": {"id": "3", "username": "bot"},
            "content": "Done",
            "attachments": [{"filename": "a.txt", "size": 1, "url": "https://cdn/a.txt"}],
            "components": [{"type": 1, "components": [
                {"type": 2, "style": 5, "label": "Open", "url": "https://example.com"}]}],
        }))
        .unwrap();
        assert_eq!(message.attachments.len(), 1);
        assert_eq!(message.components[0].rows.len(), 1);
    }

    #[test]
    fn knows_a_video_by_its_type_or_else_its_name() {
        assert!(plays_as_video(Some("video/quicktime"), "IMG_0001.MOV"));
        assert!(plays_as_video(Some("video/mp4; codecs=avc1"), "clip"));
        assert!(plays_as_video(Some("video/x-matroska"), "clip.mkv"));
        assert!(plays_as_video(None, "clip.MKV"));
        assert!(plays_as_video(Some(""), "clip.webm"));
        assert!(plays_as_video(Some("application/octet-stream"), "clip.m4v"));
        // Discord's player has no AVI; nor is text a video by its name.
        assert!(!plays_as_video(Some("video/x-msvideo"), "clip.avi"));
        assert!(!plays_as_video(Some("text/plain"), "notes.mp4"));
        assert!(!plays_as_video(None, "clip"));
        // A file Discord gave no type, nor a size, plays without a poster.
        let message = parse(&json!({
            "id": "1300000000000000000",
            "channel_id": "11",
            "type": 0,
            "content": "",
            "author": {"id": "1", "username": "me"},
            "attachments": [{"filename": "clip.mov", "size": 99, "url": "https://cdn/clip.mov",
                "proxy_url": "https://media/clip.mov"}],
        }))
        .unwrap();
        let video = &message.attachments[0];
        assert_eq!(video.video_url.as_deref(), Some("https://cdn/clip.mov"));
        assert_eq!((video.image, video.preview_url.as_deref()), (false, None));
    }

    #[test]
    fn an_address_asks_for_a_larger_picture_only_when_it_shows_larger() {
        let url = "https://media/cat.png?ex=1&format=webp&width=550&height=206";
        assert_eq!(
            asked_larger(url, (825, 309)).as_deref(),
            Some("https://media/cat.png?ex=1&format=webp&width=825&height=309")
        );
        assert_eq!(asked_larger(url, (551, 206)), None, "rounding");
        assert_eq!(asked_larger(url, (275, 103)), None, "never smaller");
        // A GIF at its own size, or a video, says no size.
        assert_eq!(asked_larger("https://media/cat.gif?ex=1", (825, 309)), None);
    }
}
