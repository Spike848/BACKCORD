//! The profile editor: this account's card, each part of it edited in place
//! as Discord's editors allow (the core's `ProfileEditor` says which), and
//! Discord's bar asking to save once something changed. The main profile
//! has what it wears down its left and its tabs on the right where there's
//! room; a server's profile is the card alone, with Nitro's offer over what
//! takes it.
//!
//! What the card shows is a profile view made of what's written, drawn
//! with the profile card's own parts; it's made again only when the editor
//! changes.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{
    application::{Action, AppState, PictureEdit, ProfileEditor, ProfileText, ProfileView},
    chat::{self, ProfilePicture},
};
use iced::{
    Alignment, Color, Element, Length, Padding, Task,
    widget::{Id, Space, button, column, container, opaque, operation, row, stack, text},
};

use crate::profile::{Event as ProfileEvent, Mode, Shown, look::Tab};
use crate::widgets::scroll_view;
use crate::{
    app::Message,
    controls::{lights, placed},
    ctx::{Cx, Focus, Request},
    field::{self, Draft},
    fonts::{BOLD, SEMIBOLD},
    looks,
    pictures::Icon,
    slot::{Closes, Slot, Why},
    style::{faded, rounded},
    theme::rgb,
    widgets::{Hsv, hsv_rgb, rgb_hsv},
};

mod badges;
pub(crate) mod board;
mod card;
mod colour;
mod menus;
mod styles;
mod wardrobe;

use colour::parse_colour;
use menus::item;

/// The text fields' ids.
const NAME: &str = "profile-edit-name";
const PRONOUNS: &str = "profile-edit-pronouns";
const BIO: &str = "profile-edit-bio";
const COLOUR: &str = "profile-edit-colour";
const THEME_COLOUR: &str = "profile-edit-theme";
const TAG_SEARCH: &str = "profile-edit-tag";
/// The styles column beside the main profile, and the avatar's size.
const SIDE: f32 = 241.0;
/// The main profile's preview, as wide as Discord's, and the least it
/// narrows to before the card scrolls across instead.
const PREVIEW: f32 = 400.0;
const PREVIEW_LEAST: f32 = 300.0;
/// The least the tabs beside the preview take; with less room they go.
const TABS_LEAST: f32 = 340.0;
/// The main profile's card at most, as Discord's editor, and the room it
/// leaves round it in the window.
const CARD_MOST: (f32, f32) = (1200.0, 800.0);
const WINDOW_ROOM: f32 = 48.0;
/// What the close at the card's top right keeps free above the preview
/// once the tabs, which it's over, went: its 32 px and 12 px either side.
const CLOSE_ROOM: f32 = 56.0;
/// The least card that keeps Nitro's offer pinned under the styles; a
/// shorter one leaves the styles all its height.
const OFFER_LEAST: f32 = 560.0;
/// The card's corners, as Appearance's corner roundness draws them.
const RADIUS: f32 = 12.0;
/// The card's id, which the window's tests measure what it holds by.
pub(crate) const CARD: &str = "profile-editor-card";
/// A tile's width, two to a row of the styles column.
const TILE: f32 = (SIDE - 32.0 - 8.0) / 2.0;
const AVATAR: f32 = 120.0;
/// The profiles' switch's height above the card, with its gap.
const SWITCH: f32 = 40.0;
/// Round the main profile's preview, which stands apart from the styles
/// and its tabs, with room for its frame, as Discord's editor has it.
const CARD_MARGIN: f32 = 24.0;
const CONNECTIONS: &str = "https://discord.com/settings/connections";
/// The banner colours offered without typing.
const SWATCHES: [u32; 9] = [
    0x5865f2, 0x3ba55d, 0xfaa61a, 0xed4245, 0xeb459e, 0x1abc9c, 0x9b59b6, 0x607d8b, 0x2c2f33,
];

/// A text being edited in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Name,
    Pronouns,
    Bio,
}

/// What opens over the editor: a picture's menu, the server tags, the
/// card's More, a theme colour's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    Avatar,
    Banner,
    Tag,
    More,
    Top,
    Bottom,
    /// The profiles to edit: the main one and each server's.
    Profiles,
}

/// What's done in the editor.
#[derive(Clone, Debug)]
pub enum Event {
    Edit(Option<Text>),
    Write(ProfileText, String),
    Bio(field::Event),
    /// The avatar or banner clicked: its menu, the file dialog, or the
    /// banner colour's box.
    Picture(ProfilePicture),
    Pick(ProfilePicture),
    /// The file chosen, for the profile edited then: a server's, by its id,
    /// or the main one.
    Picked(ProfilePicture, Option<String>, PathBuf),
    Reset(ProfilePicture),
    Pop(Option<Pop>),
    /// A theme colour chosen on its pad.
    Hsv(Hsv),
    Tag(String),
    TagQuery(String),
    Tab(Tab),
    Side(bool),
    Undo,
    Save,
    /// Profile Sets: a preset loaded into the editor, the editor kept as
    /// one, and one forgotten, by its place.
    LoadSet(usize),
    KeepSet,
    ForgetSet(usize),
    /// In the cropper.
    Crop(crate::crop_step::Event),
    /// Server Profiles Toolbox: copy, paste or reset the profile.
    Toolbox(crate::people_plus::Tool),
    Nitro,
    CopyId,
    Status,
    Note,
    /// Closes the editor; with changes not saved, the first try only says so.
    Close,
    /// Closes it so too, and opens the Shop, on a product by its SKU.
    Shop(Option<String>),
    /// The unsaved bar's shake moves on.
    Shake(crate::form::ShakeStep),
    /// Another profile to edit: a server's by its id, or the main one. It
    /// waits for a second try as closing does.
    Profile(Option<String>),
    /// In the Display Name Style window.
    Style(crate::profile::name_style::Event),
    /// In the Custom Typing Indicator window.
    Typing(crate::profile::typing_style::Event),
    /// A style from the text formatting panel, for the bio.
    Format(crate::format::Style),
    /// An emoji's text picked for the bio, in place of its selection.
    Insert(String),
    /// The choice of a collectible opened for a kind, or closed.
    Wardrobe(Option<backcord_core::chat::CollectibleKind>),
    /// The choice's search, as typed.
    WardrobeFind(String),
    /// More of the shop's collectibles in their choice.
    ShopMore,
    /// The pointer came onto a collectible in the choice, by its SKU, or
    /// left it.
    Point(String, bool),
    /// The badges' window opened, or closed.
    Badges(bool),
    /// A badge pressed: picked, and with Nitro being dragged.
    BadgeGrab(u32, bool),
    /// The pointer, dragging a badge, came over another.
    BadgeOver(u32),
    /// Let go of the badge being dragged.
    BadgeDrop,
    /// A badge hidden, or shown again.
    BadgeHide(u32),
    /// The badges' confirmation opened, or closed.
    BadgeConfirm(bool),
    BadgeSave,
    /// On the Board tab, and in the window that adds games to it.
    Board(board::Event),
    /// One of the last avatars chosen to wear again, or taken off the list,
    /// by its id.
    RecentAvatar(String),
    ForgetAvatar(String),
    /// A collectible chosen for the preview, or with none its kind taken off.
    Choose(backcord_core::chat::CollectibleKind, Option<String>),
    /// The choice's confirmation opened, or closed.
    Confirm(bool),
    /// A collectible owned worn, or with none its kind taken off.
    Wear(backcord_core::chat::CollectibleKind, Option<String>),
}

fn message(event: Event) -> Message {
    Message::Profile(ProfileEvent::Editor(event))
}

/// `inserted` in the bio being written, at its caret.
pub fn insert_in_bio(inserted: String) -> Message {
    message(Event::Insert(inserted))
}

/// `style` applied to the bio being written.
pub fn format_bio(style: crate::format::Style) -> Message {
    message(Event::Format(style))
}

