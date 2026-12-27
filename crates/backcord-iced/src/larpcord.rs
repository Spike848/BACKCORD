//! LarpCord (credits in THIRD_PARTY.md): one panel, opened by
//! the pencil on the title bar by the Inbox, that edits how this computer
//! shows your own account, for each account signed in or kept: its name,
//! username, avatar and decoration, banner, bio, pronouns, profile colours,
//! badges, creation date, connections, and the email and phone number My
//! Account shows. Saved, it shows wherever your own account does: the
//! account panel, your messages, the member list, calls, your profile and
//! Switch Accounts; the names, avatars and decorations through Discord's
//! side (`backcord_discord::larp`), the rest as the window draws them.
//! A person's menu imports their profile, as BACKCORD already knows it,
//! or keeps it among the saved profiles. Everything stays on this
//! computer, in `layout.json`: nothing is ever sent to Discord. While
//! Stream Proof is on, all of it shows as it really is, except the email
//! and phone number, whose stand-ins stay so the real ones never show on
//! stream.
//!
//! Context Larp, its own plug-in, adds joke roleplay actions to the menus
//! of people and messages ([`joke_rows`]): each only shows a made-up
//! notice here, as if it happened; nothing is sent to anyone.

use std::sync::Arc;

use backcord_core::{
    application::{Action, AppState, ProfileView},
    backcord_discord::larp as discord_larp,
    badge_spoofer::{self, BOOSTS, BadgeSpoofer, NITRO},
    chat::{Profile, ProfileBadge, ProfileConnection, ShopKind},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Size, Task,
    widget::{Space, column, container, row, text},
};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    fonts::BOLD,
    form,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::{Face, Icon},
    widgets::Pic,
};

/// The panel's width.
const WIDTH: f32 = 600.0;
/// The preview card's banner and avatar.
const BANNER: f32 = 96.0;
const AVATAR: f32 = 80.0;
/// The colours the profile colours show until they're written.
pub const COLOUR_1: &str = "#5865f2";
pub const COLOUR_2: &str = "#eb459e";

/// One account's local profile: each part left empty shows the real one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Larp {
    /// Saved and shown; Reset turns it off with the rest.
    pub on: bool,
    pub username: String,
    pub display_name: String,
    /// An `https://` link, or `file://` and a picture file's path.
    pub avatar: String,
    /// Simulate Nitro: the banner and the profile colours show.
    pub nitro: bool,
    pub banner: String,
    pub bio: String,
    pub pronouns: String,
    /// The profile colours, as `#5865f2`: the second makes a gradient.
    pub color1: String,
    pub color2: String,
    /// The account's creation date, as `YYYY-MM-DD`.
    pub created: String,
    /// What My Account shows for the email and phone number.
    pub email: String,
    pub phone: String,
    /// The public flags of the badges shown, as Discord numbers them.
    pub flags: u64,
    /// The evolving Nitro badge and the boost badge, by their months: 0 for
    /// none.
    pub nitro_months: u16,
    pub boost_months: u16,
    /// The special badges, by their keys in [`SPECIAL`], with the old
    /// username and the gifting level two of them show.
    pub special: Vec<String>,
    pub old_name: String,
    pub gifting_level: String,
    /// The avatar decoration's and profile effect's SKUs.
    pub decoration: String,
    pub effect: String,
    pub connections: Vec<Connection>,
    /// The user id of the person it was imported from.
    pub imported_from: String,
}

/// An account on another service the profile lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub kind: String,
    pub name: String,
    /// An `https://` link, or empty for the service's own.
    pub url: String,
}

/// A saved profile: whose, when, and what.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub name: String,
    /// When it was saved, in Unix milliseconds.
    pub at: u64,
    pub larp: Larp,
}

/// The badges by public flag, and where Badge
/// Spoofer has each one's picture.
pub const BADGES: [(&str, u64, Art); 12] = [
    ("Staff", 1, Art::Badge(0)),
    ("Partner", 2, Art::Badge(1)),
    ("HypeSquad Events", 4, Art::Badge(3)),
    ("Bug Hunter", 8, Art::Badge(4)),
    ("Bravery", 64, Art::House(0)),
    ("Brilliance", 128, Art::House(1)),
    ("Balance", 256, Art::House(2)),
    ("Early Supporter", 512, Art::Badge(8)),
    ("Moderator Programs Alumni", 262_144, Art::Badge(2)),
    ("Bug Hunter Gold", 16_384, Art::Badge(5)),
    ("Early Verified Bot Developer", 131_072, Art::Badge(7)),
    ("Active Developer", 4_194_304, Art::Badge(6)),
];

/// Where a badge's picture is in Badge Spoofer's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Badge(usize),
    House(usize),
}

/// The evolving Nitro badge's months, each with its level in
/// `badge_spoofer::NITRO` after Nitro's own: Bronze to Opal.
pub const NITRO_MONTHS: [u16; 8] = [1, 2, 3, 6, 12, 24, 36, 72];
/// The boost badge's months, each with its level in `badge_spoofer::BOOSTS`.
pub const BOOST_MONTHS: [u16; 9] = [1, 2, 3, 6, 9, 12, 15, 18, 24];

/// The special badges: their keys, their names, and what one with no
/// picture of its own shows (Quest's is Badge Spoofer's).
pub const SPECIAL: [(&str, &str, &str); 10] = [
    ("quest", "Quest", ""),
    ("orbs", "Orbs", "Orbs"),
    ("oldname", "Old username", "Aa"),
    ("gifting_level", "Gifting level", "Lv"),
    ("gifting_icon", "Gifting", "Gift"),
    ("gifting_patron", "Gifting Patron", "Patron"),
    ("gifting_champion", "Gifting Champion", "Champion"),
    ("gifting_luminary", "Gifting Luminary", "Luminary"),
    ("gifting_hero", "Gifting Hero", "Hero"),
    ("gifting_legend", "Gifting Legend", "Legend"),
];

/// What a text badge's id starts with: the words it shows follow.
const TEXT_BADGE: &str = "larpcord:";

/// The services a connection may be on: their names, Discord's kind, and
/// the address an account name goes in.
pub const PLATFORMS: [(&str, &str, &str); 11] = [
    ("Website", "domain", "https://{}"),
    ("X", "twitter", "https://x.com/{}"),
    ("GitHub", "github", "https://github.com/{}"),
    ("YouTube", "youtube", "https://youtube.com/@{}"),
    ("Twitch", "twitch", "https://twitch.tv/{}"),
    ("Spotify", "spotify", "https://open.spotify.com/user/{}"),
    ("TikTok", "tiktok", "https://tiktok.com/@{}"),
    ("Reddit", "reddit", "https://reddit.com/user/{}"),
    ("Steam", "steam", "https://steamcommunity.com/id/{}"),
    ("Bluesky", "bluesky", "https://bsky.app/profile/{}"),
    ("PayPal", "paypal", "https://paypal.me/{}"),
];

/// Whether LarpCord is on: unless turned off.
pub fn on(prefs: &Prefs) -> bool {
    prefs.larpcord.unwrap_or(true)
}

/// Whether its pencil shows on the title bar.
pub fn button_shown(prefs: &Prefs) -> bool {
    on(prefs) && prefs.larpcord_button.unwrap_or(true)
}

// What's shown now, as `apply` last worked it out.

/// The profiles shown, by user id; whether Stream Proof shows the real
/// ones but for the email and phone; the pictures the open panel previews;
/// and a count of the changes, which the profiles on screen compare.
#[derive(Default)]
struct Applied {
    looks: Vec<(String, Arc<Larp>)>,
    streaming: bool,
    previews: Vec<String>,
    generation: u64,
}

#[cfg(not(test))]
static APPLIED: std::sync::RwLock<Option<Applied>> = std::sync::RwLock::new(None);

