//! A person's profile: badges, effects, the game board, wishlist and what
//! they collect.

use super::*;

/// A room's standing from its power levels: Matrix's admin is 100 and moderator 50.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Admin,
    Moderator,
    Member,
}

/// The server tag a Discord user wears beside their name: a few letters
/// from a server they represent, with that server's badge.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerTag {
    pub text: Arc<str>,
    /// The address of the badge's picture; see [`DiscordCommand::Pictures`].
    pub badge: Option<Arc<str>>,
    /// The Discord server it's from, by its guild id, whose card it opens;
    /// none when that isn't known.
    pub guild: Option<NonZeroU64>,
}

/// A nameplate someone equips from Discord's shop: a strip of picture behind
/// their row in a member list or their account card, in a palette's colour.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nameplate {
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub picture: Arc<str>,
    /// The RGB colours its gradient takes from its palette, on a dark theme
    /// and on a light one; none leaves the picture bare.
    pub colors: Option<[u32; 2]>,
}

/// A Discord display name style: how someone's name is drawn, with up to
/// five colours. See `backcord_discord::collectibles::Style` for the ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NameStyle {
    pub font: u8,
    pub effect: u8,
    len: u8,
    colors: [u32; 5],
}

impl NameStyle {
    /// A style with up to five of `colors`.
    pub fn new(font: u8, effect: u8, colors: &[u32]) -> Self {
        let len = colors.len().min(5);
        let mut kept = [0; 5];
        kept[..len].copy_from_slice(&colors[..len]);
        Self {
            font,
            effect,
            len: len as u8,
            colors: kept,
        }
    }

    /// The RGB colours it asks for.
    pub fn colors(&self) -> &[u32] {
        &self.colors[..usize::from(self.len)]
    }
}

#[cfg(feature = "discord")]
impl From<backcord_discord::collectibles::Style> for NameStyle {
    fn from(style: backcord_discord::collectibles::Style) -> Self {
        Self::new(style.font, style.effect, style.colors())
    }
}

#[cfg(feature = "discord")]
impl From<backcord_discord::collectibles::Nameplate> for Nameplate {
    fn from(plate: backcord_discord::collectibles::Nameplate) -> Self {
        Self {
            picture: plate.picture,
            colors: plate.colors,
        }
    }
}

/// One layer of a profile effect: an animated picture laid over a profile
/// card at a place, shown from a time for a duration, and again after a delay
/// when it loops. Times are milliseconds after the card opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectLayer {
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub src: String,
    pub x: i32,
    pub y: i32,
    pub start: u32,
    pub duration: u32,
    pub looped: bool,
    pub loop_delay: u32,
}

/// A Discord profile effect, which plays over a profile card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEffect {
    /// The SKU a profile names it by.
    pub sku: String,
    /// The picture that shows while it doesn't play.
    pub still: Option<String>,
    /// Its layers, the lowest first.
    pub layers: Vec<EffectLayer>,
}

impl ProfileEffect {
    /// The addresses of its pictures.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.still
            .as_deref()
            .into_iter()
            .chain(self.layers.iter().map(|layer| layer.src.as_str()))
    }
}

/// Whether a picture is a layer of a profile frame,
/// `/collectibles-shop/{sku}/{id}/static`, where a decoration's or
/// nameplate's still is `/collectibles-shop/{sku}/static`.
pub fn is_frame_layer(url: &str) -> bool {
    url.split_once("/collectibles-shop/")
        .is_some_and(|(_, rest)| rest.ends_with("/static") && rest.matches('/').count() == 2)
}

/// The address of a banner's or avatar's moving version: Discord's moving
/// pictures have hashes that start with `a_`. Asked for as an animated
/// WebP, as Discord's client asks, which is a fraction of the GIF's bytes
/// and so comes sooner. The still is the same address without
/// `animated=true`, a WebP as BACKCORD asks for it, or a PNG kept from
/// before; a moving address has no moving version of its own.
pub fn moving_banner(url: &str) -> Option<String> {
    let (start, end) = url
        .split_once(".webp?")
        .or_else(|| url.split_once(".png?"))?;
    let hash = start.rsplit('/').next()?;
    let (query, fragment) = end.split_at(end.find('#').unwrap_or(end.len()));
    let still = !query.split('&').any(|pair| pair.starts_with("animated="));
    (hash.starts_with("a_") && still)
        .then(|| format!("{start}.webp?{query}&animated=true{fragment}"))
}