/// The editor on screen: its card, and what's open in it.
pub struct Editor {
    pub(super) shown: Shown,
    editing: Option<Text>,
    colour_open: bool,
    pop: Option<Pop>,
    /// The open theme colour's, as its pad shows it.
    hsv: Hsv,
    tab: Option<Tab>,
    side: bool,
    tag_query: String,
    bio: Draft,
    /// The Display Name Style window, while it's open.
    pub(crate) style: Option<crate::profile::name_style::Window>,
    /// The Custom Typing Indicator window, while it's open.
    pub(crate) typing: Option<crate::profile::typing_style::Window>,
    /// The choice of collectibles, while it's open, by the kind it offers.
    wardrobe: Option<backcord_core::chat::CollectibleKind>,
    /// How many of the shop's the choice shows.
    shop_shown: usize,
    /// What the choice's search says: only items whose names have it show.
    wardrobe_query: String,
    /// The collectible pointed at in the choice, which plays.
    pointed: Option<String>,
    /// The choice asks whether to wear what was chosen.
    confirming: bool,
    /// The badges' window, while it's open.
    badges: Option<badges::Draft>,
    /// The window that adds games to the board, while it's open.
    board: Option<board::Picker>,
    /// The game on the board whose tags show to change, by its list and id.
    tagging: Option<(backcord_core::chat::BoardList, String)>,
    /// A new avatar or banner being framed.
    crop: Option<crate::crop_step::Crop>,
    /// Leaving was just refused for changes not saved: the next try leaves.
    refused: bool,
    /// How many times it was, which `shake` starts by.
    nudges: u32,
    shake: crate::form::Shake,
    /// The core's editor and lists changes its card was made at.
    made: (u64, u64),
    /// The avatar and the banner last picked, while the card shows them.
    picks: [Option<Pick>; 2],
}

/// An avatar or banner picked in the editor. The card goes on showing it
/// once it's saved, under the same name, so nothing goes bare or starts over
/// while Discord's copy of it downloads.
struct Pick {
    /// Its name on the card ([`picked_url`]).
    name: String,
    picture: Arc<chat::Picture>,
    /// [`ProfileEditor::picture_edits`] while it waited to be saved: gone
    /// from the core with no edit since, it was saved.
    edits: u32,
    /// Once saved, the address the profile has since, if any.
    saved: Option<Option<String>>,
}

impl Pick {
    /// `slot`, the pick of `kind`, after the core's editor changed. Whether
    /// the card shows it.
    fn follow(slot: &mut Option<Self>, kind: ProfilePicture, core: &ProfileEditor) -> bool {
        if let (_, Some(picture)) = core.picture(kind) {
            *slot = Some(Self {
                name: picked_url(kind, picture),
                picture: picture.clone(),
                edits: core.picture_edits,
                saved: None,
            });
            return true;
        }
        let (Some(pick), Some(profile)) = (slot.as_mut(), core.profile.as_ref()) else {
            *slot = None;
            return false;
        };
        let (edit, address) = match kind {
            ProfilePicture::Avatar => (&core.avatar, &profile.avatar),
            ProfilePicture::Banner => (&core.banner, &profile.banner),
        };
        let recent = kind == ProfilePicture::Avatar && core.recent_avatar.is_some();
        let kept = matches!(edit, PictureEdit::Keep) && !recent;
        match &pick.saved {
            None if kept && pick.edits == core.picture_edits => {
                pick.saved = Some(address.clone());
            }
            Some(saved) if saved == address => {}
            _ => {
                *slot = None;
                return false;
            }
        }
        kept
    }
}

impl Editor {
    /// The number of the picture in the cropper, while it's open.
    #[cfg(test)]
    pub fn cropping(&self) -> Option<u32> {
        self.crop.as_ref().map(|crop| crop.round)
    }

    /// The bio's field, for the pictures of the emoji it holds.
    pub fn bio(&self) -> &Draft {
        &self.bio
    }

    fn new(shown: Shown) -> Self {
        Self {
            shown,
            editing: None,
            colour_open: false,
            pop: None,
            hsv: [0.0; 3],
            tab: None,
            side: true,
            tag_query: String::new(),
            bio: Draft::default(),
            style: None,
            typing: None,
            wardrobe: None,
            shop_shown: wardrobe::SHOP_PAGE,
            wardrobe_query: String::new(),
            pointed: None,
            confirming: false,
            badges: None,
            board: None,
            tagging: None,
            crop: None,
            refused: false,
            nudges: 0,
            shake: crate::form::Shake::default(),
            made: (0, 0),
            picks: [None, None],
        }
    }

    /// The card while an effect is being chosen, whose preview plays it.
    pub(super) fn effect_choice(&self) -> Option<&Shown> {
        (self.wardrobe == Some(backcord_core::chat::CollectibleKind::Effect)).then_some(&self.shown)
    }

    /// Refuses the first try to leave with changes not saved, which goes on
    /// a second one; none where it may leave now.
    fn hold(&mut self, cx: &Cx<'_>) -> Option<Task<Message>> {
        let unsaved = cx
            .state()
            .profile_editor
            .as_ref()
            .is_some_and(|core| !core.saving && core.change().is_some());
        if !unsaved || std::mem::replace(&mut self.refused, true) {
            return None;
        }
        self.stop_editing();
        self.nudges += 1;
        Some(
            self.shake
                .start(self.nudges, |step| message(Event::Shake(step))),
        )
    }

    /// Ends what's being edited or open on the card.
    pub(super) fn stop_editing(&mut self) {
        self.editing = None;
        self.colour_open = false;
        self.pop = None;
    }
}