#[cfg(not(test))]
fn read<R>(read: impl FnOnce(&Applied) -> R) -> R {
    let applied = APPLIED
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match applied.as_ref() {
        Some(applied) => read(applied),
        None => read(&Applied::default()),
    }
}

#[cfg(not(test))]
fn change(change: impl FnOnce(&mut Applied)) {
    let mut applied = APPLIED
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    change(applied.get_or_insert_with(Applied::default));
}

// Each test keeps its own, as each has a window of its own.
#[cfg(test)]
thread_local! {
    static APPLIED: std::cell::RefCell<Applied> = std::cell::RefCell::default();
}

#[cfg(test)]
fn read<R>(read: impl FnOnce(&Applied) -> R) -> R {
    APPLIED.with_borrow(read)
}

#[cfg(test)]
fn change(change: impl FnOnce(&mut Applied)) {
    APPLIED.with_borrow_mut(change);
}

/// Shows the profiles saved and on, or, while `streaming` (Stream Proof
/// is on), only their email and phone; none while LarpCord is off.
pub fn apply(prefs: &Prefs, streaming: bool) {
    let looks: Vec<(String, Arc<Larp>)> = if on(prefs) {
        prefs
            .larpcord_profiles
            .iter()
            .filter(|(_, larp)| larp.on)
            .map(|(user, larp)| (user.clone(), Arc::new(larp.clone())))
            .collect()
    } else {
        Vec::new()
    };
    discord_larp::set(if streaming {
        Vec::new()
    } else {
        looks
            .iter()
            .map(|(user, larp)| (user.clone(), discord_look(larp)))
            .collect()
    });
    change(|applied| {
        if applied.looks != looks || applied.streaming != streaming {
            applied.generation = applied.generation.wrapping_add(1);
        }
        applied.looks = looks;
        applied.streaming = streaming;
    });
    allow_pictures();
}

/// The pictures BACKCORD may download for LarpCord: the banners shown and
/// those the panel previews (Discord's side knows the avatars).
fn allow_pictures() {
    let pictures = read(|applied| {
        let mut pictures: Vec<String> = applied.previews.clone();
        if !applied.streaming {
            pictures.extend(
                applied
                    .looks
                    .iter()
                    .filter(|(_, larp)| larp.nitro)
                    .map(|(_, larp)| larp.banner.trim().to_owned()),
            );
        }
        pictures
    });
    discord_larp::set_pictures(pictures);
}

/// What Discord's side shows of a profile: its name, username, avatar and
/// decoration.
fn discord_look(larp: &Larp) -> discord_larp::Look {
    let some = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    discord_larp::Look {
        name: some(&larp.display_name),
        username: some(&larp.username),
        avatar: some(&larp.avatar).filter(|link| discord_larp::picture_link(link).is_some()),
        decoration: larp.decoration.trim().parse().ok(),
    }
}

/// The profile `user` shows with now, if one of this computer's accounts
/// has one saved and on and Stream Proof isn't showing the real one.
pub fn active(user: &str) -> Option<Arc<Larp>> {
    read(|applied| {
        if applied.streaming {
            return None;
        }
        applied
            .looks
            .iter()
            .find(|(id, _)| id == user)
            .map(|(_, larp)| larp.clone())
    })
}

/// The email and phone number `user`'s My Account shows in place of its
/// own, each if written: Stream Proof keeps them.
pub fn contact(user: &str) -> (Option<String>, Option<String>) {
    read(|applied| {
        let larp = applied.looks.iter().find(|(id, _)| id == user);
        let some = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        (
            larp.and_then(|(_, larp)| some(&larp.email)),
            larp.and_then(|(_, larp)| some(&larp.phone)),
        )
    })
}

/// Counts the changes to what's shown, which a profile's look compares.
pub fn generation() -> u64 {
    read(|applied| applied.generation)
}

/// The profile `user` shows with, as `prefs` keep it, for what's drawn
/// from it: as [`active`] says.
pub fn shown_in<'a>(prefs: &'a Prefs, user: &str) -> Option<&'a Larp> {
    let streaming = read(|applied| applied.streaming);
    prefs
        .larpcord_profiles
        .get(user)
        .filter(|larp| on(prefs) && larp.on && !streaming)
}

/// Whether Stream Proof shows the real profiles now.
fn streaming(app: &App) -> bool {
    app.stream_proof.active && app.layout.prefs.stream_proof.unwrap_or(true)
}

/// Shows what the window's prefs say now, and its rows again.
pub fn refresh(app: &mut App) -> Task<Message> {
    apply(&app.layout.prefs, streaming(app));
    app.client
        .dispatch(backcord_core::application::Action::RenderAgain);
    Task::batch([
        app.changed(crate::ctx::Pref::Rows),
        app.changed(crate::ctx::Pref::Lists),
    ])
}

// How a profile shows.