/// Marks the address of a profile effect's picture, which decodes at the
/// card's size rather than an avatar's.
pub const EFFECT_PICTURE: &str = "#effect";

/// Marks the address of a profile effect's picture as the Shop previews
/// it, at most a couple of hundred pixels tall: it decodes at half the
/// size Discord makes it, rather than a profile card's or a collectible's.
pub const PREVIEW_EFFECT_PICTURE: &str = "#effect-preview";

/// Marks the address of a picture View Icons shows large, which decodes at
/// its own size rather than an avatar's.
pub const VIEW_PICTURE: &str = "#view";

#[cfg(feature = "discord")]
impl From<&backcord_discord::profile_effect::Effect> for ProfileEffect {
    fn from(effect: &backcord_discord::profile_effect::Effect) -> Self {
        Self::marked(effect, EFFECT_PICTURE)
    }
}

#[cfg(feature = "discord")]
impl ProfileEffect {
    /// `effect`, its pictures' addresses marked with `mark`, which says
    /// the size they decode at.
    pub(crate) fn marked(effect: &backcord_discord::profile_effect::Effect, mark: &str) -> Self {
        let marked = |src: &str| format!("{src}{mark}");
        Self {
            sku: effect.sku.clone(),
            still: effect.still.as_deref().map(marked),
            layers: effect
                .layers
                .iter()
                .map(|layer| EffectLayer {
                    src: marked(&layer.src),
                    x: layer.x,
                    y: layer.y,
                    start: layer.start,
                    duration: layer.duration,
                    looped: layer.looped,
                    loop_delay: layer.loop_delay,
                })
                .collect(),
        }
    }
}

/// A person's profile, as their profile card shows it. Matrix gives what the
/// member list knows; Discord adds the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    /// Their Discord user id or Matrix ID, as in [`ChatMember::id`].
    pub id: String,
    pub name: String,
    /// Their Discord username or Matrix ID.
    pub handle: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it.
    pub decoration: Option<Arc<str>>,
    /// How they draw their name.
    pub style: Option<Arc<NameStyle>>,
    /// The SKU of the profile effect they equip, which
    /// [`Event::ProfileEffect`] describes.
    pub effect: Option<String>,
    /// The layers of the frame around their card, the back ones first; none
    /// without one, or until [`Event::ProfileFrame`] says what it is.
    pub frame: Arc<[ProfileFrameLayer]>,
    /// The two colours of their profile's theme, when they set one.
    pub theme: Option<[u32; 2]>,
    /// Their Discord profile is private: it hides some of what it holds
    /// from those who aren't their friends.
    pub private: bool,
    /// Their Discord account's flags, as the profile sent them.
    pub flags: u64,
    /// The address of their banner, and its colour when there's no picture.
    pub banner: Option<String>,
    pub accent: Option<u32>,
    pub pronouns: String,
    /// Their "About me", as Markdown, its blanks as they wrote them.
    pub bio: String,
    /// The people, channels and times the bio names, by where each is in it.
    pub bio_mentions: Vec<crate::mention::Mentioned>,
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    pub activities: Activities,
    /// Their roles, highest first: Discord roles in this server, or Matrix
    /// room roles above member.
    pub roles: Vec<ProfileRole>,
    /// When they made their Discord account, as a date.
    pub created: Option<String>,
    /// When they joined this server, as a date, and in Unix milliseconds.
    pub joined: Option<String>,
    pub joined_at: Option<u64>,
    /// The server `joined` is of, whose icon shows beside it: its name and
    /// the address of its icon.
    pub server_name: String,
    pub server_icon: Option<String>,
    /// The servers and friends this account shares with them.
    pub servers: Vec<ProfileServer>,
    pub friends: Vec<ProfileFriend>,
    /// The server tag they wear by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// The badges their Discord profile shows, in Discord's order.
    pub badges: Vec<ProfileBadge>,
    /// The custom emoji in their bio, which show as their pictures once
    /// those arrive; the bio names each as `:name:`.
    pub bio_emoji: Vec<CustomEmoji>,
    /// The note this account keeps on them, as the full profile edits it.
    pub note: String,
    /// The accounts on other services their profile shows.
    pub connections: Vec<ProfileConnection>,
    /// The widgets on their Discord board.
    pub widgets: Vec<ProfileWidget>,
    /// Where their Discord wishlist is, if they have one that's said.
    pub wishlist_place: Option<WishlistPlace>,
    /// Their Discord wishlist, as far as it's been asked for.
    pub wishlist: Wishlist,
    /// Their board's games and applications were asked after, and came.
    pub board_asked: bool,
    pub board_named: bool,
    /// What they did lately, once asked for.
    pub recent: Vec<RecentActivity>,
    pub recent_asked: bool,
    /// Discord's answer to it came, even an empty or failed one.
    pub recent_came: bool,
}