/// The card as it would show once saved: what's written over what Discord
/// has.
fn preview(state: &AppState, editor: &ProfileEditor) -> ProfileView {
    let fallback = editor.profile.as_ref().map(|profile| &profile.fallback);
    let text = |text: Option<&String>| text.cloned().unwrap_or_default();
    let written = |written: &str, fallback: Option<&String>| {
        let written = written.trim();
        if written.is_empty() {
            text(fallback)
        } else {
            written.to_owned()
        }
    };
    // A picture just chosen goes by a name of its own, which the card's
    // pictures take from the editor (`Shown::picked`).
    let picture = |kind: ProfilePicture, own: Option<&String>| match editor.picture(kind) {
        (_, Some(picture)) => Some(picked_url(kind, picture)),
        (Some(kept), None) => Some(kept.to_owned()),
        (None, None) => own.cloned(),
    };
    // The collectible chosen for the preview, of a kind: none when none
    // was, else the one chosen, or none to take it off.
    use backcord_core::chat::{CollectibleKind, Wardrobe};
    let chosen = |kind: CollectibleKind| -> Option<Option<&chat::Collectible>> {
        let (chosen_kind, sku) = editor.chosen.as_ref()?;
        if *chosen_kind != kind {
            return None;
        }
        let Some(sku) = sku else { return Some(None) };
        let Wardrobe::Loaded { owned, shop } = &editor.wardrobe else {
            return None;
        };
        owned
            .iter()
            .chain(shop)
            .find(|item| &item.sku == sku)
            .map(Some)
    };
    let kept_accent = editor.profile.as_ref().and_then(|profile| profile.accent);
    let accent = if editor.may_write(ProfileText::Colour) {
        editor.accent().unwrap_or(kept_accent)
    } else {
        kept_accent
    };
    let tag = match &editor.chosen_tag {
        None => fallback.and_then(|own| own.tag.clone()),
        Some(None) => None,
        Some(Some(chosen)) => state
            .servers
            .iter()
            .find(|server| server_id(&server.id) == chosen)
            .and_then(|server| server.tag.clone()),
    };
    // A name that draws nothing shows as the username, as it does elsewhere.
    let name = written(&editor.name, fallback.map(|own| &own.name));
    let name = if backcord_core::backcord_discord::ready::blank_name(&name) {
        text(fallback.map(|own| &own.handle))
    } else {
        name
    };
    // The bio with the blanks at its edges, which indent its first line, and
    // read as the profile's is. A theme hidden in it doesn't show, as on the
    // card once saved.
    let (bio, bio_mentions, bio_emoji) = if editor.bio.trim().is_empty() {
        fallback
            .map(|own| (own.bio.clone(), own.bio_mentions.clone(), Vec::new()))
            .unwrap_or_default()
    } else {
        let hidden = backcord_core::backcord_discord::profile::hidden_theme(&editor.bio);
        let bio = hidden.as_ref().map_or(&editor.bio, |(_, shown)| shown);
        let shown = backcord_core::discord_text::written_bio(bio);
        (shown.body, shown.mentions, shown.emoji)
    };
    let profile = chat::Profile {
        // The account's own while Discord's answer is awaited, so the card
        // keeps its own tabs.
        id: fallback
            .map(|own| own.id.clone())
            .or_else(|| state.discord_user.clone())
            .unwrap_or_default(),
        name,
        handle: text(fallback.map(|own| &own.handle)),
        avatar: picture(
            ProfilePicture::Avatar,
            fallback.and_then(|own| own.avatar.as_ref()),
        ),
        banner: picture(
            ProfilePicture::Banner,
            fallback.and_then(|own| own.banner.as_ref()),
        ),
        accent: accent.or_else(|| fallback.and_then(|own| own.accent)),
        pronouns: written(&editor.pronouns, fallback.map(|own| &own.pronouns)),
        bio,
        bio_mentions,
        // Its custom emoji, written `:name:`, with their pictures, still or
        // moving, as the profile shows them once saved.
        bio_emoji: bio_emoji
            .into_iter()
            .chain(
                editor
                    .bio_emoji
                    .iter()
                    .chain(fallback.into_iter().flat_map(|own| &own.bio_emoji))
                    .cloned(),
            )
            .collect(),
        created: fallback.and_then(|own| own.created.clone()),
        joined: fallback.and_then(|own| own.joined.clone()),
        server_name: text(fallback.map(|own| &own.server_name)),
        server_icon: fallback.and_then(|own| own.server_icon.clone()),
        // A code half typed leaves the theme Discord has, as the colour does.
        theme: editor.theme().unwrap_or(editor.kept_theme),
        style: editor.name_style().map(Arc::new),
        widgets: editor.board().to_vec(),
        board_asked: fallback.is_some_and(|own| own.board_asked),
        board_named: fallback.is_some_and(|own| own.board_named),
        wishlist_place: fallback.and_then(|own| own.wishlist_place.clone()),
        wishlist: editor.wishlist.clone(),
        tag,
        // What the editor doesn't change comes from the profile it read.
        decoration: match chosen(CollectibleKind::Decoration) {
            Some(item) => item.and_then(|item| item.picture.as_deref().map(Arc::from)),
            None => fallback.and_then(|own| own.decoration.clone()),
        },
        effect: match &editor.chosen {
            Some((CollectibleKind::Effect, sku)) => sku.clone(),
            _ => fallback.and_then(|own| own.effect.clone()),
        },
        badges: fallback.map(|own| own.badges.clone()).unwrap_or_default(),
        frame: match chosen(CollectibleKind::Frame) {
            Some(item) => item
                .map(|item| Arc::from(item.frame.as_slice()))
                .unwrap_or_default(),
            None => fallback.map(|own| own.frame.clone()).unwrap_or_default(),
        },
        connections: fallback
            .map(|own| own.connections.clone())
            .unwrap_or_default(),
        // The account's own, as the card at the window's foot shows it.
        presence: crate::account::account(state)
            .presence
            .filter(|_| editor.main()),
        activity: fallback.and_then(|own| own.activity.clone()),
        activities: fallback
            .map(|own| own.activities.clone())
            .unwrap_or_default(),
        ..Default::default()
    };
    ProfileView {
        profile,
        ..Default::default()
    }
}

/// How the names of the pictures picked begin, which no address does.
pub(super) const PICKED: &str = "picked:";

/// A chosen picture's name on the card: its own for as long as it's held,
/// whatever else is chosen, so what was drawn of it stays.
fn picked_url(kind: ProfilePicture, picture: &Arc<chat::Picture>) -> String {
    let kind = match kind {
        ProfilePicture::Avatar => "avatar",
        ProfilePicture::Banner => "banner",
    };
    format!("{PICKED}{kind}:{:x}", Arc::as_ptr(picture) as usize)
}