/// A colour as written, `#5865f2` or `5865f2`.
pub fn colour(written: &str) -> Option<u32> {
    let hex = written.trim().trim_start_matches('#');
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// A creation date as written, `YYYY-MM-DD`, in Unix seconds at its noon.
pub fn created_at(written: &str) -> Option<u64> {
    let day = chrono::NaiveDate::parse_from_str(written.trim(), "%Y-%m-%d").ok()?;
    u64::try_from(day.and_hms_opt(12, 0, 0)?.and_utc().timestamp()).ok()
}

/// The day a Discord id was made, as `YYYY-MM-DD`.
fn id_day(id: &str) -> Option<String> {
    let id: u64 = id.parse().ok()?;
    let ms = i64::try_from((id >> 22) + 1_420_070_400_000).ok()?;
    Some(
        chrono::DateTime::from_timestamp_millis(ms)?
            .format("%Y-%m-%d")
            .to_string(),
    )
}

/// A connection's address: its own link, else the service's.
fn connection_url(connection: &Connection) -> String {
    if !connection.url.trim().is_empty() {
        return connection.url.trim().to_owned();
    }
    PLATFORMS
        .iter()
        .find(|(_, kind, _)| *kind == connection.kind)
        .map(|(_, _, link)| link.replace("{}", connection.name.trim()))
        .unwrap_or_default()
}

/// `profile` as `larp` shows it.
pub fn dress(profile: &mut Profile, larp: &Larp) {
    let set = |field: &mut String, to: &str| {
        if !to.trim().is_empty() {
            to.trim().clone_into(field);
        }
    };
    set(&mut profile.name, &larp.display_name);
    set(&mut profile.handle, &larp.username);
    if discord_larp::picture_link(&larp.avatar).is_some() {
        profile.avatar = Some(larp.avatar.trim().to_owned());
    }
    if let Ok(sku) = larp.decoration.trim().parse::<u64>() {
        profile.decoration =
            Some(backcord_core::backcord_discord::collectibles::picture(sku).into());
    }
    if !larp.effect.trim().is_empty() {
        profile.effect = Some(larp.effect.trim().to_owned());
    }
    if larp.nitro {
        if discord_larp::picture_link(&larp.banner).is_some() {
            profile.banner = Some(larp.banner.trim().to_owned());
        }
        if let Some(first) = colour(&larp.color1) {
            let second = colour(&larp.color2).unwrap_or(first);
            profile.theme = Some([first, second]);
            profile.accent = Some(first);
        }
    }
    if !larp.bio.trim().is_empty() {
        larp.bio.trim().clone_into(&mut profile.bio);
        profile.bio_emoji.clear();
        profile.bio_mentions.clear();
    }
    set(&mut profile.pronouns, &larp.pronouns);
    if let Some(seconds) = created_at(&larp.created) {
        profile.created = Some(backcord_core::clock::profile_day(seconds));
    }
    profile.flags |= larp.flags;
    let mut connections: Vec<ProfileConnection> = larp
        .connections
        .iter()
        .map(|connection| ProfileConnection {
            kind: connection.kind.clone(),
            name: connection.name.clone(),
            verified: true,
            url: Some(connection_url(connection)).filter(|url| !url.is_empty()),
            since: None,
        })
        .collect();
    connections.append(&mut profile.connections);
    profile.connections = connections;
}

/// `view` as its person's LarpCord profile shows it, when they have one.
pub fn dressed(view: &Arc<ProfileView>) -> Option<Arc<ProfileView>> {
    let larp = active(&view.profile.id)?;
    let mut dressed = ProfileView::clone(view);
    dress(&mut dressed.profile, &larp);
    Some(Arc::new(dressed))
}

/// The badges `user`'s LarpCord profile shows, when it chose any: Badge
/// Spoofer's pictures, and words for those it has none of.
pub fn badges(user: &str) -> Option<Vec<ProfileBadge>> {
    let larp = active(user)?;
    let badges = chosen_badges(&larp);
    (!badges.is_empty()).then_some(badges)
}

/// The badges `larp` chose, in Discord's order.
pub fn chosen_badges(larp: &Larp) -> Vec<ProfileBadge> {
    let mut spoofer = BadgeSpoofer {
        on: true,
        keep_real: false,
        ..BadgeSpoofer::OFF
    };
    for (_, flag, art) in BADGES {
        if larp.flags & flag != 0 {
            match art {
                Art::Badge(index) => spoofer = spoofer.with(index, true),
                Art::House(index) => {
                    spoofer.house = BadgeSpoofer::toggled(spoofer.house, index, true);
                }
            }
        }
    }
    if let Some(level) = NITRO_MONTHS
        .iter()
        .position(|months| *months == larp.nitro_months)
    {
        spoofer.nitro = BadgeSpoofer::toggled(0, level + 1, true);
    } else if larp.nitro {
        spoofer.nitro = 1;
    }
    if let Some(level) = BOOST_MONTHS
        .iter()
        .position(|months| *months == larp.boost_months)
    {
        spoofer.boost = BadgeSpoofer::toggled(0, level, true);
    }
    let special = |key: &str| larp.special.iter().any(|chosen| chosen == key);
    if special("quest") {
        spoofer = spoofer.with(badge_spoofer::BADGES.len() - 1, true);
    }
    let mut badges = badge_spoofer::shown(&[], &spoofer);
    for (key, _, face) in SPECIAL.iter().skip(1) {
        if !special(key) {
            continue;
        }
        let (face, description) = match *key {
            "oldname" => (
                (*face).to_owned(),
                t(format!("Originally known as {}", larp.old_name.trim())),
            ),
            "gifting_level" => {
                let level = larp.gifting_level.trim().parse::<u32>().unwrap_or(1).max(1);
                (
                    t(format!("Lv {level}")),
                    t(format!("Gifting level {level}")),
                )
            }
            _ => (tr(face).to_owned(), tr(special_words(key)).to_owned()),
        };
        badges.push(ProfileBadge {
            id: format!("{TEXT_BADGE}{face}"),
            description,
            icon: String::new(),
            link: None,
            level: None,
            level_icon: None,
        });
    }
    badges
}

/// What a special badge with no picture says under the pointer, by its
/// key.
fn special_words(key: &str) -> &'static str {
    match key {
        "orbs" => "Orbs",
        "gifting_icon" => "Gifting",
        "gifting_patron" => "Gifting: Patron",
        "gifting_champion" => "Gifting: Champion",
        "gifting_luminary" => "Gifting: Luminary",
        "gifting_hero" => "Gifting: Hero",
        "gifting_legend" => "Gifting: Legend",
        _ => "",
    }
}

/// The words a badge with no picture shows in its place: one LarpCord
/// added.
pub fn text_badge(badge: &ProfileBadge) -> Option<&str> {
    badge
        .id
        .strip_prefix(TEXT_BADGE)
        .filter(|_| badge.icon.is_empty())
}

/// The account panel as `user`'s LarpCord profile shows it.
pub fn dress_account(account: &mut crate::account::Account, user: Option<&str>) {
    let Some(larp) = user.and_then(active) else {
        return;
    };
    if !larp.display_name.trim().is_empty() {
        larp.display_name.trim().clone_into(&mut account.name);
    }
    if !larp.username.trim().is_empty() {
        larp.username.trim().clone_into(&mut account.username);
    }
    if discord_larp::picture_link(&larp.avatar).is_some() {
        account.avatar = Some(larp.avatar.trim().to_owned());
    }
}

/// The pictures LarpCord shows that the window should have: those of the
/// profiles shown and of the open panel's preview.
pub fn pictures(app: &App) -> Vec<String> {
    let mut pictures = Vec::new();
    let mut want = |larp: &Larp| {
        pictures.push(larp.avatar.trim().to_owned());
        if larp.nitro {
            pictures.push(larp.banner.trim().to_owned());
        }
        if let Ok(sku) = larp.decoration.trim().parse::<u64>() {
            pictures.push(backcord_core::backcord_discord::collectibles::picture(sku));
        }
    };
    read(|applied| {
        if !applied.streaming {
            for (_, larp) in &applied.looks {
                want(larp);
            }
        }
    });
    if app.larpcord.open {
        want(&app.larpcord.draft);
    }
    pictures.retain(|url| !url.is_empty());
    pictures
}

// The panel.

/// The panel while it's open: whose profile, what's written so far, which
/// list is open, the saved profile chosen, the connection being written,
/// what's wrong, and an import waiting for its person's profile.
#[derive(Debug, Default)]
pub struct Panel {
    pub open: bool,
    pub account: String,
    pub draft: Larp,
    pub drop: Option<Drop>,
    pub saved: Option<usize>,
    pub platform: usize,
    pub link_name: String,
    pub link_url: String,
    pub error: Option<&'static str>,
    pub pending: Option<(String, bool)>,
}

/// The panel's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Account,
    Saved,
    NitroMonths,
    Boost,
    Decoration,
    Effect,
    Platform,
}

/// The panel's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Username,
    DisplayName,
    Avatar,
    Banner,
    Bio,
    Pronouns,
    Color1,
    Color2,
    Created,
    Email,
    Phone,
    OldName,
    GiftingLevel,
    LinkName,
    LinkUrl,
}

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    Drop(Drop),
    Account(usize),
    Saved(usize),
    DeleteSaved,
    Text(Field, String),
    Clear(Field),
    Nitro(bool),
    Flag(u64),
    NitroMonths(usize),
    Special(usize),
    Boost(usize),
    Decoration(usize),
    Effect(usize),
    Platform(usize),
    AddConnection,
    RemoveConnection(usize),
    /// The avatar's or the banner's file dialog, and the file chosen.
    Pick(Field),
    /// For the account whose profile it opened from.
    Picked(String, Field, Option<String>),
    Reset,
    Save,
}

fn message(event: Event) -> Message {
    Message::LarpCord(event)
}

/// Whether the panel is open.
pub fn open(panel: &Panel) -> bool {
    panel.open
}

/// The accounts the panel edits: the one signed in, then those kept, each
/// with its name.
pub fn accounts(state: &AppState) -> Vec<(String, String)> {
    let mut accounts: Vec<(String, String)> = Vec::new();
    if let Some(me) = &state.discord_user {
        let name = state.account_name.clone().unwrap_or_else(|| me.clone());
        accounts.push((me.clone(), name));
    }
    for saved in &state.saved_accounts {
        if !accounts.iter().any(|(id, _)| *id == saved.id) {
            accounts.push((saved.id.clone(), saved.name.clone()));
        }
    }
    accounts
}

