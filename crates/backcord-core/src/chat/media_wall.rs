//! The media wall: what a conversation's pictures, videos and files come
//! to, a page of the search at a time, and the small copies its tiles show.

use super::*;

/// Ends the address of a tile's small copy, told apart from the same
/// picture elsewhere by the size it decodes at ([`WALL_PICTURE_SIZE`]).
pub const WALL_PICTURE: &str = "#wall";
/// The most a tile's copy is decoded at, whatever its shape.
pub const WALL_PICTURE_SIZE: u32 = 512;
/// A tile's side, in the window's pixels.
pub const WALL_TILE: u32 = 136;

/// A link of a message found, on the wall of one person's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WallLink {
    /// Its web address, as written.
    pub url: String,
    /// The title of the card Discord made of it, or empty.
    pub title: String,
    /// It's only in a spoiler of its message.
    pub spoiler: bool,
}

/// One of the wall's tiles: a file of a message found, or a link of it.
#[derive(Clone, Debug, PartialEq)]
pub struct WallItem {
    /// The conversation it's in.
    pub room: String,
    /// Its message, with no more of it than who sent it, when, its files,
    /// and, for someone else's, its text and whom it mentions, which may
    /// cover it.
    pub message: Arc<ChatMessage>,
    /// Which of the message's files it is, or of its links.
    pub index: usize,
    /// The small copy its tile shows, and the large one the viewer does:
    /// a picture's, and of a video the first alone.
    pub thumb: Option<String>,
    pub view: Option<String>,
    /// The link it is, in place of a file.
    pub link: Option<WallLink>,
    /// The channel of the thread it's in, when that isn't listed.
    pub above: Option<String>,
}

impl WallItem {
    /// The file it is; none for a link.
    pub fn attachment(&self) -> Option<&Attachment> {
        if self.link.is_some() {
            return None;
        }
        self.message.attachments.get(self.index)
    }
}

/// What [`DiscordCommand::MediaWall`] came to.
#[derive(Clone, Debug, PartialEq)]
pub enum WallFound {
    /// A page of the messages with files, the newest first, and how many
    /// such messages there are in all.
    Page {
        total: u32,
        items: Vec<WallItem>,
        /// Discord is still indexing older messages.
        indexing_older: bool,
    },
    /// Discord is indexing the conversation: it'll be asked `again`, or was
    /// asked as often as its client asks.
    Indexing { again: bool },
}

/// The address of a small copy of the picture at `url`, `natural` pixels
/// large, whose shorter side is `side`: from Discord's media proxy, as a
/// still WebP, never enlarged. A picture elsewhere keeps its address. None
/// for one that isn't on the web.
pub fn wall_thumb(url: &str, natural: Option<(u32, u32)>, side: u32) -> Option<String> {
    let host = url.strip_prefix("https://")?.split(['/', '?']).next()?;
    let proxied = host == "discordapp.net" || host.ends_with(".discordapp.net");
    let Some((width, height)) =
        natural.filter(|(width, height)| proxied && *width > 0 && *height > 0)
    else {
        return Some(format!("{url}{WALL_PICTURE}"));
    };
    let (wide, tall) = (f64::from(width), f64::from(height));
    let scale = (f64::from(side) / wide.min(tall))
        .min(f64::from(WALL_PICTURE_SIZE) / wide.max(tall))
        .min(1.0);
    let sized = |length: f64| ((length * scale).round() as u32).max(1);
    let size = (sized(wide), sized(tall));
    Some(format!("{}{WALL_PICTURE}", still_webp(url, Some(size))))
}

/// The picture at `url`, of Discord's media proxy, as a still WebP: scaled
/// to `size`, or as large as it is.
pub(crate) fn still_webp(url: &str, size: Option<(u32, u32)>) -> String {
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let mut thumb = format!("{base}?");
    for kept in query.split('&').filter(|part| {
        !part.is_empty()
            && !["width=", "height=", "format=", "quality=", "animated="]
                .iter()
                .any(|name| part.starts_with(name))
    }) {
        thumb.push_str(kept);
        thumb.push('&');
    }
    match size {
        Some((width, height)) => format!("{thumb}format=webp&width={width}&height={height}"),
        None => format!("{thumb}format=webp"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_asks_for_a_small_still_copy() {
        let url = "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&animated=true&format=webp&width=1200&height=600";
        assert_eq!(
            wall_thumb(url, Some((2000, 1000)), 136).as_deref(),
            Some(
                "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&format=webp&width=272&height=136#wall"
            ),
            "what signs the link stays"
        );
        // A long one is held to the size it decodes at, a small one isn't
        // enlarged.
        assert!(
            wall_thumb(url, Some((8000, 500)), 136)
                .is_some_and(|thumb| thumb.ends_with("width=512&height=32#wall"))
        );
        assert!(
            wall_thumb(url, Some((40, 20)), 136)
                .is_some_and(|thumb| thumb.ends_with("width=40&height=20#wall"))
        );
        // Elsewhere there's no proxy to ask for another size.
        assert_eq!(
            wall_thumb("https://example.com/a.png", Some((10, 10)), 136).as_deref(),
            Some("https://example.com/a.png#wall")
        );
        assert_eq!(wall_thumb("http://example.com/a.png", None, 136), None);
    }
}