/// A server's Discord id, from BACKCORD's id for it.
fn server_id(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

impl Editor {
    /// A new editor on the core's, its card made of what's written.
    fn open(state: &AppState, link: u32) -> Self {
        let core = state
            .profile_editor
            .as_ref()
            .expect("the editor opens only while the core's is open");
        let view = Arc::new(preview(state, core));
        Self::new(Shown::new(crate::profile::look::Look::new(
            state,
            &view,
            None,
            &[],
            link,
        )))
    }

    /// Takes in the core's editor: its card is made again only when what it
    /// would show changed.
    fn sync(&mut self, state: &AppState, core: &ProfileEditor, link: u32) {
        // The preview is made from the editor and the servers' tags, and
        // shows Badge Spoofer's badges as every other card does.
        let made = (state.profile_editor_changes, state.list_changes);
        let spoofed = self.shown.look.spoofer == state.badge_spoofer;
        // The custom status, set in its own dialog over the editor.
        let stands = self.shown.look.status_stands(state);
        if self.made == made && spoofed && stands {
            return;
        }
        let mut view = preview(state, core);
        let mut picked = std::collections::HashMap::new();
        let shown = [
            (ProfilePicture::Avatar, &mut view.profile.avatar),
            (ProfilePicture::Banner, &mut view.profile.banner),
        ];
        for (slot, (kind, url)) in self.picks.iter_mut().zip(shown) {
            if Pick::follow(slot, kind, core)
                && let Some(pick) = slot
            {
                *url = Some(pick.name.clone());
                picked.insert(pick.name.clone(), pick.picture.clone());
            }
        }
        let view = Arc::new(view);
        if *self.shown.look.view != *view || !spoofed || !stands {
            self.shown.look = crate::profile::look::Look::new(state, &view, None, &[], link);
        }
        self.shown.pick(picked);
        self.made = made;
        // The bio's field follows the core while it isn't being written.
        if self.editing != Some(Text::Bio) && self.bio.text() != core.bio {
            self.bio.reset(&core.bio);
        }
    }

    /// What's done in the editor.
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let editor = self;
        // Anything else done since a refused try starts the tries again.
        if !matches!(event, Event::Close | Event::Profile(_) | Event::Shake(_)) {
            editor.refused = false;
        }
        match event {
            Event::Style(event) => return crate::profile::name_style::update(editor, event, cx),
            Event::Typing(event) => return crate::profile::typing_style::update(editor, event, cx),
            Event::Edit(field) => {
                editor.editing = field;
                editor.colour_open = false;
                editor.pop = None;
                let id = match field {
                    Some(Text::Name) => NAME,
                    Some(Text::Pronouns) => PRONOUNS,
                    Some(Text::Bio) => BIO,
                    None => return operation::focus(crate::app::NOBODY),
                };
                return operation::focus(Id::new(id));
            }
            Event::Write(field, text) => {
                // A theme colour's code typed moves its pad there.
                if matches!(field, ProfileText::ThemeTop | ProfileText::ThemeBottom)
                    && let Some(rgb) = parse_colour(&text)
                {
                    editor.hsv = rgb_hsv(rgb);
                }
                cx.dispatch(Action::WriteProfile { field, text });
            }
            Event::Hsv(hsv) => {
                let field = match editor.pop {
                    Some(Pop::Top) => ProfileText::ThemeTop,
                    Some(Pop::Bottom) => ProfileText::ThemeBottom,
                    _ => return Task::none(),
                };
                editor.hsv = hsv;
                cx.dispatch(Action::WriteProfile {
                    field,
                    text: format!("#{:06x}", hsv_rgb(hsv)),
                });
            }
            Event::Insert(inserted) => {
                let bio = &editor.bio;
                let text = bio.text();
                let at = bio.selected().unwrap_or_else(|| {
                    let caret = bio.caret().min(text.len());
                    caret..caret
                });
                let written = format!("{}{inserted}{}", &text[..at.start], &text[at.end..]);
                let caret = at.start + inserted.len();
                bio.replace(&written, caret);
                editor.editing = Some(Text::Bio);
                cx.dispatch(Action::WriteProfile {
                    field: ProfileText::Bio,
                    text: written,
                });
                return operation::focus(Id::new(BIO));
            }
            Event::Format(style) => {
                let bio = &editor.bio;
                let (written, selected) =
                    crate::format::apply(style, &bio.text(), bio.selected(), bio.caret());
                bio.replace_selecting(&written, selected);
                editor.editing = Some(Text::Bio);
                cx.dispatch(Action::WriteProfile {
                    field: ProfileText::Bio,
                    text: written,
                });
                return operation::focus(Id::new(BIO));
            }
            Event::Bio(event) => match event {
                field::Event::Edited(mut text, mut caret) => {
                    // A theme's code pasted takes the place of the one the
                    // bio had, which is as invisible.
                    let before = cx.state().profile_editor.as_ref();
                    if let Some((written, at)) =
                        backcord_core::backcord_discord::profile::newest_theme(
                            before.map_or("", |core| core.bio.as_str()),
                            &text,
                            caret,
                        )
                    {
                        editor.bio.replace(&written, at);
                        (text, caret) = (written, at);
                    }
                    // A custom emoji's name closed with its colon becomes
                    // the emoji, as in the composer.
                    if text
                        .get(..caret)
                        .is_some_and(|before| before.ends_with(':'))
                        && let Some((written, caret)) =
                            backcord_core::emoji::typed(&text, caret, &cx.client.app.usable_emoji())
                    {
                        editor.bio.replace(&written, caret);
                        text = written;
                    }
                    cx.dispatch(Action::WriteProfile {
                        field: ProfileText::Bio,
                        text,
                    });
                }
                // Ctrl+B, Ctrl+I and Ctrl+U, as the composer's.
                field::Event::Format(format) => {
                    return editor.update(Event::Format(crate::format::key_style(format)), cx);
                }
                // Enter breaks the line; Escape comes as a key, which
                // `editor_escape` takes.
                _ => return Task::none(),
            },
            Event::Picture(kind) => {
                editor.editing = None;
                let state = cx.state();
                let Some(core) = state.profile_editor.as_ref() else {
                    return Task::none();
                };
                if kind == ProfilePicture::Banner && core.may_write(ProfileText::Colour) {
                    editor.colour_open = !editor.colour_open;
                    editor.pop = None;
                    return if editor.colour_open {
                        operation::focus(Id::new(COLOUR))
                    } else {
                        Task::none()
                    };
                }
                // The main profile's avatar has the last ones to choose from.
                let recent = kind == ProfilePicture::Avatar && core.main();
                if recent || core.resettable(kind) {
                    editor.pop = Some(match kind {
                        ProfilePicture::Avatar => Pop::Avatar,
                        ProfilePicture::Banner => Pop::Banner,
                    });
                    if recent {
                        cx.dispatch(Action::OpenRecentAvatars);
                    }
                    return Task::none();
                }
                return editor.update(Event::Pick(kind), cx);
            }
            Event::Pick(kind) => {
                editor.pop = None;
                // Better Image Editor: the last picture, framed as it was.
                if let Some(task) = open_remembered(editor, kind, cx) {
                    return task;
                }
                let title = match kind {
                    ProfilePicture::Avatar => backcord_iced_kit::i18n::tr("Change Avatar"),
                    ProfilePicture::Banner => backcord_iced_kit::i18n::tr("Change Banner"),
                };
                let server = cx
                    .state()
                    .profile_editor
                    .as_ref()
                    .and_then(|core| core.server.clone());
                return Task::perform(
                    async move {
                        crate::file_dialog::new()
                            .set_title(title)
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Pictures"),
                                &["png", "jpg", "jpeg", "gif", "webp"],
                            )
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    move |path| match path {
                        Some(path) => message(Event::Picked(kind, server, path)),
                        None => Message::Nothing,
                    },
                );
            }
            Event::Picked(kind, server, path) => {
                // Another profile may be edited by now: it isn't its.
                if cx
                    .state()
                    .profile_editor
                    .as_ref()
                    .is_none_or(|core| core.server != server)
                {
                    return Task::none();
                }
                return open_crop(editor, kind, path, cx);
            }
            Event::Crop(event) => {
                return crate::crop_step::update(&mut editor.crop, event, cx)
                    .map(|event| message(Event::Crop(event)));
            }
            Event::Reset(kind) => {
                editor.pop = None;
                cx.dispatch(Action::ResetProfilePicture(kind));
            }
            Event::Pop(pop) => {
                editor.pop = if editor.pop == pop { None } else { pop };
                editor.editing = None;
                editor.tag_query.clear();
                match editor.pop {
                    Some(Pop::Tag) => return operation::focus(Id::new(TAG_SEARCH)),
                    Some(pop @ (Pop::Top | Pop::Bottom)) => {
                        let core = cx.state().profile_editor.as_ref();
                        let code = core.map_or("", |core| match pop {
                            Pop::Top => core.theme_top.as_str(),
                            _ => core.theme_bottom.as_str(),
                        });
                        editor.hsv = rgb_hsv(parse_colour(code).unwrap_or(0x5865f2));
                        return operation::focus(Id::new(THEME_COLOUR));
                    }
                    _ => return Task::none(),
                }
            }
            Event::Tag(server) => {
                editor.pop = None;
                cx.dispatch(Action::ChooseServerTag(server));
            }
            Event::TagQuery(query) => {
                editor.tag_query = query;
                return Task::none();
            }
            Event::Tab(tab) => {
                editor.tab = Some(tab);
            }
            Event::Side(side) => editor.side = side,
            Event::Wardrobe(kind) => {
                editor.wardrobe = kind;
                editor.shop_shown = wardrobe::SHOP_PAGE;
                editor.wardrobe_query.clear();
                editor.pointed = None;
                editor.confirming = false;
                editor.pop = None;
                // What was chosen and not worn goes with the choice.
                cx.dispatch(Action::ChooseCollectible(None));
                if kind.is_some() {
                    cx.dispatch(Action::OpenWardrobe);
                }
            }
            Event::ShopMore => editor.shop_shown += wardrobe::SHOP_PAGE,
            Event::WardrobeFind(query) => {
                editor.wardrobe_query = query;
                editor.shop_shown = wardrobe::SHOP_PAGE;
            }
            Event::Point(sku, entered) => {
                // One left after the next was entered is no longer it.
                if entered {
                    editor.pointed = Some(sku);
                } else if editor.pointed.as_ref() == Some(&sku) {
                    editor.pointed = None;
                }
                cx.request(Request::Ask);
                return Task::none();
            }
            Event::Badges(open) => {
                editor.pop = None;
                editor.badges = open.then(badges::Draft::default);
                if open {
                    cx.dispatch(Action::OpenBadges);
                }
            }
            Event::BadgeGrab(id, drag) => {
                if let Some(draft) = editor.badges.as_mut() {
                    draft.selected = Some(id);
                    draft.dragging = drag.then_some(id);
                }
            }
            Event::BadgeDrop => {
                if let Some(draft) = editor.badges.as_mut() {
                    draft.dragging = None;
                }
            }
            Event::BadgeHide(id) | Event::BadgeOver(id) => {
                let listed = cx.state().profile_editor.as_ref().map(|core| &core.badges);
                if let (Some(draft), Some(backcord_core::chat::OwnBadges::Loaded(listed))) =
                    (editor.badges.as_mut(), listed)
                {
                    match event {
                        Event::BadgeOver(_) => draft.drag_over(listed, id),
                        _ => draft.hide(listed, id),
                    }
                }
            }
            Event::BadgeConfirm(open) => {
                if let Some(draft) = editor.badges.as_mut() {
                    draft.confirming = open;
                }
            }
            Event::BadgeSave => {
                let listed = cx.state().profile_editor.as_ref().map(|core| &core.badges);
                if let (Some(draft), Some(backcord_core::chat::OwnBadges::Loaded(listed))) =
                    (editor.badges.as_mut(), listed)
                {
                    draft.confirming = false;
                    let (order, hidden) = draft.current(listed);
                    cx.dispatch(Action::ArrangeBadges { order, hidden });
                }
            }
            Event::Board(event) => return board::update(editor, event, cx),
            Event::RecentAvatar(id) => {
                editor.pop = None;
                cx.dispatch(Action::ChooseRecentAvatar(id));
            }
            Event::ForgetAvatar(id) => cx.dispatch(Action::DeleteRecentAvatar(id)),
            Event::Choose(kind, sku) => {
                editor.confirming = false;
                cx.dispatch(Action::ChooseCollectible(Some((kind, sku))));
            }
            Event::Confirm(open) => editor.confirming = open,
            Event::Wear(kind, sku) => {
                editor.confirming = false;
                cx.dispatch(Action::Wear { kind, sku });
            }
            Event::Undo => {
                editor.editing = None;
                editor.colour_open = false;
                cx.dispatch(Action::UndoProfileEdits);
            }
            Event::Save => {
                editor.editing = None;
                cx.dispatch(Action::SaveProfile);
            }
            Event::LoadSet(at) => {
                let Some(set) = cx.layout.prefs.profile_set_list.get(at).cloned() else {
                    return Task::none();
                };
                // What Discord has isn't here yet: it would replace the texts.
                let Some(core) = cx
                    .state()
                    .profile_editor
                    .as_ref()
                    .filter(|core| core.profile.is_some())
                else {
                    return Task::none();
                };
                editor.editing = None;
                // A server's preset says nothing of the main profile's
                // colours, nor of what the server's left to it.
                let leaves = set.server && core.main();
                let mut fields = vec![
                    (ProfileText::Name, set.name),
                    (ProfileText::Pronouns, set.pronouns),
                    (ProfileText::Bio, set.bio),
                    (ProfileText::Colour, set.colour),
                    (ProfileText::ThemeTop, set.theme_top),
                    (ProfileText::ThemeBottom, set.theme_bottom),
                ];
                fields
                    .retain(|(field, text)| core.may_write(*field) && !(leaves && text.is_empty()));
                for (field, text) in fields {
                    cx.dispatch(Action::WriteProfile { field, text });
                }
            }
            Event::KeepSet => {
                let Some(core) = cx
                    .state()
                    .profile_editor
                    .as_ref()
                    .filter(|core| core.profile.is_some())
                else {
                    return Task::none();
                };
                let label = if core.name.trim().is_empty() {
                    let number = cx.layout.prefs.profile_set_list.len() + 1;
                    backcord_iced_kit::i18n::tf("Preset {}", &[number.to_string()])
                } else {
                    core.name.trim().to_owned()
                };
                let set = crate::layout::ProfileSet {
                    label,
                    name: core.name.clone(),
                    pronouns: core.pronouns.clone(),
                    bio: core.bio.clone(),
                    colour: core.colour.clone(),
                    theme_top: core.theme_top.clone(),
                    theme_bottom: core.theme_bottom.clone(),
                    server: !core.main(),
                };
                let sets = &mut cx.layout.prefs.profile_set_list;
                if sets.len() >= 20 || sets.iter().any(|kept| kept.same(&set)) {
                    return Task::none();
                }
                sets.push(set);
                let sets = sets.clone();
                cx.keep("profile_set_list", sets);
            }
            Event::ForgetSet(at) => {
                let sets = &mut cx.layout.prefs.profile_set_list;
                if at < sets.len() {
                    sets.remove(at);
                }
                let sets = sets.clone();
                cx.keep("profile_set_list", sets);
            }
            Event::Toolbox(tool) => {
                editor.editing = None;
                crate::people_plus::use_tool(tool, cx);
            }
            Event::Nitro => cx.dispatch(Action::UnlockNitro),
            Event::CopyId => {
                editor.pop = None;
                let id = editor.shown.look.profile().id.clone();
                return iced::clipboard::write(id);
            }
            Event::Status => cx.dispatch(Action::OpenStatusEditor),
            Event::Note => {
                let Some(user) = cx.state().discord_user.clone() else {
                    return Task::none();
                };
                cx.dispatch(Action::AskPerson {
                    user,
                    ask: backcord_core::application::PersonAsk::Note,
                    location: "ContextMenu",
                });
            }
            // The slot closes as the core's editor goes.
            Event::Close => {
                if let Some(refused) = editor.hold(cx) {
                    return refused;
                }
                cx.dispatch(Action::CloseProfileEditor);
            }
            // The root's, which closes the editor first (`App::editor_event`).
            Event::Shop(_) => {}
            Event::Shake(step) => {
                return editor.shake.step(step, |step| message(Event::Shake(step)));
            }
            Event::Profile(server) => {
                editor.pop = None;
                if let Some(refused) = editor.hold(cx) {
                    return refused;
                }
                match server {
                    Some(server) => cx.dispatch(Action::EditServerProfile(server)),
                    None => cx.dispatch(Action::EditProfile),
                }
                // The new profile's editor, from what it starts with.
                let link = rgb(cx.theme.link);
                if cx.state().profile_editor.is_some() {
                    *editor = Editor::open(cx.state(), link);
                }
            }
        }
        cx.touch();
        Task::none()
    }

    /// Escape in the editor: what's being edited or open first, then the
    /// editor.
    pub fn escape(&mut self, cx: &mut Cx<'_>) -> Task<Message> {
        if crate::profile::name_style::escape(self) || crate::profile::typing_style::escape(self) {
            return Task::none();
        }
        if self.crop.take().is_some() {
            return Task::none();
        }
        if let Some(draft) = self.badges.as_mut() {
            if draft.confirming {
                draft.confirming = false;
            } else {
                self.badges = None;
            }
            return Task::none();
        }
        if self.board.take().is_some() {
            return operation::focus(crate::app::NOBODY);
        }
        if self.confirming {
            self.confirming = false;
            return Task::none();
        }
        if self.wardrobe.is_some() {
            return self.update(Event::Wardrobe(None), cx);
        }
        let editor = self;
        if editor.editing.is_some() || editor.colour_open || editor.pop.is_some() {
            editor.editing = None;
            editor.colour_open = false;
            editor.pop = None;
            return operation::focus(crate::app::NOBODY);
        }
        editor.update(Event::Close, cx)
    }
}