/// The decorations or profile effects the Shop showed, each with its SKU,
/// after None; and one chosen before that the Shop doesn't list now.
fn wearables(state: &AppState, kind: ShopKind, chosen: &str) -> Vec<(String, String)> {
    let mut found = vec![(tr("None").to_owned(), String::new())];
    if let Some(catalog) = &state.shop.catalog.value {
        for product in catalog
            .categories
            .iter()
            .flat_map(|category| &category.products)
            .filter(|product| product.kind == kind)
        {
            let sku = product
                .items
                .first()
                .map_or_else(|| product.sku.clone(), |item| item.sku.clone());
            if !found.iter().any(|(_, known)| *known == sku) {
                found.push((product.name.clone(), sku));
            }
        }
    }
    let chosen = chosen.trim();
    if !chosen.is_empty() && !found.iter().any(|(_, sku)| sku == chosen) {
        found.push((t(format!("SKU {chosen}")), chosen.to_owned()));
    }
    found
}

/// Opens the panel on the account signed in, or the first kept.
fn open_panel(app: &mut App) {
    let account = app
        .client
        .state()
        .discord_user
        .clone()
        .or_else(|| {
            accounts(app.client.state())
                .first()
                .map(|(id, _)| id.clone())
        })
        .unwrap_or_default();
    load(app, &account);
    app.larpcord.open = true;
}

/// Puts `account`'s profile, as kept, in the panel.
fn load(app: &mut App, account: &str) {
    let draft = app
        .layout
        .prefs
        .larpcord_profiles
        .get(account)
        .cloned()
        .unwrap_or_default();
    let panel = &mut app.larpcord;
    account.clone_into(&mut panel.account);
    panel.draft = draft;
    panel.drop = None;
    panel.saved = None;
    panel.error = None;
    panel.link_name.clear();
    panel.link_url.clear();
    previews(app);
}

/// The panel's pictures, which BACKCORD may download while it's open.
fn previews(app: &App) {
    let draft = &app.larpcord.draft;
    let previews = if app.larpcord.open {
        [draft.avatar.trim(), draft.banner.trim()]
            .into_iter()
            .filter(|link| discord_larp::picture_link(link).is_some())
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    change(|applied| applied.previews = previews);
    allow_pictures();
}

/// Keeps every account's profile in `layout.json`.
fn keep_profiles(app: &App) {
    crate::layout::store(
        app.client.root(),
        "larpcord_profiles",
        &app.layout.prefs.larpcord_profiles,
    );
}

fn keep_saved(app: &App) {
    crate::layout::store(
        app.client.root(),
        "larpcord_saved",
        &app.layout.prefs.larpcord_saved,
    );
}

/// What's wrong with `larp` as written, if anything.
fn mistake(larp: &Larp) -> Option<&'static str> {
    let picture = |link: &str| link.trim().is_empty() || discord_larp::picture_link(link).is_some();
    if !picture(&larp.avatar) || (larp.nitro && !picture(&larp.banner)) {
        return Some("Pictures need an https:// link or a picture file.");
    }
    let written_colour = |written: &str| written.trim().is_empty() || colour(written).is_some();
    if !written_colour(&larp.color1) || !written_colour(&larp.color2) {
        return Some("Colours are written as #5865f2.");
    }
    if !larp.created.trim().is_empty() && created_at(&larp.created).is_none() {
        return Some("The creation date is written as YYYY-MM-DD.");
    }
    if larp.special.iter().any(|key| key == "gifting_level")
        && !larp.gifting_level.trim().is_empty()
        && larp
            .gifting_level
            .trim()
            .parse::<u32>()
            .map_or(true, |level| level < 1)
    {
        return Some("The level is a whole number, 1 or more.");
    }
    None
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open => {
            if app.larpcord.open {
                app.larpcord.open = false;
                previews(app);
            } else {
                open_panel(app);
            }
            return Task::none();
        }
        Event::Close => {
            app.larpcord.open = false;
            app.larpcord.drop = None;
            previews(app);
            return Task::none();
        }
        Event::Drop(drop) => {
            let panel = &mut app.larpcord;
            panel.drop = (panel.drop != Some(drop)).then_some(drop);
            return Task::none();
        }
        Event::Account(index) => {
            if let Some((account, _)) = accounts(app.client.state()).get(index).cloned() {
                load(app, &account);
            }
            return Task::none();
        }
        Event::Saved(index) => {
            let panel = &mut app.larpcord;
            panel.drop = None;
            if let Some(saved) = app.layout.prefs.larpcord_saved.get(index) {
                // The email and phone are this account's own.
                let (email, phone) = (panel.draft.email.clone(), panel.draft.phone.clone());
                panel.draft = Larp {
                    email,
                    phone,
                    ..saved.larp.clone()
                };
                panel.saved = Some(index);
            }
            previews(app);
            return Task::none();
        }
        Event::DeleteSaved => {
            if let Some(index) = app.larpcord.saved.take()
                && index < app.layout.prefs.larpcord_saved.len()
            {
                app.layout.prefs.larpcord_saved.remove(index);
                keep_saved(app);
            }
            return Task::none();
        }
        Event::Save => {
            let mut larp = app.larpcord.draft.clone();
            if let Some(mistake) = mistake(&larp) {
                app.larpcord.error = Some(mistake);
                return Task::none();
            }
            if app.larpcord.account.is_empty() {
                app.larpcord.error = Some("Sign in to a Discord account to use LarpCord.");
                return Task::none();
            }
            larp.on = true;
            let account = app.larpcord.account.clone();
            app.layout.prefs.larpcord_profiles.insert(account, larp);
            keep_profiles(app);
            app.larpcord.open = false;
            app.larpcord.drop = None;
            previews(app);
            return Task::batch([refresh(app), app.sync()]);
        }
        Event::Reset => {
            crate::settings::backup::copies::before_reset(app.client.root());
            let account = app.larpcord.account.clone();
            app.layout.prefs.larpcord_profiles.remove(&account);
            keep_profiles(app);
            load(app, &account);
            return Task::batch([refresh(app), app.sync()]);
        }
        Event::Pick(field) => {
            let account = app.larpcord.account.clone();
            return Task::perform(
                async move {
                    let file = crate::file_dialog::new()
                        .set_title(tr("Choose a picture"))
                        .add_filter(
                            "PNG, JPEG, WebP, GIF",
                            &backcord_core::backcord_discord::localedit::PICTURES,
                        )
                        .pick_file()
                        .await?;
                    Some(backcord_core::backcord_discord::localedit::file_address(
                        file.path(),
                    ))
                },
                move |picked| message(Event::Picked(account, field, picked)),
            );
        }
        Event::Picked(account, field, Some(address)) if account == app.larpcord.account => {
            set_field(&mut app.larpcord, field, address);
        }
        // None chosen, or another account's profile is loaded by now.
        Event::Picked(..) => return Task::none(),
        event => edit(app, event),
    }
    previews(app);
    Task::none()
}