/// One picture of a profile frame; see `backcord_discord::profile::FrameLayer`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileFrameLayer {
    pub src: String,
    pub kind: String,
    pub anchor: String,
    pub front: bool,
}

#[cfg(feature = "discord")]
impl From<&backcord_discord::profile::FrameLayer> for ProfileFrameLayer {
    fn from(layer: &backcord_discord::profile::FrameLayer) -> Self {
        Self {
            src: layer.src.clone(),
            kind: layer.kind.clone(),
            anchor: layer.anchor.clone(),
            front: layer.front,
        }
    }
}

/// A past thing on someone's Activity tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentActivity {
    pub title: String,
    pub subtitle: String,
    pub picture: Option<String>,
    pub music: bool,
    /// When it ended, in Unix milliseconds.
    pub at: Option<u64>,
}

/// A widget on a Discord board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileWidget {
    pub title: String,
    /// The application it shows, whose name is its title once it's asked.
    pub application: Option<String>,
    pub games: Vec<ProfileGame>,
    /// It lists games, rather than something shown only in Discord.
    pub lists_games: bool,
}

/// A game on a widget.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileGame {
    pub id: String,
    pub name: String,
    /// The address of its picture.
    pub icon: Option<String>,
    /// The address of its cover art, tall as a box.
    pub cover: Option<String>,
    /// What they said about it.
    pub comment: Option<String>,
    /// How they play it or feel about it, by Discord's names for the tags
    /// ([`BOARD_TAGS`]).
    pub tags: Vec<String>,
}

/// The tags a game on a board may have, Discord's name for each and its
/// words. A game has one at most of the first [`SKILL_TAGS`], which say how
/// well they play.
pub const BOARD_TAGS: [(&str, &str); 20] = [
    ("noob", "Noob"),
    ("learning_the_ropes", "Learning The Ropes"),
    ("casual", "Casual"),
    ("getting_good", "Getting Good"),
    ("intermediate", "Intermediate"),
    ("expert", "Expert"),
    ("better_than_you", "Better Than You"),
    ("obsessed", "Obsessed"),
    ("love_it", "Love It"),
    ("kind_of_love_it", "Kind of Love it"),
    ("kind_of_hate_it", "Kind of Hate it"),
    ("rage_quitting", "Rage Quitting"),
    ("like_it", "Like It"),
    ("frustrated", "Frustrated"),
    ("too_easy", "Too Easy"),
    ("looking_for_group", "Looking For Group"),
    ("open_to_play", "Open To Play"),
    ("looking_for_tips", "Looking For Tips"),
    ("open_to_teach", "Open To Teach"),
    ("looking_to_discuss", "Looking To Discuss"),
];
pub const SKILL_TAGS: usize = 7;

/// A list of games on a Discord board, in the order Discord's client
/// offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoardList {
    Favorite,
    Current,
    Played,
    WantToPlay,
}