impl Closes for Editor {
    /// The keys go back to where they were, unless the window went.
    fn close(&mut self, cx: &mut Cx<'_>, why: Why) {
        if why != Why::Window {
            cx.request(Request::Focus(Focus::Default));
        }
    }
}

/// The editor follows the core's: made as it opens, closed as it closes,
/// its card made again as what it shows changes. Settings close as it
/// opens, so closing it goes back to the conversation.
pub fn follow(slot: &mut Slot<Editor>, cx: &mut Cx<'_>) {
    let link = rgb(cx.theme.link);
    let open = cx.state().profile_editor.is_some().then_some(());
    let Some(editor) = slot.follow(
        open,
        cx,
        |_, _| true,
        |(), cx| {
            cx.request(Request::Close(crate::ctx::Screen::Settings));
            Editor::open(cx.state(), link)
        },
    ) else {
        return;
    };
    let state = cx.state();
    if let Some(core) = state.profile_editor.as_ref() {
        editor.sync(state, core, link);
    }
}

/// Whether what the styles column leaves of the card has room for the
/// tabs beside the preview.
fn editor_tabs_shown(rest: f32, main: bool) -> bool {
    main && rest >= PREVIEW + 2.0 * CARD_MARGIN + TABS_LEAST
}

/// The card's close: a rounded square of the raised colour at its top
/// right, as Discord's.
fn close_button<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face = button(ctx.look.glyph(Icon::X, 18, theme.text).boxed(32))
        .padding(0)
        .width(32)
        .height(32)
        .on_press(message(Event::Close))
        .style(crate::controls::lit_style(
            Some(theme.raised),
            theme.hover,
            8.0,
        ));
    let face = crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("Close"),
        theme.text,
        8.0,
        Some(message(Event::Close)),
        face,
    );
    iced::widget::tooltip(
        face,
        crate::controls::tip(theme, backcord_iced_kit::i18n::tr("Close")),
        iced::widget::tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

/// A section's heading on the card: the main profile's as the full
/// profile's, a server's in capitals.
fn heading<'a>(
    main: bool,
    words: &'a str,
    inks: &crate::profile::look::Inks,
) -> Element<'a, Message> {
    if main {
        crate::profile::body::title(words, inks.ink)
    } else {
        text(words.to_uppercase())
            .size(12)
            .font(BOLD)
            .color(inks.ink3)
            .into()
    }
}

/// How far [`hover_edit`]'s outline is from its text, above and at its
/// sides.
const OUTLINE_PAD: [f32; 2] = [4.0, 7.0];