/// The rest of the panel's events: what's written changes.
fn edit(app: &mut App, event: Event) {
    let state = app.client.state();
    let panel = &mut app.larpcord;
    panel.error = None;
    let draft = &mut panel.draft;
    match event {
        Event::Text(field, value) => set_field(panel, field, value),
        Event::Clear(field) => set_field(panel, field, String::new()),
        Event::Nitro(on) => draft.nitro = on,
        Event::Flag(flag) => draft.flags ^= flag,
        Event::NitroMonths(index) => {
            draft.nitro_months = index
                .checked_sub(1)
                .and_then(|at| NITRO_MONTHS.get(at).copied())
                .unwrap_or(0);
            // An evolving badge is Nitro's.
            draft.nitro |= draft.nitro_months > 0;
            panel.drop = None;
        }
        Event::Boost(index) => {
            draft.boost_months = index
                .checked_sub(1)
                .and_then(|at| BOOST_MONTHS.get(at).copied())
                .unwrap_or(0);
            panel.drop = None;
        }
        Event::Special(index) => {
            if let Some((key, _, _)) = SPECIAL.get(index) {
                if let Some(at) = draft.special.iter().position(|chosen| chosen == key) {
                    draft.special.remove(at);
                } else {
                    draft.special.push((*key).to_owned());
                }
            }
        }
        Event::Decoration(index) => {
            let found = wearables(state, ShopKind::Decoration, &draft.decoration);
            if let Some((_, sku)) = found.get(index) {
                draft.decoration.clone_from(sku);
            }
            panel.drop = None;
        }
        Event::Effect(index) => {
            let found = wearables(state, ShopKind::Effect, &draft.effect);
            if let Some((_, sku)) = found.get(index) {
                draft.effect.clone_from(sku);
            }
            panel.drop = None;
        }
        Event::Platform(index) => {
            panel.platform = index.min(PLATFORMS.len() - 1);
            panel.drop = None;
        }
        Event::AddConnection => {
            let name = panel.link_name.trim();
            let url = panel.link_url.trim();
            if name.is_empty() {
                panel.error = Some("Write the account's name first.");
            } else if !url.is_empty() && !url.starts_with("https://") {
                panel.error = Some("Links must start with https://.");
            } else {
                draft.connections.push(Connection {
                    kind: PLATFORMS[panel.platform].1.to_owned(),
                    name: name.to_owned(),
                    url: url.to_owned(),
                });
                panel.link_name.clear();
                panel.link_url.clear();
            }
        }
        Event::RemoveConnection(index) if index < draft.connections.len() => {
            draft.connections.remove(index);
        }
        _ => {}
    }
}

fn set_field(panel: &mut Panel, field: Field, value: String) {
    panel.error = None;
    let draft = &mut panel.draft;
    let into = match field {
        Field::Username => &mut draft.username,
        Field::DisplayName => &mut draft.display_name,
        Field::Avatar => &mut draft.avatar,
        Field::Banner => &mut draft.banner,
        Field::Bio => &mut draft.bio,
        Field::Pronouns => &mut draft.pronouns,
        Field::Color1 => &mut draft.color1,
        Field::Color2 => &mut draft.color2,
        Field::Created => &mut draft.created,
        Field::Email => &mut draft.email,
        Field::Phone => &mut draft.phone,
        Field::OldName => &mut draft.old_name,
        Field::GiftingLevel => &mut draft.gifting_level,
        Field::LinkName => &mut panel.link_name,
        Field::LinkUrl => &mut panel.link_url,
    };
    *into = value;
}

// Importing someone's profile.

/// The rows a person's menu gets: Import Profile into LarpCord, Save
/// Profile, and Remove LarpCord Import while your profile is theirs; none
/// on your own, or with LarpCord off.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let state = app.client.state();
    let Some(me) = state.discord_user.as_deref() else {
        return Vec::new();
    };
    if !on(&app.layout.prefs) || user.is_empty() || user == me || user.parse::<u64>().is_err() {
        return Vec::new();
    }
    let row = |label: &'static str, act: &str| {
        MenuRow::new(MenuAct::LarpCord, tr(label), Icon::Pencil).key(format!("{act}|{user}"))
    };
    let mut rows = vec![
        MenuRow {
            separated: true,
            ..row("Import Profile into LarpCord", "import")
        },
        row("Save Profile", "save"),
    ];
    if app
        .layout
        .prefs
        .larpcord_profiles
        .get(me)
        .is_some_and(|larp| larp.imported_from == user)
    {
        rows.push(MenuRow {
            danger: true,
            ..row("Remove LarpCord Import", "remove")
        });
    }
    rows
}

/// Context Larp's actions: each's key, its row's label, the notice it
/// shows with the person's name in place of {}, and its icon.
pub const JOKES: [(&str, &str, &str, Icon); 9] = [
    ("kill", "Kill User", "Killed {}", Icon::Gavel),
    ("crucify", "Crucify User", "Crucified {}", Icon::Plus),
    (
        "skin",
        "Skin User Alive",
        "Skinned {} alive",
        Icon::Scissors,
    ),
    ("doxx", "Doxx User", "Doxxed {}", Icon::FileDocument),
    ("rape", "Rape User", "Raped {}", Icon::TriangleAlert),
    (
        "impregnate",
        "Impregnate User",
        "Impregnated {}",
        Icon::Users,
    ),
    ("fuck", "Fuck User", "Fucked {}", Icon::Heart),
    (
        "israel",
        "Inform Israel of User",
        "Informed Israel of {}",
        Icon::Id,
    ),
    (
        "exterminate",
        "Exterminate User",
        "Exterminated {}",
        Icon::TriangleAlert,
    ),
];

/// What a row's key starts with for one of [`JOKES`].
const JOKE: &str = "joke:";

/// Whether Context Larp is on.
pub fn context_larp_on(prefs: &Prefs) -> bool {
    prefs.context_larp.unwrap_or(false)
}

/// Context Larp's rows in the menu of `user`, or of a message of theirs,
/// while it's on.
pub fn joke_rows(app: &App, user: &str) -> Vec<MenuRow> {
    if !context_larp_on(&app.layout.prefs)
        || user.is_empty()
        || !user.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Vec::new();
    }
    JOKES
        .iter()
        .enumerate()
        .map(|(at, (key, label, _, icon))| MenuRow {
            separated: at == 0,
            danger: true,
            ..MenuRow::new(MenuAct::LarpCord, tr(label), *icon).key(format!("{JOKE}{key}|{user}"))
        })
        .collect()
}

/// One of Context Larp's actions on `user`: its made-up notice, and
/// nothing else.
fn joke(app: &mut App, key: &str, user: &str) -> Task<Message> {
    let Some((_, _, done, _)) = JOKES.iter().find(|(known, ..)| *known == key) else {
        return Task::none();
    };
    let state = app.client.state();
    let name = state
        .person(user)
        .map(|person| person.name)
        .or_else(|| known(state, user).map(|(_, name, _)| name))
        .unwrap_or_else(|| format!("<@{user}>"));
    let notice = t(done.replacen("{}", &name, 1));
    app.client.dispatch(Action::Notice(notice));
    app.sync()
}

/// A row of theirs chosen, by its key.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((act, user)) = key.split_once('|') else {
        return focus;
    };
    let task = match act {
        "import" => import(app, user, false),
        "save" => import(app, user, true),
        "remove" => remove_import(app, user),
        act if act.starts_with(JOKE) => joke(app, &act[JOKE.len()..], user),
        _ => Task::none(),
    };
    Task::batch([focus, task])
}

