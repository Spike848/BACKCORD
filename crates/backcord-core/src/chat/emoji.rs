//! Custom emoji, reactions, GIFs and stickers.

use std::fmt::Write as _;

/// A Discord custom emoji, which shows as `text` until its picture arrives.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct CustomEmoji {
    /// Its name between colons, such as `:pog:`, as message bodies and
    /// reaction keys show it.
    pub text: String,
    pub id: String,
    pub animated: bool,
    /// Whether this account may use it in the room it is looking at: Nitro
    /// reaches every server's, and animated ones; without it, only the room's
    /// own server's still ones. The emoji picker shows the others greyed, as
    /// Discord's does.
    pub usable: bool,
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub picture: String,
}

/// The size custom emoji pictures are downloaded at: enough for text's emoji on
/// a doubled display, and for a message of nothing but emoji.
pub const EMOJI_PICTURE_SIZE: u32 = 64;
/// The size one is asked for at where a message shows it large on a sharp
/// display.
pub const LARGE_EMOJI_PICTURE_SIZE: u32 = 128;

/// A server's custom emoji that this account may use where it's writing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiSet {
    /// The server, by its server id.
    pub id: String,
    pub server: String,
    /// The address of the server's icon; see [`ChatServer::icon`].
    pub icon: Option<String>,
    pub emoji: Vec<CustomEmoji>,
}

/// `text` with each `:name:` of a usable custom emoji, outside code and links,
/// in Discord's form, `<:name:id>`. The first emoji of a name wins.
pub fn wire_emoji(text: &str, usable: &[CustomEmoji]) -> String {
    crate::emoji::replaced(text, |name| {
        let emoji = usable
            .iter()
            .find(|emoji| emoji.text[1..emoji.text.len() - 1] == *name)?;
        (name.len() >= 2).then(|| crate::emoji::tag(emoji))
    })
}

/// `text` with each custom emoji in Discord's form, `<:name:id>` or
/// `<a:name:id>`, as its `:name:`, and those emoji, for
/// [`wire_emoji`] to give back.
pub fn named_emoji(text: &str) -> (String, Vec<CustomEmoji>) {
    let mut out = String::with_capacity(text.len());
    let mut emoji: Vec<CustomEmoji> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let inner = rest[1..].split_once('>').map(|(inner, _)| inner);
        let parsed = inner.and_then(|inner| {
            let (animated, inner) = match inner.strip_prefix("a:") {
                Some(inner) => (true, inner),
                None => (false, inner.strip_prefix(':')?),
            };
            let (name, id) = inner.split_once(':')?;
            let named = name.len() >= 2
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !id.is_empty()
                && id.bytes().all(|b| b.is_ascii_digit());
            named.then_some((animated, name, id, inner.len() + 1 + usize::from(animated)))
        });
        let Some((animated, name, id, len)) = parsed else {
            out.push('<');
            rest = &rest[1..];
            continue;
        };
        let _ = write!(out, ":{name}:");
        if !emoji.iter().any(|known| known.id == id) {
            emoji.push(CustomEmoji {
                usable: true,
                text: format!(":{name}:"),
                id: id.to_owned(),
                animated,
                picture: String::new(),
            });
        }
        rest = &rest[len + 2..];
    }
    out.push_str(rest);
    (out, emoji)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reaction {
    pub key: String,
    /// How many gave it as an ordinary reaction.
    pub count: usize,
    pub mine: bool,
    /// How many gave it as a super reaction (Discord's burst), which shows
    /// as a chip of its own with a glow.
    pub burst: usize,
    /// This account gave it as a super reaction.
    pub burst_mine: bool,
    /// The colours that glow, as `0xRRGGBB`; empty for Discord's default.
    pub burst_colors: Vec<u32>,
}

/// What stands before a reaction's key where its super reactions are meant
/// (the people listed, a tooltip): no emoji starts with it.
const SUPER: &str = "super\0";

/// The key of the super reactions with `key`, as [`Command::Reactors`]
/// and the Reactions window tell them from the ordinary ones.
pub fn super_key(key: &str) -> String {
    format!("{SUPER}{key}")
}

/// The reaction whose super reactions `key` means, if it does.
pub fn super_of(key: &str) -> Option<&str> {
    key.strip_prefix(SUPER)
}

/// Someone who reacted to a message, as a list of them shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reactor {
    /// Their user id.
    pub id: String,
    /// Their name where the message is.
    pub name: String,
    /// Their username, or Matrix id; empty when it's their name.
    pub username: String,
    /// Their avatar's address; empty for none.
    pub avatar: String,
    /// It's this account.
    pub me: bool,
}

/// A GIF Discord's picker found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gif {
    /// The provider's id, which a pick is reported by.
    pub id: Option<String>,
    /// Its page, which a message sends and favourites are kept by.
    pub url: String,
    /// Its picture.
    pub src: String,
    /// The same picture as a `.gif`.
    pub gif_src: String,
    pub width: u32,
    pub height: u32,
}

/// A trending search term in the GIF picker, with a GIF of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GifCategory {
    pub name: String,
    pub src: String,
}

/// A sticker the sticker picker offers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sticker {
    pub id: String,
    pub name: String,
    /// Discord's `format_type`: 1 PNG, 2 APNG, 3 Lottie, 4 GIF.
    pub format: u64,
    /// Its picture's address, at the size the picker's tiles show it.
    pub picture: String,
    /// This account may use it where it is looking: another server's sticker
    /// or Discord's own needs Nitro, which the picker marks with a lock.
    pub usable: bool,
}

/// Stickers the picker lists under one heading: a server's own, or one of
/// Discord's default packs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StickerCollection {
    /// The pack's id, or a server's for its own stickers.
    pub id: String,
    pub name: String,
    pub stickers: Vec<Sticker>,
}

/// How often a Discord server or channel was used: in all, and when lately,
/// in Unix milliseconds, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceUses {
    pub total: u32,
    pub recent: Vec<u64>,
}

/// The Discord account's favourite emoji and the emoji it uses, as all its
/// clients share them: each a custom emoji's id or a Unicode emoji's Discord
/// name, such as `skull_crossbones`; `None` for one not known, or in an update,
/// not changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscordEmojis {
    /// In the order the account favourited them.
    pub favorites: Option<Vec<String>>,
    pub used: Option<Vec<(String, PlaceUses)>>,
    /// Those it reacts with, which its clients count apart.
    pub reactions: Option<Vec<(String, PlaceUses)>>,
}

/// A favourite GIF, as Discord's settings keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FavoriteGif {
    /// Its page, by which it's kept.
    pub url: String,
    /// The picture shown for it.
    pub src: String,
    /// The picture is a video rather than an image.
    pub video: bool,
    pub width: u32,
    pub height: u32,
    /// When it was added: one more than the newest before it.
    pub order: u32,
}

impl FavoriteGif {
    /// `gif` as a favourite after those `kept`, as Discord's client adds
    /// one: a video keeps its `.gif` instead, which every client shows.
    pub fn of(gif: &Gif, kept: &[Self]) -> Self {
        let video_src = gif.src.ends_with(".mp4") || gif.src.ends_with(".webm");
        let src = if video_src && !gif.gif_src.is_empty() && gif.gif_src != gif.src {
            gif.gif_src.clone()
        } else {
            gif.src.clone()
        };
        let image = [".webp", ".avif", ".gif"]
            .iter()
            .any(|extension| src.ends_with(extension));
        Self {
            url: gif.url.clone(),
            video: !image && video_src,
            src,
            width: gif.width,
            height: gif.height,
            order: kept.iter().map(|kept| kept.order).max().unwrap_or(0) + 1,
        }
    }
}