/// What says a text can be changed: an outline around it while pointed at,
/// as Discord's editor draws it (1 px of 17% of the card's ink, white on a
/// dark card, 7 px round); `words` say to a screen reader what it changes,
/// and `ring` is round it while the keys are on it.
fn hover_edit<'a>(
    (words, ring): (String, Color),
    content: impl Into<Element<'a, Message>>,
    enabled: bool,
    pressed: Message,
    ink: Color,
) -> Element<'a, Message> {
    let outline = Color { a: 0.17, ..ink };
    crate::widgets::press::key_button(
        words,
        ring,
        7.0,
        enabled.then(|| pressed.clone()),
        button(content)
            .padding(OUTLINE_PAD)
            .on_press_maybe(enabled.then_some(pressed))
            .style(move |_, status| button::Style {
                background: None,
                border: crate::style::edge(
                    if enabled && lights(status) {
                        outline
                    } else {
                        Color::TRANSPARENT
                    },
                    7.0,
                ),
                ..Default::default()
            }),
    )
}

/// The pictures the editor's card shows.
pub(super) fn editor_pictures(ctx: crate::ctx::Ctx<'_>) -> Vec<String> {
    let Some(editor) = ctx.profiles.editor.get() else {
        return Vec::new();
    };
    let profile = editor.shown.look.profile();
    let cosmetics = ctx.state.cosmetics;
    let mut urls: Vec<String> = [
        profile.avatar.clone(),
        profile.avatar.as_deref().and_then(chat::moving_banner),
        profile.banner.clone(),
        profile.banner.as_deref().and_then(chat::moving_banner),
    ]
    .into_iter()
    .flatten()
    .filter(|url| !url.starts_with(PICKED))
    .collect();
    let decoration = cosmetics.decoration(profile.decoration.as_deref());
    urls.extend(decoration.map(str::to_owned));
    // It plays on the card.
    if cosmetics.moving {
        urls.extend(decoration.map(looks::animated_url));
    }
    // The nameplate plays on its tile.
    if let Some(plate) = ctx
        .state
        .account_nameplate
        .as_ref()
        .filter(|_| !ctx.state.hide_nameplates)
    {
        urls.push(plate.picture.to_string());
        if cosmetics.moving {
            urls.push(looks::animated_url(&plate.picture));
        }
    }
    let core = ctx.state.profile_editor.as_ref();
    urls.extend(crate::profile::typing_style::pictures(
        core.and_then(|core| core.typing_style.as_ref()),
        editor.typing.as_ref(),
    ));
    urls.extend(profile.badges.iter().map(|badge| badge.icon.clone()));
    urls.extend(profile.server_icon.clone());
    urls.extend(editor.shown.look.thought.emoji.clone());
    if let Some(kind) = editor.wardrobe {
        urls.extend(wardrobe::pictures(ctx, editor, kind));
    }
    if editor.badges.is_some() {
        urls.extend(badges::pictures(ctx));
    }
    if editor.board.is_some() {
        urls.extend(board::pictures(ctx));
    }
    if editor.pop == Some(Pop::Avatar)
        && let Some(chat::RecentAvatars::Loaded(avatars)) = core.map(|core| &core.recent_avatars)
    {
        urls.extend(avatars.iter().map(|avatar| avatar.picture.clone()));
    }
    urls.extend(
        cosmetics
            .tag(profile.tag.as_ref())
            .and_then(|tag| tag.badge.as_deref())
            .map(str::to_owned),
    );
    // The effect's still, on its tile, and its layers while it's chosen.
    urls.extend(crate::profile::cosmetic::effect_pictures(
        ctx.state,
        &editor.shown,
        editor.effect_choice().is_some(),
    ));
    // The frame's layers, round the preview and on its tile.
    urls.extend(crate::profile::cosmetic::frame_pictures(
        ctx.state,
        &editor.shown,
    ));
    // The board's games, their covers and icons, and what's going on now,
    // on the preview's tabs.
    for widget in &profile.widgets {
        for game in &widget.games {
            urls.extend(game.cover.clone());
            urls.extend(game.icon.clone());
        }
    }
    for activity in &editor.shown.look.activities {
        urls.extend(activity.large.clone());
        urls.extend(activity.small.clone());
    }
    urls
}

/// The editor's card's width: the main profile's with the styles
/// column or without, a server profile's; what the window leaves round it.
fn editor_card_width(ctx: crate::ctx::Ctx<'_>, editor: &Editor, main: bool) -> f32 {
    let width = ctx.look.window.width;
    if main {
        if editor.side {
            (width - WINDOW_ROOM).min(CARD_MOST.0)
        } else {
            (width - 2.0 * WINDOW_ROOM).min(958.0)
        }
    } else {
        (width - WINDOW_ROOM).min(600.0)
    }
}

/// Whether the profiles' switch is above the card's top left corner: it
/// heads the styles column, and is above where that isn't.
fn switch_above(editor: &Editor, main: bool) -> bool {
    !(main && editor.side)
}

/// The card's height: what the window leaves, with room above it for the
/// profiles' switch where that is.
fn editor_card_height(ctx: crate::ctx::Ctx<'_>, editor: &Editor, main: bool) -> f32 {
    let room = ctx.look.window.height
        - WINDOW_ROOM
        - if switch_above(editor, main) {
            SWITCH
        } else {
            0.0
        };
    room.min(if main { CARD_MOST.1 } else { 620.0 })
}

/// What the styles column takes of the main profile's card, with its line.
fn side_width(editor: &Editor, main: bool) -> f32 {
    if main && editor.side { SIDE + 1.0 } else { 0.0 }
}

/// What the card holds across: its own width, or on a window too narrow
/// for the styles and the least preview, that much, which scrolls across.
fn editor_content_width(ctx: crate::ctx::Ctx<'_>, editor: &Editor, main: bool) -> f32 {
    let card = editor_card_width(ctx, editor, main);
    if main {
        card.max(side_width(editor, main) + PREVIEW_LEAST + 2.0 * CARD_MARGIN)
    } else {
        card
    }
}

/// The middle's width: on the main profile its preview's, Discord's 400
/// beside the tabs, as wide as the rest allows (up to 480) once they
/// went; a server's the card's.
fn editor_middle_width(ctx: crate::ctx::Ctx<'_>, editor: &Editor, main: bool) -> f32 {
    let content = editor_content_width(ctx, editor, main);
    let rest = content - side_width(editor, main);
    if !main {
        rest
    } else if editor_tabs_shown(rest, main) {
        PREVIEW
    } else {
        (rest - 2.0 * CARD_MARGIN).clamp(PREVIEW_LEAST, PREVIEW + 80.0)
    }
}