/// `user`'s profile as BACKCORD knows it now, as LarpCord keeps one, with
/// their name, and whether it's whole: their profile came.
pub fn known(state: &AppState, user: &str) -> Option<(Larp, String, bool)> {
    let view = state
        .profile
        .as_ref()
        .filter(|view| view.profile.id == user);
    let person = state.person(user);
    let friend = state.friends.iter().find(|friend| friend.id == user);
    let name = view
        .map(|view| view.profile.name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| person.as_ref().map(|person| person.name.clone()))
        .or_else(|| friend.map(|friend| friend.name.clone()))?;
    let mut larp = Larp {
        display_name: name.clone(),
        username: person
            .as_ref()
            .and_then(|person| person.username.clone())
            .unwrap_or_default(),
        avatar: person
            .as_ref()
            .and_then(|person| person.avatar.clone())
            .or_else(|| friend.and_then(|friend| friend.avatar.clone()))
            .unwrap_or_default(),
        created: id_day(user).unwrap_or_default(),
        imported_from: user.to_owned(),
        ..Larp::default()
    };
    if let Some(view) = view {
        let profile = &view.profile;
        if !profile.handle.is_empty() {
            larp.username.clone_from(&profile.handle);
        }
        if let Some(avatar) = &profile.avatar {
            larp.avatar.clone_from(avatar);
        }
        larp.bio.clone_from(&profile.bio);
        larp.pronouns.clone_from(&profile.pronouns);
        if let Some(banner) = profile
            .banner
            .as_ref()
            .filter(|banner| banner.starts_with("https://"))
        {
            larp.banner.clone_from(banner);
            larp.nitro = true;
        }
        if let Some([first, second]) = profile.theme {
            larp.color1 = format!("#{first:06x}");
            if second != first {
                larp.color2 = format!("#{second:06x}");
            }
            larp.nitro = true;
        } else if let Some(accent) = profile.accent {
            larp.color1 = format!("#{accent:06x}");
        }
        larp.flags = profile.flags & BADGES.iter().fold(0, |all, (_, flag, _)| all | flag);
        for badge in &profile.badges {
            let has = |hash: &str| badge.icon.contains(hash);
            if let Some(level) = NITRO.iter().skip(1).position(|nitro| has(nitro.hash)) {
                larp.nitro_months = NITRO_MONTHS[level];
                larp.nitro = true;
            } else if has(NITRO[0].hash) {
                larp.nitro = true;
            }
            if let Some(level) = BOOSTS.iter().position(|boost| has(boost.hash)) {
                larp.boost_months = BOOST_MONTHS[level];
            }
            if has(badge_spoofer::BADGES[badge_spoofer::BADGES.len() - 1].hash) {
                larp.special.push("quest".into());
            }
        }
        larp.effect = profile.effect.clone().unwrap_or_default();
        larp.connections = profile
            .connections
            .iter()
            .map(|connection| Connection {
                kind: connection.kind.clone(),
                name: connection.name.clone(),
                url: connection
                    .url
                    .clone()
                    .filter(|url| url.starts_with("https://"))
                    .unwrap_or_default(),
            })
            .collect();
    }
    let whole = view.is_some_and(|view| !view.loading);
    Some((larp, name, whole))
}

/// Import Profile into LarpCord (`save` false: it becomes your active
/// profile, your email and phone kept) or Save Profile (`save`: kept
/// among the saved profiles). What's known goes now; if their profile
/// hasn't come, it's opened, as a click on them would, and the rest follows
/// as it comes.
fn import(app: &mut App, user: &str, save: bool) -> Task<Message> {
    let Some(me) = app.client.state().discord_user.clone() else {
        return Task::none();
    };
    let Some((larp, name, whole)) = known(app.client.state(), user) else {
        app.client.dispatch(Action::Notice(
            tr("BACKCORD doesn't know their profile yet: open it first.").to_owned(),
        ));
        return Task::none();
    };
    take(app, &me, larp, &name, save);
    if !whole {
        app.larpcord.pending = Some((user.to_owned(), save));
        app.client.dispatch(Action::ShowProfile {
            user: user.to_owned(),
            large: false,
        });
    }
    app.client.dispatch(Action::Notice(if save {
        t(format!("{name}'s profile saved in LarpCord."))
    } else {
        t(format!("{name}'s profile imported into LarpCord."))
    }));
    Task::batch([refresh(app), app.sync()])
}

/// Keeps what was gathered of someone's profile: as `me`'s, or saved.
fn take(app: &mut App, me: &str, larp: Larp, name: &str, save: bool) {
    let prefs = &mut app.layout.prefs;
    if save {
        let saved = Saved {
            name: name.to_owned(),
            at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| {
                    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                }),
            larp,
        };
        // Saved again, theirs moves to the top.
        prefs
            .larpcord_saved
            .retain(|kept| kept.larp.imported_from != saved.larp.imported_from);
        prefs.larpcord_saved.insert(0, saved);
        keep_saved(app);
        return;
    }
    let mine = prefs.larpcord_profiles.get(me);
    let (email, phone) = mine.map_or_else(Default::default, |mine| {
        (mine.email.clone(), mine.phone.clone())
    });
    let larp = Larp {
        on: true,
        email,
        phone,
        ..larp
    };
    if app.larpcord.open && app.larpcord.account == me {
        app.larpcord.draft = larp.clone();
    }
    prefs.larpcord_profiles.insert(me.to_owned(), larp);
    keep_profiles(app);
}

/// Remove LarpCord Import: your profile, imported from `user`, goes.
fn remove_import(app: &mut App, user: &str) -> Task<Message> {
    let Some(me) = app.client.state().discord_user.clone() else {
        return Task::none();
    };
    let prefs = &mut app.layout.prefs;
    if prefs
        .larpcord_profiles
        .get(&me)
        .is_none_or(|larp| larp.imported_from != user)
    {
        return Task::none();
    }
    prefs.larpcord_profiles.remove(&me);
    keep_profiles(app);
    if app.larpcord.open && app.larpcord.account == me {
        app.larpcord.draft = Larp::default();
    }
    Task::batch([refresh(app), app.sync()])
}

/// After each change: an import waiting for its person's profile takes the
/// rest of it once it came.
pub fn sync(app: &mut App) {
    let Some((user, save)) = app.larpcord.pending.clone() else {
        return;
    };
    let state = app.client.state();
    if !state
        .profile
        .as_ref()
        .is_some_and(|view| view.profile.id == user && !view.loading)
    {
        return;
    }
    app.larpcord.pending = None;
    let (Some(me), Some((larp, name, _))) = (state.discord_user.clone(), known(state, &user))
    else {
        return;
    };
    // Only while the profile is still the one imported.
    if !save
        && app
            .layout
            .prefs
            .larpcord_profiles
            .get(&me)
            .is_none_or(|mine| mine.imported_from != user)
    {
        return;
    }
    take(app, &me, larp, &name, save);
    apply(&app.layout.prefs, streaming(app));
    app.client
        .dispatch(backcord_core::application::Action::RenderAgain);
}

// The panel's view.