impl BoardList {
    pub const ALL: [Self; 4] = [
        Self::Favorite,
        Self::Current,
        Self::Played,
        Self::WantToPlay,
    ];

    /// Discord's name for it, as the board's body has it.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Favorite => "favorite_games",
            Self::Current => "current_games",
            Self::Played => "played_games",
            Self::WantToPlay => "want_to_play_games",
        }
    }

    /// The title its widget shows, a [`ProfileWidget::title`].
    pub fn title(self) -> &'static str {
        match self {
            Self::Favorite => "Favorite Game",
            Self::Current => "Games in Rotation",
            Self::Played => "Games I Like",
            Self::WantToPlay => "Want to Play",
        }
    }

    /// The most games Discord takes in it.
    pub fn most(self) -> usize {
        match self {
            Self::Favorite => 1,
            Self::Current => 5,
            Self::Played | Self::WantToPlay => 20,
        }
    }

    /// Whether what's said of a game shows with it, as Discord's detailed
    /// lists do.
    pub fn detailed(self) -> bool {
        matches!(self, Self::Favorite | Self::Current)
    }

    /// The list `widget` is; none for one that isn't a list of games.
    pub fn of(widget: &ProfileWidget) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|list| widget.lists_games && widget.title == list.title())
    }
}

/// What a list of games on this account's board is to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardChange {
    pub list: BoardList,
    pub games: Vec<ListedGame>,
}

/// A game on such a list: its id, what's said of it and its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedGame {
    pub id: String,
    pub comment: Option<String>,
    pub tags: Vec<String>,
}

/// One of this account's last avatars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentAvatar {
    pub id: String,
    /// The address of its picture.
    pub picture: String,
    /// It moves, which takes Nitro to wear.
    pub animated: bool,
    /// Its file and when it was added, as Discord's client noted them.
    pub description: String,
}

/// This account's last avatars, as far as BACKCORD has asked for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RecentAvatars {
    #[default]
    Unasked,
    Loading,
    Loaded(Vec<RecentAvatar>),
    Failed(String),
}

/// Someone Discord suggests as a friend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendSuggestion {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    pub username: String,
    /// The address of their avatar.
    pub avatar: String,
    /// How many friends this account shares with them, when Discord says.
    pub mutual_friends: u64,
    /// The name they go by where Discord found them, such as a contact's.
    pub known_as: Option<String>,
}

/// Where a Discord wishlist is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WishlistPlace {
    pub id: String,
    /// Only its owner may see it.
    pub private: bool,
}

/// An item on a Discord wishlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WishlistItem {
    /// What it is, as the Shop previews it; its price is the catalog's.
    pub product: ShopProduct,
    /// The list says it's owned already.
    pub owned: bool,
}

/// What a Discord collectible is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CollectibleKind {
    Decoration,
    Effect,
    Nameplate,
    Frame,
}

/// A Discord collectible the profile editor offers: one this account owns,
/// which it may wear, or one the shop sells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collectible {
    pub kind: CollectibleKind,
    /// The SKU it's worn by.
    pub sku: String,
    /// The product the shop sells it as.
    pub product: String,
    pub name: String,
    /// The address of its still picture.
    pub picture: Option<String>,
    /// A frame's layers, which draw it whole.
    pub frame: Vec<ProfileFrameLayer>,
    /// A profile effect's layers, which play it as the Shop previews it,
    /// their pictures marked [`PREVIEW_EFFECT_PICTURE`]: its picture is a
    /// still.
    pub effect: Option<ProfileEffect>,
}

/// One of this account's badges, or one it could earn, as the profile
/// editor arranges them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnBadge {
    pub id: u32,
    pub name: String,
    pub description: String,
    /// What it says of this account, as "10 years, 3 months".
    pub info: String,
    /// The address of its picture.
    pub icon: Option<String>,
    pub owned: bool,
    pub hidden: bool,
    /// Others can still earn it.
    pub earnable: bool,
}