/// The editor over the window dimmed by 60%; a click outside the card
/// closes it. The main profile's card is Discord's three columns: what it
/// wears, its preview and its tabs; a narrower window loses the tabs
/// first, then scrolls the card across.
pub fn profile_editor_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let editor = ctx.profiles.editor.get()?;
    let core = ctx.state.profile_editor.as_ref()?;
    let theme = ctx.look.theme;
    let main = core.main();
    let inks = crate::profile::inks(ctx, &editor.shown.look, Mode::Side);
    let card_width = editor_card_width(ctx, editor, main);
    let content_width = editor_content_width(ctx, editor, main);
    let switch_above = switch_above(editor, main);
    let card_height = editor_card_height(ctx, editor, main);
    let middle = crate::profile::editor::card::editor_middle(ctx, editor, core, &inks);
    let mut parts = row![];
    if main && editor.side {
        parts = parts.push(crate::profile::editor::styles::customize(ctx, editor, core));
    }
    let rest = content_width - side_width(editor, main);
    let tabs = editor_tabs_shown(rest, main);
    if main {
        // The preview is a card of its own, its frame round it.
        let width = editor_middle_width(ctx, editor, main);
        let preview = container(middle)
            .width(width)
            .height(Length::Fill)
            .clip(true)
            .style(crate::profile::frame_style(inks, theme.edge, RADIUS, true));
        let dressed = crate::profile::cosmetic::dressed(
            ctx,
            &editor.shown,
            Mode::Side,
            width,
            preview.into(),
        );
        // Room above for its frame's top, which reaches past the card.
        let above =
            crate::profile::cosmetic::frame_room_above(ctx, &editor.shown, Mode::Side, width);
        let preview = container(dressed)
            .padding(Padding {
                top: if tabs { CARD_MARGIN } else { CLOSE_ROOM }.max(above.ceil() + 8.0),
                ..Padding::new(CARD_MARGIN)
            })
            .width(width + 2.0 * CARD_MARGIN)
            .height(Length::Fill);
        // Alone, it's in the middle of what the styles leave.
        parts = if tabs {
            parts.push(preview)
        } else {
            parts.push(
                container(preview)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
        };
    } else {
        parts = parts.push(container(middle).width(Length::Fill).height(Length::Fill));
    }
    if tabs {
        parts = parts.push(editor_tabs(ctx, editor, &inks));
    }
    let parts: Element<'a, Message> = if content_width > card_width {
        scroll_view(parts.width(content_width).height(Length::Fill))
            .across()
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        parts.into()
    };
    let mut card = stack![
        container(parts)
            .id(Id::new(CARD))
            .width(card_width)
            .height(card_height)
            .clip(true)
            .style(crate::profile::frame_style(inks, theme.edge, RADIUS, true))
    ];
    if main {
        card = card.push(
            container(close_button(ctx))
                .width(card_width)
                .align_x(Alignment::End)
                .padding(12),
        );
        if !editor.side {
            card = card.push(placed(
                crate::profile::editor::styles::show_styles(ctx),
                0.0,
                40.0,
            ));
        }
    }
    let card: Element<'a, Message> = if switch_above {
        column![menus::profile_switch(ctx, editor, core), card]
            .spacing(SWITCH - 32.0)
            .width(card_width)
            .into()
    } else {
        card.into()
    };
    // Over the window dimmed as under a dialog.
    let mut layers = stack![
        crate::controls::dimmed(message(Event::Close), crate::controls::DIM),
        container(crate::widgets::motion::grow(opaque(card))).center(Length::Fill)
    ];
    // Its own windows open and close over it.
    let inner = |window| crate::dialog::inner(window, "profile-window");
    if let Some(window) = &editor.style {
        layers = layers.push(inner(crate::profile::name_style::name_style_view(
            ctx,
            window,
            &editor.shown,
        )));
    }
    if let Some(window) = &editor.typing {
        layers = layers.push(inner(crate::profile::typing_style::typing_style_view(
            ctx,
            window,
            &editor.shown,
        )));
    }
    if let Some(draft) = &editor.badges {
        layers = layers.push(inner(badges::view(ctx, draft)));
    }
    if let Some(picker) = &editor.board {
        layers = layers.push(inner(board::view(ctx, editor, picker, core, &inks)));
    }
    if let Some(crop) = &editor.crop {
        let step = crate::crop_step::view(ctx, crop).map(|event| message(Event::Crop(event)));
        layers = layers.push(inner(step));
    }
    if let Some(kind) = editor.wardrobe {
        layers = layers.push(inner(wardrobe::view(ctx, editor, kind, worn(ctx, kind))));
    }
    Some(opaque(layers))
}

/// The SKU of the collectible of `kind` the main profile wears, found among
/// those owned by the pictures it shows; empty for one worn but not found,
/// none for none.
fn worn(ctx: crate::ctx::Ctx<'_>, kind: backcord_core::chat::CollectibleKind) -> Option<String> {
    use backcord_core::chat::{CollectibleKind, Wardrobe};
    // What Discord has, not the preview, which wears what's chosen.
    let profile = &ctx
        .state
        .profile_editor
        .as_ref()?
        .profile
        .as_ref()?
        .fallback;
    let marks: Vec<&str> = match kind {
        CollectibleKind::Effect => return profile.effect.clone(),
        CollectibleKind::Decoration => profile.decoration.as_deref().into_iter().collect(),
        CollectibleKind::Nameplate => ctx
            .state
            .account_nameplate
            .as_ref()
            .map(|plate| &*plate.picture)
            .into_iter()
            .collect(),
        CollectibleKind::Frame => profile
            .frame
            .iter()
            .map(|layer| layer.src.as_str())
            .collect(),
    };
    if marks.is_empty() {
        return None;
    }
    // A decoration's address names its asset, not its SKU.
    let asset = |url: &str| {
        let (_, rest) = url.split_once("avatar-decoration-presets/")?;
        rest.split(['.', '?']).next().map(str::to_owned)
    };
    let owned = match ctx.state.profile_editor.as_ref().map(|core| &core.wardrobe) {
        Some(Wardrobe::Loaded { owned, .. }) => owned.as_slice(),
        _ => &[],
    };
    let found = owned.iter().filter(|item| item.kind == kind).find(|item| {
        marks.iter().any(|mark| {
            mark.contains(item.sku.as_str())
                || item
                    .picture
                    .as_deref()
                    .and_then(asset)
                    .is_some_and(|asset| mark.contains(asset.as_str()))
        })
    });
    Some(found.map(|item| item.sku.clone()).unwrap_or_default())
}