/// The panel, over the window.
pub fn view<'a>(panel: &'a Panel, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !panel.open {
        return None;
    }
    let theme = ctx.look.theme;
    let look = ctx.look;
    let draft = &panel.draft;
    let heading = |words: &'static str| backcord_iced_kit::form::heading(theme, tr(words));
    let field = |id: &'static str, placeholder: &'static str, value: &'a str, field: Field| {
        form::field(theme, id, tr(placeholder), value)
            .on_input(move |typed| message(Event::Text(field, typed)))
    };
    let clear = |field: Field| {
        action(
            theme,
            tr("Clear"),
            Kind::Ghost,
            Some(message(Event::Clear(field))),
        )
    };
    let drop =
        |options: Vec<String>, current: Option<usize>, which: Drop, pick: fn(usize) -> Event| {
            form::dropdown(
                options,
                current,
                panel.drop == Some(which),
                message(Event::Drop(which)),
                move |index| message(pick(index)),
            )
            .view(look)
        };
    let chip = |label: String, on: bool, event: Event| -> Element<'a, Message> {
        action(
            theme,
            label,
            if on { Kind::Primary } else { Kind::Plain },
            Some(message(event)),
        )
        .into()
    };
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look.dialog_head(tr("LarpCord"), message(Event::Close)),
        form::note(
            theme,
            tr(
                "Everything here shows only on this computer, in BACKCORD. Nothing is sent to Discord.",
            ),
        ),
    ];
    // Whose profile.
    let accounts = accounts(ctx.state);
    if accounts.is_empty() {
        body.push(form::note(
            theme,
            tr("Sign in to a Discord account to use LarpCord."),
        ));
    } else {
        let current = accounts.iter().position(|(id, _)| *id == panel.account);
        body.push(heading("ACCOUNT"));
        body.push(drop(
            accounts.into_iter().map(|(_, name)| name).collect(),
            current,
            Drop::Account,
            Event::Account,
        ));
    }
    // The profiles saved, newest first.
    let saved = &ctx.layout.prefs.larpcord_saved;
    body.push(heading("SAVED PROFILES"));
    body.push(
        row![
            container(drop(
                saved.iter().map(|saved| saved.name.clone()).collect(),
                panel.saved,
                Drop::Saved,
                Event::Saved,
            ))
            .width(Length::Fill),
            action(
                theme,
                tr("Delete"),
                Kind::Danger,
                panel.saved.map(|_| message(Event::DeleteSaved)),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    );
    body.push(preview(ctx, panel));
    body.push(form::halves(
        column![
            heading("USERNAME"),
            field(
                "larpcord-username",
                "my_username_00",
                &draft.username,
                Field::Username
            )
        ]
        .spacing(8),
        column![
            heading("DISPLAY NAME"),
            field(
                "larpcord-name",
                "My Name",
                &draft.display_name,
                Field::DisplayName
            )
        ]
        .spacing(8),
    ));
    let picture_row = |id: &'static str, value: &'a str, which: Field| -> Element<'a, Message> {
        row![
            field(id, "https://…", value, which).width(Length::Fill),
            action(
                theme,
                tr("Choose a File…"),
                Kind::Plain,
                Some(message(Event::Pick(which)))
            ),
            clear(which),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    body.push(heading("PROFILE PICTURE"));
    body.push(picture_row("larpcord-avatar", &draft.avatar, Field::Avatar));
    body.push(
        form::switch(
            tr("Simulate Nitro"),
            draft.nitro,
            Some(message(Event::Nitro(!draft.nitro))),
        )
        .description(tr("Enables banner and profile color"))
        .view(look),
    );
    if draft.nitro {
        body.push(heading("BANNER"));
        body.push(picture_row("larpcord-banner", &draft.banner, Field::Banner));
        let colour_row = |id: &'static str,
                          label: &'static str,
                          shown: &'static str,
                          value: &'a str,
                          which: Field| {
            column![
                heading(label),
                row![
                    field(id, shown, value, which).width(Length::Fill),
                    clear(which)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
        };
        body.push(form::halves(
            colour_row(
                "larpcord-colour-1",
                "PROFILE COLOR 1",
                COLOUR_1,
                &draft.color1,
                Field::Color1,
            ),
            colour_row(
                "larpcord-colour-2",
                "PROFILE COLOR 2",
                COLOUR_2,
                &draft.color2,
                Field::Color2,
            ),
        ));
        body.push(form::note(theme, tr("A second colour makes a gradient.")));
    }
    body.push(heading("BIO"));
    body.push(field("larpcord-bio", "About me", &draft.bio, Field::Bio).into());
    body.push(heading("PRONOUNS"));
    body.push(
        field(
            "larpcord-pronouns",
            "he/him",
            &draft.pronouns,
            Field::Pronouns,
        )
        .into(),
    );
    body.push(heading("ACCOUNT CREATION DATE"));
    body.push(
        field(
            "larpcord-created",
            "YYYY-MM-DD",
            &draft.created,
            Field::Created,
        )
        .into(),
    );
    body.push(form::halves(
        column![
            heading("EMAIL"),
            field(
                "larpcord-email",
                "me@example.com",
                &draft.email,
                Field::Email
            )
        ]
        .spacing(8),
        column![
            heading("PHONE"),
            field("larpcord-phone", "+1 555 0100", &draft.phone, Field::Phone)
        ]
        .spacing(8),
    ));
    body.push(form::note(
        theme,
        tr("The email and phone show on Account Info, and stay while Stream Proof is on."),
    ));
    // Badges.
    body.push(heading("BADGES"));
    body.push(
        iced::widget::Row::with_children(BADGES.iter().map(|(label, flag, _)| {
            chip(
                tr(label).to_owned(),
                draft.flags & flag != 0,
                Event::Flag(*flag),
            )
        }))
        .spacing(6)
        .wrap()
        .vertical_spacing(6)
        .into(),
    );
    let months = |months: u16| {
        if months == 1 {
            tr("1 month").to_owned()
        } else {
            t(format!("{months} months"))
        }
    };
    body.push(heading("EVOLVING NITRO BADGE"));
    body.push(drop(
        std::iter::once(tr("None").to_owned())
            .chain(
                NITRO_MONTHS
                    .iter()
                    .zip(NITRO.iter().skip(1))
                    .map(|(count, level)| format!("{} ({})", tr(level.label), months(*count))),
            )
            .collect(),
        Some(
            NITRO_MONTHS
                .iter()
                .position(|count| *count == draft.nitro_months)
                .map_or(0, |at| at + 1),
        ),
        Drop::NitroMonths,
        Event::NitroMonths,
    ));
    body.push(heading("SPECIAL BADGES"));
    body.push(
        iced::widget::Row::with_children(SPECIAL.iter().enumerate().map(
            |(index, (key, label, _))| {
                chip(
                    tr(label).to_owned(),
                    draft.special.iter().any(|chosen| chosen == key),
                    Event::Special(index),
                )
            },
        ))
        .spacing(6)
        .wrap()
        .vertical_spacing(6)
        .into(),
    );
    let special = |key: &str| draft.special.iter().any(|chosen| chosen == key);
    if special("oldname") {
        body.push(heading("OLD USERNAME DISPLAYED IN TOOLTIP"));
        body.push(
            field(
                "larpcord-old-name",
                "old_name",
                &draft.old_name,
                Field::OldName,
            )
            .into(),
        );
    }
    if special("gifting_level") {
        body.push(heading("LEVEL REACHED"));
        body.push(
            field(
                "larpcord-gifting-level",
                "1",
                &draft.gifting_level,
                Field::GiftingLevel,
            )
            .into(),
        );
    }
    body.push(heading("BOOST BADGE"));
    body.push(drop(
        std::iter::once(tr("None").to_owned())
            .chain(BOOST_MONTHS.iter().map(|count| months(*count)))
            .collect(),
        Some(
            BOOST_MONTHS
                .iter()
                .position(|count| *count == draft.boost_months)
                .map_or(0, |at| at + 1),
        ),
        Drop::Boost,
        Event::Boost,
    ));
    // What the Shop showed, to wear here.
    let worn = |kind, chosen: &str| {
        let found = wearables(ctx.state, kind, chosen);
        let at = found.iter().position(|(_, sku)| sku == chosen.trim());
        (
            found.into_iter().map(|(name, _)| name).collect::<Vec<_>>(),
            at,
        )
    };
    let (decorations, decoration) = worn(ShopKind::Decoration, &draft.decoration);
    let (effects, effect) = worn(ShopKind::Effect, &draft.effect);
    body.push(form::halves(
        column![
            heading("AVATAR DECORATION"),
            drop(decorations, decoration, Drop::Decoration, Event::Decoration)
        ]
        .spacing(8),
        column![
            heading("PROFILE EFFECT"),
            drop(effects, effect, Drop::Effect, Event::Effect)
        ]
        .spacing(8),
    ));
    body.push(form::note(
        theme,
        tr("Those the Shop showed: open the Shop for more."),
    ));
    // Connections.
    body.push(heading("PROFILE CONNECTIONS"));
    body.push(
        row![
            container(drop(
                PLATFORMS
                    .iter()
                    .map(|(name, _, _)| tr(name).to_owned())
                    .collect(),
                Some(panel.platform),
                Drop::Platform,
                Event::Platform,
            ))
            .width(140),
            field(
                "larpcord-link-name",
                "Account name",
                &panel.link_name,
                Field::LinkName
            )
            .width(Length::FillPortion(2)),
            field(
                "larpcord-link-url",
                "https:// (optional)",
                &panel.link_url,
                Field::LinkUrl
            )
            .width(Length::FillPortion(3)),
            action(
                theme,
                tr("Add"),
                Kind::Plain,
                Some(message(Event::AddConnection))
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    );
    for (index, connection) in draft.connections.iter().enumerate() {
        let service = PLATFORMS
            .iter()
            .find(|(_, kind, _)| *kind == connection.kind)
            .map_or(connection.kind.as_str(), |(name, _, _)| tr(name));
        body.push(form::beside(
            column![
                text(format!("{service} · {}", connection.name))
                    .size(14)
                    .color(theme.text),
                text(connection_url(connection)).size(12).color(theme.muted),
            ]
            .spacing(2),
            action(
                theme,
                tr("Remove"),
                Kind::Ghost,
                Some(message(Event::RemoveConnection(index))),
            ),
        ));
    }
    if let Some(error) = panel.error {
        body.push(form::error(theme, tr(error)).into());
    }
    body.push(form::buttons([
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
        action(
            theme,
            tr("Reset"),
            Kind::Danger,
            Some(message(Event::Reset)),
        )
        .into(),
        action(
            theme,
            tr("Save"),
            Kind::Primary,
            (!panel.account.is_empty()).then(|| message(Event::Save)),
        )
        .into(),
    ]));
    let width = WIDTH.min(ctx.look.window.width - 40.0).max(320.0);
    Some(ctx.look.framed(body, width, message(Event::Close)))
}

/// The profile as it will show: banner, avatar with its decoration, the
/// name with its pills, the username and the bio.
fn preview<'a>(ctx: Ctx<'a>, panel: &'a Panel) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let draft = &panel.draft;
    let width = (WIDTH.min(ctx.look.window.width - 40.0).max(320.0) - 42.0).max(200.0);
    let ground = if draft.nitro {
        colour(&draft.color1).map_or(theme.accent, crate::style::hex)
    } else {
        theme.accent
    };
    let banner: Element<'a, Message> = match ctx
        .picture(draft.banner.trim(), width as u32, BANNER as u32, true)
        .filter(|_| draft.nitro)
    {
        Some(picture) => Pic::new(picture, Size::new(width, BANNER)).into(),
        None => container(Space::new())
            .width(width)
            .height(BANNER)
            .style(move |_| crate::style::rounded(ground, 8.0))
            .into(),
    };
    let account_name = ctx
        .state
        .saved_accounts
        .iter()
        .find(|saved| saved.id == panel.account)
        .map(|saved| saved.name.as_str())
        .or(ctx.state.account_name.as_deref())
        .unwrap_or_default();
    let name = [
        draft.display_name.trim(),
        draft.username.trim(),
        account_name,
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default();
    let decoration = draft
        .decoration
        .trim()
        .parse::<u64>()
        .ok()
        .map(backcord_core::backcord_discord::collectibles::picture);
    let avatar = draft.avatar.trim();
    let face = ctx.face(
        Face::new((!avatar.is_empty()).then_some(avatar), name, AVATAR)
            .decoration(decoration.as_deref(), true),
    );
    let pill = |words: &'static str, ground: iced::Color| {
        let ink = crate::theme::ink_on(ground, theme.on_accent);
        container(text(tr(words)).size(11).font(BOLD).color(ink))
            .padding([2, 8])
            .style(move |_| crate::style::rounded(ground, 8.0))
    };
    let mut pills = row![pill("Client-side", theme.accent)].spacing(6);
    if !draft.imported_from.is_empty() {
        pills = pills.push(pill("Imported", crate::style::good(theme)));
    }
    let mut card = column![
        banner,
        row![
            face,
            column![
                text(name.to_owned()).size(20).font(BOLD).color(theme.text),
                pills,
            ]
            .spacing(4),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    if !draft.username.trim().is_empty() {
        card = card.push(
            text(format!("@{}", draft.username.trim()))
                .size(14)
                .color(theme.secondary),
        );
    }
    if !draft.bio.trim().is_empty() {
        card = card.push(text(draft.bio.trim().to_owned()).size(14).color(theme.text));
    }
    let raised = theme.sunken;
    container(card)
        .padding(10)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(raised, 8.0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_dates_read_as_written() {
        assert_eq!(colour("#5865f2"), Some(0x5865f2));
        assert_eq!(colour("eb459e"), Some(0xeb459e));
        assert_eq!(colour("#58f"), None);
        assert!(created_at("2016-05-04").is_some());
        assert_eq!(created_at("04/05/2016"), None);
        // An id made at noon on 1 January 2020.
        let id = ((1_577_880_000_000_u64 - 1_420_070_400_000) << 22).to_string();
        assert_eq!(id_day(&id).as_deref(), Some("2020-01-01"));
    }

    #[test]
    fn badges_take_badge_spoofers_pictures_and_words_for_the_rest() {
        let larp = Larp {
            flags: 1 | 64,
            nitro_months: 24,
            boost_months: 3,
            special: vec!["quest".into(), "orbs".into(), "gifting_level".into()],
            gifting_level: "3".into(),
            ..Larp::default()
        };
        let badges = chosen_badges(&larp);
        let words: Vec<&str> = badges
            .iter()
            .map(|badge| badge.description.as_str())
            .collect();
        assert_eq!(
            words,
            [
                "Discord Staff",
                "HypeSquad Bravery",
                "Completed a Quest",
                "Nitro Emerald",
                "Server Booster: 3 months",
                "Orbs",
                "Gifting level 3",
            ]
        );
        assert_eq!(text_badge(&badges[5]), Some("Orbs"));
        assert_eq!(text_badge(&badges[0]), None, "Badge Spoofer's picture");
        assert!(chosen_badges(&Larp::default()).is_empty());
    }

    #[test]
    fn a_profile_shows_whats_written_and_the_rest_as_it_is() {
        let mut profile = Profile {
            id: "5".into(),
            name: "Real".into(),
            handle: "real".into(),
            bio: "real bio".into(),
            banner: Some("https://cdn.discordapp.com/banners/5/a.png".into()),
            ..Profile::default()
        };
        let larp = Larp {
            display_name: "Fake".into(),
            bio: "fake bio".into(),
            banner: "https://example.com/b.png".into(),
            color1: "#112233".into(),
            connections: vec![Connection {
                kind: "github".into(),
                name: "me".into(),
                url: String::new(),
            }],
            ..Larp::default()
        };
        dress(&mut profile, &larp);
        assert_eq!(
            (profile.name.as_str(), profile.handle.as_str()),
            ("Fake", "real")
        );
        assert_eq!(profile.bio, "fake bio");
        assert_eq!(
            profile.banner.as_deref(),
            Some("https://cdn.discordapp.com/banners/5/a.png"),
            "the banner and colours need Nitro"
        );
        assert_eq!(profile.theme, None);
        assert_eq!(
            profile.connections[0].url.as_deref(),
            Some("https://github.com/me")
        );
        dress(
            &mut profile,
            &Larp {
                nitro: true,
                ..larp
            },
        );
        assert_eq!(profile.banner.as_deref(), Some("https://example.com/b.png"));
        assert_eq!(profile.theme, Some([0x112233, 0x112233]));
    }

    #[test]
    fn mistakes_are_named_before_saving() {
        assert_eq!(mistake(&Larp::default()), None);
        let wrong = |larp: Larp| mistake(&larp).is_some();
        assert!(wrong(Larp {
            avatar: "http://example.com/a.png".into(),
            ..Larp::default()
        }));
        assert!(wrong(Larp {
            color1: "blue".into(),
            ..Larp::default()
        }));
        assert!(wrong(Larp {
            created: "yesterday".into(),
            ..Larp::default()
        }));
        assert!(wrong(Larp {
            special: vec!["gifting_level".into()],
            gifting_level: "0".into(),
            ..Larp::default()
        }));
    }
}