/// This account's badges, as far as BACKCORD has asked for them: every one
/// Discord has, those owned in the order the profile shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OwnBadges {
    #[default]
    Unasked,
    Loading,
    Loaded(Vec<OwnBadge>),
    Failed(String),
}

/// The collectibles this account owns and the shop's, as far as BACKCORD
/// has asked for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Wardrobe {
    #[default]
    Unasked,
    Loading,
    Loaded {
        owned: Vec<Collectible>,
        shop: Vec<Collectible>,
    },
    Failed(String),
}

/// A Discord wishlist, as far as BACKCORD has asked for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Wishlist {
    /// Nobody opened it yet.
    #[default]
    Unasked,
    /// Discord is being asked.
    Loading,
    Loaded(Vec<WishlistItem>),
    /// Discord won't show it to this account.
    Hidden,
    /// Discord didn't answer or wasn't understood.
    Failed,
}

/// An account on another service on a profile, such as Steam.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileConnection {
    /// The service: `steam`, `twitch`, `github`.
    pub kind: String,
    pub name: String,
    pub verified: bool,
    /// Where the account is, when it can be opened.
    pub url: Option<String>,
    /// When the account was made, as a date, when the service says.
    pub since: Option<String>,
}

/// A badge on a profile, such as HypeSquad Bravery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileBadge {
    /// Discord's name for it, such as `hypesquad_house_1` or `premium`.
    pub id: String,
    /// What it says on hover.
    pub description: String,
    /// The address of its picture; see [`DiscordCommand::Pictures`].
    pub icon: String,
    /// Where a click on it goes, when it goes anywhere.
    pub link: Option<String>,
    /// What its tooltip shows when it levels up.
    pub level: Option<ProfileBadgeLevel>,
    /// The address of the picture of its level, which names it in
    /// [`DirectoryBadge::simple_icon`].
    pub level_icon: Option<String>,
}

/// A badge as Discord's badge directory shows it, which a click on a
/// profile's badge opens: `GET /users/{id}/badges`, or `GET
/// /users/@me/badges` for this account's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryBadge {
    pub name: String,
    /// How it's unlocked, in Discord's words.
    pub description: String,
    /// What it says of its owner, such as "Subscriber since 11/19/26".
    pub info: String,
    /// When it was unlocked, in Unix milliseconds.
    pub unlocked_ms: Option<u64>,
    /// The addresses of its small picture, and of the one a profile's badge
    /// names it by.
    pub icon: Option<String>,
    pub simple_icon: Option<String>,
    /// The address of its large picture, an SVG.
    pub picture: Option<String>,
    pub owned: bool,
    /// The key of the tier reached, for one that levels up.
    pub current_tier: Option<String>,
    /// Its tiers, the first first.
    pub tiers: Vec<DirectoryTier>,
}

/// A tier of a badge that levels up, such as Nitro's Bronze.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryTier {
    pub key: String,
    pub name: String,
    pub icon: Option<String>,
    /// What it takes, such as "1 month".
    pub milestone: String,
    pub owned: bool,
}

/// Someone's badges in the directory, or why Discord didn't give them.
pub type BadgesAnswer = Result<Vec<DirectoryBadge>, String>;

/// The level a badge has reached, as its tooltip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileBadgeLevel {
    /// The kind of badge, above the level's name.
    pub kind: Option<String>,
    /// The level's name.
    pub title: String,
    /// How far along they are.
    pub progress: String,
    /// The address of the large picture of the level.
    pub picture: String,
}

/// A server a profile's person shares with this account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileServer {
    /// As in [`ChatServer::id`].
    pub id: String,
    pub name: String,
    /// The addresses of its icon and banner; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    pub banner: Option<String>,
    /// How many members it has, when known, and channels this account sees.
    pub members: Option<u64>,
    pub channels: usize,
    /// The person's nickname there, when they set one.
    pub nick: Option<String>,
}

/// A friend a profile's person shares with this account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileFriend {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRole {
    /// Its Discord id, empty for a Matrix power level's name.
    pub id: String,
    pub name: String,
    /// Its RGB colour, for a coloured Discord role.
    pub color: Option<u32>,
}