/// The board's note while the profile being edited loads, or after it
/// failed to.
fn board_note(ctx: crate::ctx::Ctx<'_>) -> Option<&'static str> {
    let core = ctx.state.profile_editor.as_ref()?;
    if core.loading() {
        Some(backcord_iced_kit::i18n::tr("Loading the board..."))
    } else if core.profile.is_none() {
        Some(backcord_iced_kit::i18n::tr("Couldn't load the board."))
    } else {
        None
    }
}

/// The tabs beside the main profile: its Board and Activity,
/// as the profile will show them, in the editor's words.
fn editor_tabs<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    inks: &crate::profile::look::Inks,
) -> Element<'a, Message> {
    let look = &editor.shown.look;
    let tab = editor
        .tab
        .filter(|tab| look.tabs.contains(tab))
        .unwrap_or(look.tabs[0]);
    let mut heads = row![].spacing(24);
    for entry in &look.tabs {
        let label = match entry {
            Tab::Board => backcord_iced_kit::i18n::tr("Board"),
            Tab::Activity => backcord_iced_kit::i18n::tr("Activity"),
            Tab::Wishlist | Tab::Friends | Tab::Servers => continue,
        };
        heads = heads.push(crate::controls::tab(
            crate::controls::Tab {
                label,
                chosen: *entry == tab,
                ink: inks.ink,
                rest: inks.ink2,
                bar: inks.ink,
                height: 26.0,
                rest_font: SEMIBOLD,
            },
            message(Event::Tab(*entry)),
        ));
    }
    let rule_ink = if inks.themed {
        faded(inks.ink, 0.12)
    } else {
        ctx.look.theme.line
    };
    column![
        heads,
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style(move |_| rounded(rule_ink, 0)),
        crate::profile::full::editor_tab_page(ctx, editor, tab, inks, board_note(ctx)),
    ]
    .spacing(16)
    .padding(Padding {
        top: 58.0,
        right: 32.0,
        bottom: 22.0,
        left: 8.0,
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Opens the cropper on the picture chosen at `path`: framed as it was last
/// with Better Image Editor, and further in with Unlocked Avatar Zoom.
fn open_crop(
    editor: &mut Editor,
    kind: ProfilePicture,
    path: std::path::PathBuf,
    cx: &Cx<'_>,
) -> Task<Message> {
    use crate::settings::people_plus::Switch;
    let prefs = &cx.layout.prefs;
    let remember = Switch::BetterImageEditor.on(prefs);
    let unlocked = Switch::UnlockedAvatarZoom.on(prefs);
    let core = cx.state().profile_editor.as_ref();
    let server = core.and_then(|core| core.server.clone());
    // A moving avatar takes Nitro; without it an animated PNG or WebP goes
    // still.
    let moves = kind == ProfilePicture::Banner || core.is_some_and(ProfileEditor::animated);
    let target = crate::crop_step::target(kind, server.as_deref());
    let kept = remember
        .then(|| prefs.image_framings.get(&target))
        .flatten();
    let most = if unlocked {
        crate::crop_step::UNLOCKED_ZOOM
    } else {
        crate::crop_step::ZOOM
    };
    let (crop, task) =
        crate::crop_step::Crop::open(kind, target, path, kept, most, moves, remember);
    editor.crop = Some(crop);
    task.map(|event| message(Event::Crop(event)))
}

/// Better Image Editor: the last picture of this profile's `kind`, opened
/// framed as it was, while its file is still there.
fn open_remembered(
    editor: &mut Editor,
    kind: ProfilePicture,
    cx: &Cx<'_>,
) -> Option<Task<Message>> {
    use crate::settings::people_plus::Switch;
    if !Switch::BetterImageEditor.on(&cx.layout.prefs) {
        return None;
    }
    let server = cx
        .state()
        .profile_editor
        .as_ref()
        .and_then(|core| core.server.clone());
    let target = crate::crop_step::target(kind, server.as_deref());
    let path = std::path::PathBuf::from(&cx.layout.prefs.image_framings.get(&target)?.path);
    if !path.is_file() {
        return None;
    }
    Some(open_crop(editor, kind, path, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A theme's code half typed doesn't take the theme off the card.
    #[test]
    fn a_code_half_typed_leaves_the_theme_on_the_card() {
        let kept = Some([0x11_22_33, 0x44_55_66]);
        let mut editor = ProfileEditor {
            profile: Some(chat::OwnProfile::default()),
            theme_top: "#ff00".into(),
            theme_bottom: "#445566".into(),
            kept_theme: kept,
            ..Default::default()
        };
        let theme = |editor: &ProfileEditor| preview(&AppState::default(), editor).profile.theme;
        assert_eq!(theme(&editor), kept);
        editor.theme_top = "#ff0000".into();
        assert_eq!(theme(&editor), Some([0xff_00_00, 0x44_55_66]));
        editor.theme_top.clear();
        editor.theme_bottom.clear();
        assert_eq!(theme(&editor), None, "taken off");
    }

    /// A theme hidden in the bio is kept to be saved, and doesn't show.
    #[test]
    fn the_preview_leaves_out_a_bios_hidden_theme() {
        let code = backcord_core::backcord_discord::profile::to_3y3("[#112233,#445566]");
        let editor = ProfileEditor {
            profile: Some(chat::OwnProfile::default()),
            bio: format!("Hello{code} there"),
            ..Default::default()
        };
        let view = preview(&AppState::default(), &editor);
        assert_eq!(view.profile.bio, "Hello there");
    }

    /// The blanks at a bio's edges show, a time is a time, and a tag in code
    /// is as typed: the preview read them otherwise than the profile.
    #[test]
    fn the_preview_reads_a_bio_as_the_profile_does() {
        let editor = ProfileEditor {
            profile: Some(chat::OwnProfile::default()),
            bio: "  *hi  *\n`<t:0:R> <:pog:5>` <t:0:F>\n ".into(),
            ..Default::default()
        };
        let view = preview(&AppState::default(), &editor);
        let bio = &view.profile.bio;
        assert!(bio.starts_with("  *hi  *\n`<t:0:R> <:pog:5>` "), "{bio}");
        assert!(bio.ends_with("\n "), "{bio}");
        assert!(!bio.contains("<t:0:F>"), "{bio}");
        assert_eq!(view.profile.bio_mentions.len(), 1, "the time out of code");
        // Laid out, the time is on its pill, as in a message.
        let state = AppState::default();
        let look = crate::profile::look::Look::new(&state, &Arc::new(view), None, &[], 0);
        let bio = look.bio.expect("a bio");
        let links = bio.parts.iter().flat_map(|part| &part.runs);
        let times = links.filter_map(|run| run.link.as_deref());
        assert_eq!(times.filter(|link| crate::markdown::timed(link)).count(), 1);
    }

    /// Emoji alone show at the text's size in a bio: only a message's are
    /// large.
    #[test]
    fn a_bio_of_emoji_alone_isnt_large() {
        let editor = ProfileEditor {
            profile: Some(chat::OwnProfile::default()),
            bio: "😀😀".into(),
            ..Default::default()
        };
        let state = AppState::default();
        let view = Arc::new(preview(&state, &editor));
        let look = crate::profile::look::Look::new(&state, &view, None, &[], 0);
        assert!(!look.bio.expect("a bio").jumbo);
    }

    const OLD: &str = "https://cdn/banners/1/old.webp?size=600";
    const NEW: &str = "https://cdn/banners/1/a_new.webp?size=600";

    /// The main profile's editor, its banner at [`OLD`].
    fn edited() -> (AppState, Editor) {
        let mut state = AppState::default();
        state.profile_editor = Some(ProfileEditor {
            profile: Some(chat::OwnProfile {
                banner: Some(OLD.into()),
                ..Default::default()
            }),
            premium: 2,
            ..Default::default()
        });
        let editor = Editor::open(&state, 0);
        (state, editor)
    }

    /// `change` in the core's editor, which the window's takes in.
    fn change(
        state: &mut AppState,
        editor: &mut Editor,
        change: impl FnOnce(&mut ProfileEditor),
    ) -> chat::Profile {
        change(state.edited_profile().expect("open"));
        let core = state.profile_editor.as_ref().expect("open");
        editor.sync(state, core, 0);
        editor.shown.look.profile().clone()
    }

    fn picture() -> PictureEdit {
        PictureEdit::New(chat::PickedPicture {
            mime: "image/gif",
            data: Arc::from(&b"gif"[..]),
            preview: Arc::new(chat::Picture::default()),
            studio: None,
        })
    }

    fn pick_banner(state: &mut AppState, editor: &mut Editor) -> String {
        let card = change(state, editor, |core| {
            core.banner = picture();
            core.picture_edits += 1;
        });
        let banner = card.banner.expect("the one picked");
        assert!(editor.shown.picks(Some(&banner)));
        banner
    }

    /// Choosing an avatar leaves the banner picked before it as it was: a
    /// new name would draw it anew. Reset and Undo let go of each.
    #[test]
    fn a_picked_picture_keeps_its_name_while_the_other_changes() {
        let (mut state, mut editor) = edited();
        let banner = pick_banner(&mut state, &mut editor);
        let card = change(&mut state, &mut editor, |core| {
            core.avatar = picture();
            core.picture_edits += 1;
        });
        assert_eq!(card.banner.as_deref(), Some(&*banner));
        assert!(editor.shown.picks(card.avatar.as_deref()));
        let card = change(&mut state, &mut editor, |core| {
            core.avatar = PictureEdit::Keep;
            core.banner = PictureEdit::Reset;
            core.picture_edits += 1;
        });
        assert_eq!((card.avatar, card.banner), (None, None));
        let card = change(&mut state, &mut editor, |core| {
            core.banner = PictureEdit::Keep;
            core.picture_edits += 1;
        });
        assert_eq!(card.banner.as_deref(), Some(OLD));
        assert!(!editor.shown.picks(Some(&banner)), "let go of");
    }

    /// Once saved, the banner picked goes on showing in place of the address
    /// Discord gave it, whose picture hasn't come, until that changes.
    #[test]
    fn a_saved_picture_stays_on_the_card() {
        let (mut state, mut editor) = edited();
        let banner = pick_banner(&mut state, &mut editor);
        let saved = |core: &mut ProfileEditor| {
            core.banner = PictureEdit::Keep;
            core.profile.as_mut().expect("loaded").banner = Some(NEW.into());
        };
        let card = change(&mut state, &mut editor, saved);
        assert_eq!(card.banner.as_deref(), Some(&*banner));
        assert!(editor.shown.picks(Some(&banner)));
        // Undoing something else since goes back to it.
        let card = change(&mut state, &mut editor, |core| core.picture_edits += 1);
        assert_eq!(card.banner.as_deref(), Some(&*banner));
        let card = change(&mut state, &mut editor, |core| {
            core.profile.as_mut().expect("loaded").banner = Some(OLD.into());
        });
        assert_eq!(card.banner.as_deref(), Some(OLD), "changed elsewhere");
    }

    /// Saved, but not read back: the old banner doesn't come back.
    #[test]
    fn a_saved_picture_stays_when_the_profile_cant_be_read_back() {
        let (mut state, mut editor) = edited();
        let banner = pick_banner(&mut state, &mut editor);
        let card = change(&mut state, &mut editor, |core| {
            core.banner = PictureEdit::Keep;
        });
        assert_eq!(card.banner.as_deref(), Some(&*banner));
    }
}
