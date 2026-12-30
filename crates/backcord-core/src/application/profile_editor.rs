//! The editor of this account's Discord profile, as Discord's client has
//! it in two places: the main profile, from Edit Profile, with a display
//! name, pronouns, avatar, bio and a banner colour anyone may set and a
//! banner that takes Nitro; and the profile in one server, from a server's
//! "Edit server profile", with a nickname and pronouns anyone may set and
//! an avatar, banner and bio that take Nitro. See "Editing one's profile"
//! in docs/discord/people.md.

use super::*;
use crate::chat::typing_style::TypingStyle;
use crate::chat::{
    Collectible, CollectibleKind, OwnProfile, Permission, PickedPicture, ProfileChange,
    ProfilePicture, Wardrobe, Wishlist,
};

/// The longest name, pronouns and bio Discord takes, in characters: a
/// server nickname and a display name alike.
pub const NAME_LIMIT: usize = 32;
pub const PRONOUNS_LIMIT: usize = 40;
pub const BIO_LIMIT: usize = 300;

/// Where Discord's client sends someone to get Nitro.
const NITRO_PAGE: &str = "https://discord.com/nitro";

/// A text of the editor's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileText {
    /// The server nickname, or the display name.
    Name,
    Pronouns,
    Bio,
    /// The main profile's banner colour, as `#rrggbb`.
    Colour,
    /// The main profile's theme colours.
    ThemeTop,
    ThemeBottom,
}

/// What becomes of an avatar or banner.
#[derive(Clone, Debug, Default)]
pub enum PictureEdit {
    /// It stays as Discord has it.
    #[default]
    Keep,
    /// It goes, and the fallback's shows: the main profile's in a server,
    /// Discord's default avatar or none in the main profile.
    Reset,
    New(PickedPicture),
}

impl PictureEdit {
    /// Whether `other` is this very choice: a picture by the bytes it was
    /// read into, so one read again is another.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Keep, Self::Keep) | (Self::Reset, Self::Reset) => true,
            (Self::New(one), Self::New(two)) => Arc::ptr_eq(&one.data, &two.data),
            _ => false,
        }
    }
}

/// What the editor held when it last saved, so that what Discord sends back
/// afterwards replaces only what wasn't changed since.
#[derive(Clone, Debug, Default)]
pub struct Sent {
    /// Saving went through; after a failure what Discord sends back is only
    /// what it has, and the editor keeps all that's written.
    pub saved: bool,
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    pub colour: String,
    pub theme: Option<[u32; 2]>,
    pub name_style: Option<crate::chat::NameStyle>,
    pub typing_style: Option<TypingStyle>,
    pub tag: Option<Option<String>>,
    /// The main profile's board as it was sent, when it changed.
    pub board: Option<Vec<crate::chat::ProfileWidget>>,
    /// The avatar and the banner as they went, for [`PictureEdit::same`]:
    /// one chosen since the save stays a change, and the other doesn't.
    pub avatar: PictureEdit,
    pub recent_avatar: Option<crate::chat::RecentAvatar>,
    pub banner: PictureEdit,
}

/// A banner colour that isn't one, as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAColour;

/// The editor of this account's profile.
#[derive(Clone, Debug, Default)]
pub struct ProfileEditor {
    /// The server's id and name, or none for the main profile.
    pub server: Option<String>,
    pub server_name: String,
    /// What Discord has; none while it sends it.
    pub profile: Option<OwnProfile>,
    /// The wishlist its tab shows, asked for when that tab first opens.
    pub wishlist: Wishlist,
    /// The collectibles to choose from, asked for when their choice first
    /// opens.
    pub wardrobe: crate::chat::Wardrobe,
    /// What the account owns of them came, and the shop's are on their way.
    pub shop_coming: bool,
    /// The kind of collectible being worn or taken off, while Discord saves it.
    pub wearing: Option<crate::chat::CollectibleKind>,
    /// Why the last collectible didn't go on.
    pub wear_error: Option<String>,
    /// The collectible last worn went on.
    pub wear_saved: bool,
    /// This account's badges, asked for when their window opens.
    pub badges: crate::chat::OwnBadges,
    /// The badges are being arranged, while Discord saves it.
    pub arranging: bool,
    /// How the last arranging went: none before one.
    pub arranged: Option<Result<(), String>>,
    /// The last avatars, asked for when the avatar's menu opens, and the one
    /// chosen to wear again, which stands before [`Self::avatar`].
    pub recent_avatars: crate::chat::RecentAvatars,
    pub recent_avatar: Option<crate::chat::RecentAvatar>,
    /// The last avatar being taken off the list, by its id.
    pub deleting_avatar: Option<String>,
    /// The main profile's board as changed here: none while it's Discord's.
    pub board: Option<Vec<crate::chat::ProfileWidget>>,
    /// The games offered for the board, while its window is open.
    pub board_games: BoardGames,
    /// A collectible chosen and not yet worn, which the preview wears: its
    /// kind, and its SKU or none to take that kind off.
    pub chosen: Option<(CollectibleKind, Option<String>)>,
    /// As written, starting from the profile.
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    /// The custom emoji in the bio Discord has, which the editor shows by
    /// their `:name:` and saving gives back in Discord's form.
    pub bio_emoji: Vec<crate::chat::CustomEmoji>,
    /// The banner colour, as `#rrggbb`, or empty for Discord's default.
    pub colour: String,
    /// The theme colours and name colours as written, the name's font, and
    /// what Discord has of them, taken from the account's profile when it comes.
    pub theme_top: String,
    pub theme_bottom: String,
    pub name_font: Option<u8>,
    pub name_effect: u8,
    pub name_colours: Vec<u32>,
    pub kept_theme: Option<[u32; 2]>,
    pub kept_style: Option<crate::chat::NameStyle>,
    pub look_loaded: bool,
    /// The custom typing indicator as chosen (Discord's Nitro perk), none
    /// for Discord's own "is typing...", and what Discord has, taken from
    /// the account when the main profile's editor opens.
    pub typing_style: Option<TypingStyle>,
    pub kept_typing: Option<TypingStyle>,
    /// The server tag chosen: none while it stays as it is, then the server's
    /// id, or none for no tag.
    pub chosen_tag: Option<Option<String>>,
    /// The server tag last saved here, which is no longer a change.
    pub kept_tag: Option<Option<String>>,
    /// Saved, or failed part way, and waiting for what Discord now has.
    pub refreshing: bool,
    /// A collectible worn or the badges arranged, and waiting for the
    /// profile that shows them: its answer replaces what Discord has and
    /// leaves what's written.
    pub rereading: bool,
    /// What the last save sent.
    pub sent: Option<Sent>,
    /// How many times a picture was chosen, reset or put back, which says
    /// whether one changed since the save.
    pub picture_edits: u32,
    pub avatar: PictureEdit,
    pub banner: PictureEdit,
    /// A picture being read, for the avatar or the banner.
    pub reading: Option<(ProfilePicture, PathBuf)>,
    /// Whether this account may change its nickname in the server.
    pub may_rename: bool,
    /// This account's Nitro, as `premium_type` gives it: 0 for none.
    pub premium: u8,
    pub saving: bool,
    pub error: Option<String>,
}

impl ProfileEditor {
    /// Waiting for Discord to send the profile.
    pub fn loading(&self) -> bool {
        self.profile.is_none() && self.error.is_none()
    }

    /// Asks Discord for the wishlist the profile says it has. Without a
    /// profile yet it stays loading, for [`Application::own_profile_loaded`];
    /// a profile without a wishlist has an empty one.
    fn ask_wishlist(&mut self) -> Vec<Effect> {
        let Some(profile) = self.profile.as_ref() else {
            self.wishlist = if self.loading() {
                Wishlist::Loading
            } else {
                Wishlist::Failed
            };
            return vec![];
        };
        let Some(place) = profile.fallback.wishlist_place.as_ref() else {
            self.wishlist = Wishlist::Loaded(Vec::new());
            return vec![];
        };
        let id = place.id.clone();
        self.wishlist = Wishlist::Loading;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Wishlist { id },
        ))]
    }

    /// No answer can come any more: what it waited for ends, and what's
    /// written stays, to save again.
    fn stopped(&mut self) {
        if self.loading()
            || self.saving
            || self.arranging
            || self.reading.is_some()
            || self.wearing.is_some()
        {
            self.error = Some(STOPPED.into());
        }
        self.saving = false;
        self.arranging = false;
        self.reading = None;
        self.wearing = None;
        self.refreshing = false;
        self.rereading = false;
        self.sent = None;
        if self.wishlist == Wishlist::Loading {
            self.wishlist = Wishlist::Failed;
        }
        // Without the shop's, it's asked for whole again as it next opens.
        if matches!(self.wardrobe, Wardrobe::Loading) || self.shop_coming {
            self.wardrobe = Wardrobe::Failed(STOPPED.into());
            self.shop_coming = false;
        }
        if matches!(self.badges, crate::chat::OwnBadges::Loading) {
            self.badges = crate::chat::OwnBadges::Failed(STOPPED.into());
        }
        if matches!(self.recent_avatars, crate::chat::RecentAvatars::Loading) {
            self.recent_avatars = crate::chat::RecentAvatars::Failed(STOPPED.into());
        }
        self.deleting_avatar = None;
        if self.board_games.waiting() {
            self.board_games.found = Some(Err(STOPPED.into()));
        }
    }

    /// It edits the main profile, not one server's.
    pub fn main(&self) -> bool {
        self.server.is_none()
    }

    /// Whether this account has Nitro itself, not Basic or Classic, which a
    /// banner and a server's avatar and bio take: Discord's client checks
    /// `canUsePremiumProfileCustomization`.
    pub fn nitro(&self) -> bool {
        self.premium == 2
    }

    /// Whether it has a lesser Nitro, which Discord asks it to upgrade.
    pub fn upgrade(&self) -> bool {
        self.premium != 0 && !self.nitro()
    }

    /// Whether it may set an animated avatar, which Classic may too.
    pub fn animated(&self) -> bool {
        matches!(self.premium, 1 | 2)
    }

    /// Whether this account may choose a custom typing indicator: the main
    /// profile's, with Nitro or Classic, not Basic, as Discord offers it.
    pub fn may_style_typing(&self) -> bool {
        self.main() && matches!(self.premium, 1 | 2)
    }

    /// Whether this account may change a text. Discord shows the banner
    /// colour only without Nitro, which sets a banner instead.
    pub fn may_write(&self, field: ProfileText) -> bool {
        match field {
            ProfileText::Name => self.main() || self.may_rename,
            ProfileText::Pronouns => true,
            ProfileText::Bio => self.main() || self.nitro(),
            ProfileText::Colour => self.main() && !self.nitro(),
            ProfileText::ThemeTop | ProfileText::ThemeBottom => self.main() && self.nitro(),
        }
    }

    /// Whether this account may change a picture.
    pub fn may_picture(&self, kind: ProfilePicture) -> bool {
        match kind {
            ProfilePicture::Avatar => self.main() || self.nitro(),
            ProfilePicture::Banner => self.nitro(),
        }
    }

    /// The avatar or banner as it would be saved: its address, a new one's
    /// preview, or neither when the fallback's shows.
    pub fn picture(&self, kind: ProfilePicture) -> (Option<&str>, Option<&Arc<Picture>>) {
        if let (ProfilePicture::Avatar, Some(recent)) = (kind, &self.recent_avatar) {
            return (Some(recent.picture.as_str()), None);
        }
        let (edit, kept) = match kind {
            ProfilePicture::Avatar => (
                &self.avatar,
                self.profile.as_ref().and_then(|p| p.avatar.as_deref()),
            ),
            ProfilePicture::Banner => (
                &self.banner,
                self.profile.as_ref().and_then(|p| p.banner.as_deref()),
            ),
        };
        match edit {
            PictureEdit::Keep => (kept, None),
            PictureEdit::Reset => (None, None),
            PictureEdit::New(picked) => (None, Some(&picked.preview)),
        }
    }

    /// Whether there's an avatar or banner to reset or remove, as it stands
    /// or as chosen.
    pub fn resettable(&self, kind: ProfilePicture) -> bool {
        let (kept, new) = self.picture(kind);
        kept.is_some() || new.is_some()
    }

    /// The banner colour as written: none for Discord's default, and an
    /// error when it isn't a colour.
    pub fn accent(&self) -> Result<Option<u32>, NotAColour> {
        parse_colour(&self.colour)
    }

    /// The theme as written: none when both are empty; one colour alone is
    /// used for both.
    pub fn theme(&self) -> Result<Option<[u32; 2]>, NotAColour> {
        let (top, bottom) = (
            parse_colour(&self.theme_top)?,
            parse_colour(&self.theme_bottom)?,
        );
        Ok(match (top, bottom) {
            (Some(top), Some(bottom)) => Some([top, bottom]),
            (Some(one), None) | (None, Some(one)) => Some([one, one]),
            (None, None) => None,
        })
    }

    /// The name style as chosen: none with no font, effect or colour.
    pub fn name_style(&self) -> Option<crate::chat::NameStyle> {
        self.name_font.map(|font| {
            crate::chat::NameStyle::new(
                font,
                self.name_effect.max(1),
                if self.name_colours.is_empty() {
                    &[0]
                } else {
                    &self.name_colours
                },
            )
        })
    }

    /// Takes the theme and name style from the account's profile, once.
    pub fn fill_look(&mut self, profile: &crate::chat::Profile) {
        if self.look_loaded {
            return;
        }
        self.look_loaded = true;
        self.kept_theme = profile.theme;
        self.kept_style = profile.style.as_deref().copied();
        self.reset_look();
    }

    /// Puts the theme and name style back as Discord has them.
    fn reset_look(&mut self) {
        let [top, bottom] = self
            .kept_theme
            .map_or([None, None], |[top, bottom]| [Some(top), Some(bottom)]);
        self.theme_top = colour_text(top);
        self.theme_bottom = colour_text(bottom);
        let style = self.kept_style.as_ref();
        self.name_font = style.map(|style| style.font);
        self.name_effect = style.map_or(1, |style| style.effect);
        self.name_colours = style.map_or_else(Vec::new, |style| style.colors().to_vec());
    }

    /// A text changed to one longer than Discord takes. One left as
    /// Discord has it doesn't count: Discord kept it, as a bio written where
    /// its limit was higher, and saving leaves it as it is.
    pub fn too_long(&self) -> Option<ProfileText> {
        let profile = self.profile.as_ref();
        [
            (
                ProfileText::Name,
                &self.name,
                profile.map(|kept| &kept.name),
                NAME_LIMIT,
            ),
            (
                ProfileText::Pronouns,
                &self.pronouns,
                profile.map(|kept| &kept.pronouns),
                PRONOUNS_LIMIT,
            ),
            (
                ProfileText::Bio,
                &self.bio,
                profile.map(|kept| &kept.bio),
                BIO_LIMIT,
            ),
        ]
        .into_iter()
        .find(|(field, text, kept, limit)| {
            let changed = |kept: &String| match field {
                ProfileText::Bio => *text != kept,
                _ => text.trim() != kept.trim(),
            };
            text.chars().count() > *limit && kept.is_none_or(changed)
        })
        .map(|(field, ..)| field)
    }

    /// What saving would change; none when nothing does.
    pub fn change(&self) -> Option<ProfileChange> {
        if self.refreshing {
            return None;
        }
        let profile = self.profile.as_ref()?;
        // Spaces or lines at the edges, which Discord may have kept, change
        // nothing: what's saved goes without them. The bio's show, so it
        // goes as written.
        let text = |field: ProfileText, written: &str, kept: &str| {
            let written = written.trim();
            (self.may_write(field) && written != kept.trim()).then(|| written.to_owned())
        };
        let picture = |kind: ProfilePicture, edit: &PictureEdit, kept: &Option<String>| {
            let change = match edit {
                PictureEdit::Keep => None,
                PictureEdit::Reset => kept.is_some().then_some(None),
                PictureEdit::New(picked) => Some(Some(picked.clone())),
            };
            change.filter(|_| self.may_picture(kind))
        };
        let change = ProfileChange {
            name: text(ProfileText::Name, &self.name, &profile.name),
            pronouns: text(ProfileText::Pronouns, &self.pronouns, &profile.pronouns),
            bio: {
                let written = shown_bio(&self.bio);
                (self.may_write(ProfileText::Bio) && written != shown_bio(&profile.bio))
                    .then(|| written.to_owned())
            },
            avatar: picture(ProfilePicture::Avatar, &self.avatar, &profile.avatar),
            banner: picture(ProfilePicture::Banner, &self.banner, &profile.banner),
            primary_server: self
                .chosen_tag
                .clone()
                .filter(|chosen| self.main() && Some(chosen) != self.kept_tag.as_ref()),
            theme: self
                .theme()
                .ok()
                .filter(|theme| self.may_write(ProfileText::ThemeTop) && *theme != self.kept_theme),
            name_style: {
                let style = self.name_style();
                (self.may_write(ProfileText::ThemeTop) && style != self.kept_style).then_some(style)
            },
            accent: self
                .accent()
                .ok()
                .filter(|accent| self.may_write(ProfileText::Colour) && *accent != profile.accent),
            // The main profile's alone; going back to Discord's own line
            // sends none.
            typing_style: (self.main() && self.typing_style != self.kept_typing)
                .then(|| self.typing_style.clone()),
            recent_avatar: self
                .recent_avatar
                .as_ref()
                .filter(|_| self.main())
                .map(|recent| recent.id.clone()),
            board: self.board_changes(),
        };
        let some = change.name.is_some()
            || change.pronouns.is_some()
            || change.bio.is_some()
            || change.avatar.is_some()
            || change.banner.is_some()
            || change.accent.is_some()
            || change.theme.is_some()
            || change.primary_server.is_some()
            || change.name_style.is_some()
            || change.typing_style.is_some()
            || change.recent_avatar.is_some()
            || !change.board.is_empty();
        some.then_some(change)
    }
}

/// A colour as written, as `#rgb` or `#rrggbb`: none when empty.
/// A colour as written, `#rrggbb`, `#rgb` or either without the `#`;
/// none for nothing written.
pub fn parse_colour(text: &str) -> Result<Option<u32>, NotAColour> {
    let colour = text.trim();
    if colour.is_empty() {
        return Ok(None);
    }
    let hex = colour.strip_prefix('#').unwrap_or(colour);
    // Parsing a number would take a sign, as in `+12345`.
    if !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(NotAColour);
    }
    let hex = match hex.len() {
        3 => hex.chars().flat_map(|digit| [digit, digit]).collect(),
        6 => hex.to_owned(),
        _ => return Err(NotAColour),
    };
    u32::from_str_radix(&hex, 16)
        .map(Some)
        .map_err(|_| NotAColour)
}

/// A colour as the editor writes it.
fn colour_text(accent: Option<u32>) -> String {
    accent
        .map(|accent| format!("#{accent:06x}"))
        .unwrap_or_default()
}

/// An account's place in a Nitro Squad, Discord's group plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NitroSquad {
    /// It pays for the squad.
    Owner,
    /// The owner's plan gives it Nitro.
    Member,
}

impl Application {
    /// Opens the editor of this account's main profile, as Edit Profile
    /// does, and asks Discord for it.
    pub(super) fn edit_profile(&mut self) -> Vec<Effect> {
        if self.state.discord_user.is_none() {
            return vec![];
        }
        self.state.profile_editor_changed();
        let typing = self.account_typing_style();
        self.state.profile_editor = Some(ProfileEditor {
            premium: self.premium_type(),
            typing_style: typing.clone(),
            kept_typing: typing,
            ..Default::default()
        });
        // The theme and name style come with the profile it reads.
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server: None },
        ))]
    }

    /// Opens the editor of this account's profile in a Discord server, by
    /// its server id or one of its channels' room ids, and asks Discord for
    /// the profile.
    pub(super) fn edit_server_profile(&mut self, place: String) -> Vec<Effect> {
        let guild = discord::parse_server(&place)
            .or_else(|| discord::parse_room(&place).map(|(guild, _)| guild));
        let Some(server) = guild.map(discord::server_id) else {
            return vec![];
        };
        if !self
            .menu_choices(&server)
            .contains(&MenuChoice::EditServerProfile)
        {
            return vec![];
        }
        let server_name = self
            .state
            .servers
            .iter()
            .find(|known| known.id == server)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        self.state.profile_editor_changed();
        self.state.profile_editor = Some(ProfileEditor {
            may_rename: self.may(&server, Permission::ChangeNickname)
                || self.may(&server, Permission::ManageNicknames),
            premium: self.premium_type(),
            server: Some(server.clone()),
            server_name,
            ..Default::default()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile {
                server: Some(server),
            },
        ))]
    }

    /// The profile being edited waits for no answer any more.
    pub(super) fn profile_editor_stopped(&mut self) {
        self.board_move_stopped();
        if let Some(editor) = self.state.edited_profile() {
            editor.stopped();
        }
    }

    /// This account's Nitro, as `premium_type` gives it: 0 for none.
    pub fn premium_type(&self) -> u8 {
        #[cfg(feature = "discord")]
        if let Some(account) = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
        {
            return account.premium_type;
        }
        0
    }

    /// This account's custom typing indicator, as READY and USER_UPDATE
    /// give it: none for Discord's own line.
    pub fn account_typing_style(&self) -> Option<TypingStyle> {
        #[cfg(feature = "discord")]
        if let Some(account) = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
        {
            return account.typing_style.clone();
        }
        None
    }

    /// This account's place in a Nitro Squad, as READY gives it, if its
    /// Nitro comes from one.
    pub fn nitro_squad(&self) -> Option<NitroSquad> {
        #[cfg(feature = "discord")]
        if let Some(account) = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
        {
            use backcord_discord::service::{SQUAD_MEMBER, SQUAD_OWNER};
            return match account.premium_group {
                SQUAD_OWNER => Some(NitroSquad::Owner),
                SQUAD_MEMBER => Some(NitroSquad::Member),
                _ => None,
            };
        }
        None
    }

    /// Opens the editor's wishlist tab: asks Discord the first time, and again
    /// after a failure. While the profile is still on its way, that waits for
    /// it, which says where the wishlist is.
    pub(super) fn open_wishlist(&mut self) -> Vec<Effect> {
        let Some(editor) = self.state.edited_profile() else {
            return vec![];
        };
        match editor.wishlist {
            Wishlist::Unasked | Wishlist::Failed | Wishlist::Hidden => editor.ask_wishlist(),
            Wishlist::Loading | Wishlist::Loaded(_) => vec![],
        }
    }

    /// Opens the choice of collectibles: asks Discord the first time, and
    /// again after a failure. Only the main profile wears them.
    pub(super) fn open_wardrobe(&mut self) -> Vec<Effect> {
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return vec![];
        };
        editor.wear_error = None;
        match editor.wardrobe {
            Wardrobe::Unasked | Wardrobe::Failed(_) => {
                editor.wardrobe = Wardrobe::Loading;
                vec![Effect::Backend(Command::Discord(DiscordCommand::Wardrobe))]
            }
            Wardrobe::Loading | Wardrobe::Loaded { .. } => vec![],
        }
    }

    pub(super) fn wardrobe_loaded(&mut self, wardrobe: Wardrobe) {
        if let Some(editor) = self.state.edited_profile() {
            editor.wardrobe = wardrobe;
            editor.shop_coming = false;
        }
    }

    /// What the account owns came: it's there to choose from while the
    /// shop's is on its way. The shop's already there, from an answer to an
    /// editor closed since, stays.
    pub(super) fn wardrobe_owned(&mut self, mine: Vec<Collectible>) {
        let Some(editor) = self.state.edited_profile() else {
            return;
        };
        if let Wardrobe::Loaded { owned, .. } = &mut editor.wardrobe {
            *owned = mine;
        } else {
            editor.wardrobe = Wardrobe::Loaded {
                owned: mine,
                shop: Vec::new(),
            };
            editor.shop_coming = true;
        }
    }

    /// What the shop sells came, after what the account owns.
    pub(super) fn wardrobe_shop(&mut self, sold: Vec<Collectible>) {
        if let Some(editor) = self.state.edited_profile()
            && let Wardrobe::Loaded { shop, .. } = &mut editor.wardrobe
        {
            *shop = sold;
            editor.shop_coming = false;
        }
    }

    /// Opens the badges' window: asks Discord for them, keeping those shown
    /// meanwhile. Only the main profile has them.
    pub(super) fn open_badges(&mut self) -> Vec<Effect> {
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return vec![];
        };
        editor.arranged = None;
        if !matches!(editor.badges, crate::chat::OwnBadges::Loaded(_)) {
            editor.badges = crate::chat::OwnBadges::Loading;
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::OwnBadges))]
    }

    pub(super) fn own_badges_loaded(&mut self, badges: crate::chat::OwnBadges) {
        if let Some(editor) = self.state.edited_profile() {
            // A failure keeps what was shown.
            if !(matches!(badges, crate::chat::OwnBadges::Failed(_))
                && matches!(editor.badges, crate::chat::OwnBadges::Loaded(_)))
            {
                editor.badges = badges;
            }
        }
    }

    /// Saves the badges' order and which are hidden, one save at a time.
    pub(super) fn arrange_badges(&mut self, order: Vec<u32>, hidden: Vec<u32>) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.main() && !editor.arranging)
        else {
            return vec![];
        };
        editor.arranging = true;
        editor.arranged = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ArrangeBadges { order, hidden },
        ))]
    }

    /// The badges were arranged, or weren't: they, and the profile that
    /// shows them, are asked for again.
    pub(super) fn badges_arranged(&mut self, result: Result<(), String>) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.arranging)
        else {
            return vec![];
        };
        editor.arranging = false;
        editor.rereading = true;
        editor.arranged = Some(result);
        vec![
            Effect::Backend(Command::Discord(DiscordCommand::OwnBadges)),
            Effect::Backend(Command::Discord(DiscordCommand::OwnProfile {
                server: None,
            })),
        ]
    }

    /// Chooses a collectible for the preview to wear, or with none forgets
    /// the choice. A profile effect not seen yet is asked for, to play it.
    pub(super) fn choose_collectible(
        &mut self,
        chosen: Option<(CollectibleKind, Option<String>)>,
    ) -> Vec<Effect> {
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return vec![];
        };
        if editor.chosen == chosen {
            return vec![];
        }
        editor.chosen.clone_from(&chosen);
        editor.wear_saved = false;
        editor.wear_error = None;
        self.state.profile_editor_changed();
        match chosen {
            Some((CollectibleKind::Effect, Some(sku))) => {
                self.ask_profile_effect(sku).into_iter().collect()
            }
            _ => vec![],
        }
    }

    /// Asks for a profile effect's pictures, unless they're known.
    fn ask_profile_effect(&self, sku: String) -> Option<Effect> {
        let known = &self.state.profile_effects;
        (!known.iter().any(|effect| effect.sku == sku))
            .then(|| Effect::Backend(Command::Discord(DiscordCommand::ProfileEffect { sku })))
    }

    /// Wears a collectible this account owns, or takes its kind off, one at
    /// a time.
    pub(super) fn wear(&mut self, kind: CollectibleKind, sku: Option<String>) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.main() && editor.wearing.is_none())
        else {
            return vec![];
        };
        let owned = match (&editor.wardrobe, sku.as_deref()) {
            (_, None) => true,
            (Wardrobe::Loaded { owned, .. }, Some(sku)) => owned
                .iter()
                .any(|item| item.kind == kind && item.sku == sku),
            _ => false,
        };
        if !owned {
            return vec![];
        }
        editor.wearing = Some(kind);
        editor.wear_error = None;
        editor.wear_saved = false;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Wear {
            kind,
            sku,
        }))]
    }

    /// The collectible went on, or didn't: the profile is asked for again,
    /// so the editor and the account's card wear what Discord now has.
    pub(super) fn worn(
        &mut self,
        kind: CollectibleKind,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.wearing == Some(kind))
        else {
            // Put on from the Shop: Discord has no event for an effect or a
            // frame, so this account's card is read again.
            return match (kind, result) {
                (CollectibleKind::Effect | CollectibleKind::Frame, Ok(())) => {
                    self.own_look_changed()
                }
                _ => vec![],
            };
        };
        editor.wearing = None;
        editor.rereading = true;
        editor.wear_saved = result.is_ok();
        // What went on is what the profile now wears, once it comes again.
        if result.is_ok() {
            editor.chosen = None;
        }
        editor.wear_error = result.err();
        self.state.profile_editor_changed();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server: None },
        ))]
    }

    pub(super) fn wishlist_loaded(&mut self, id: &str, wishlist: Wishlist) {
        self.profile_wishlist_loaded(id, &wishlist);
        let Some(editor) = self.state.edited_profile() else {
            return;
        };
        let asked = editor
            .profile
            .as_ref()
            .and_then(|profile| profile.fallback.wishlist_place.as_ref())
            .is_some_and(|place| place.id == id);
        if asked {
            editor.wishlist = wishlist;
        }
    }

    pub(super) fn own_profile_loaded(
        &mut self,
        server: Option<String>,
        result: Result<OwnProfile, String>,
    ) -> Vec<Effect> {
        let Some(editor) = self.state.edited_profile().filter(|editor| {
            editor.server == server && (editor.loading() || editor.refreshing || editor.rereading)
        }) else {
            return vec![];
        };
        // Read again for a collectible or the badges alone: what's written
        // stays as it is, a change or not against what Discord now has.
        let reread = !editor.loading() && !editor.refreshing;
        editor.rereading = false;
        let refreshed = std::mem::take(&mut editor.refreshing);
        // After a save, what was written since stays, and so does all that's
        // written when the save failed part way.
        let sent = if refreshed { editor.sent.take() } else { None };
        let unchanged = |written: &str, sent: Option<&str>| match sent {
            None => !refreshed,
            Some(sent) => written == sent,
        };
        let kept = sent.as_ref().filter(|sent| sent.saved);
        if let Some(sent) = kept {
            // The list has the new one once it's asked for again.
            if sent.recent_avatar.is_some() || !matches!(sent.avatar, PictureEdit::Keep) {
                editor.recent_avatars = crate::chat::RecentAvatars::Unasked;
            }
            // One chosen while the save was on its way stays a change.
            if editor.avatar.same(&sent.avatar) && editor.recent_avatar == sent.recent_avatar {
                editor.recent_avatar = None;
                editor.avatar = PictureEdit::Keep;
            }
            if editor.banner.same(&sent.banner) {
                editor.banner = PictureEdit::Keep;
            }
        }
        match result {
            // What was saved stays in the editor if it can't be read back.
            Err(error) if refreshed || reread => {
                tracing::warn!(error, "could not read back the saved profile");
            }
            Ok(mut profile) if reread => {
                // What's written as Discord had it follows what it now has.
                if let Some(old) = editor.profile.as_ref() {
                    if editor.name == old.name {
                        editor.name.clone_from(&profile.name);
                    }
                    if editor.pronouns == old.pronouns {
                        editor.pronouns.clone_from(&profile.pronouns);
                    }
                    if editor.bio == old.bio {
                        editor.bio.clone_from(&profile.bio);
                    }
                    if editor.colour == colour_text(old.accent) {
                        editor.colour = colour_text(profile.accent);
                    }
                }
                if let Some(old) = editor
                    .profile
                    .as_mut()
                    .map(|old| &mut old.fallback)
                    .filter(|old| same_board(old, &profile.fallback))
                {
                    keep_board(&mut profile.fallback, old);
                }
                editor.profile = Some(profile);
            }
            Ok(mut profile) => {
                // Custom emoji stay in Discord's form, which the field
                // shows as their pictures.
                let (_, emoji) = crate::chat::named_emoji(&profile.bio);
                for found in emoji {
                    if !editor.bio_emoji.iter().any(|known| known.id == found.id) {
                        editor.bio_emoji.push(pictured(found));
                    }
                }
                if unchanged(&editor.name, kept.map(|sent| sent.name.as_str())) {
                    editor.name.clone_from(&profile.name);
                }
                if unchanged(&editor.pronouns, kept.map(|sent| sent.pronouns.as_str())) {
                    editor.pronouns.clone_from(&profile.pronouns);
                }
                if unchanged(&editor.bio, kept.map(|sent| sent.bio.as_str())) {
                    editor.bio.clone_from(&profile.bio);
                }
                if unchanged(&editor.colour, kept.map(|sent| sent.colour.as_str())) {
                    editor.colour = colour_text(profile.accent);
                }
                // A save that failed part way may have changed the look: what
                // Discord has now is what Undo goes back to.
                if refreshed && kept.is_none() && editor.look_loaded {
                    editor.kept_theme = profile.fallback.theme;
                    editor.kept_style = profile.fallback.style.as_deref().copied();
                }
                // The theme and name style are the main profile's, which is
                // the fallback in a server.
                editor.fill_look(&profile.fallback);
                // Read back after a save, its board keeps the names it has.
                if let Some(old) = editor
                    .profile
                    .as_mut()
                    .map(|old| &mut old.fallback)
                    .filter(|old| same_board(old, &profile.fallback))
                {
                    keep_board(&mut profile.fallback, old);
                }
                editor.profile = Some(profile);
            }
            Err(error) => editor.error = Some(error),
        }
        let mut effects = vec![];
        // The board's games are named once, as the full profile's are.
        if let Some(fallback) = editor
            .profile
            .as_mut()
            .map(|profile| &mut profile.fallback)
            .filter(|fallback| !fallback.board_asked && names_games(&fallback.widgets))
        {
            fallback.board_asked = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ProfileBoard {
                    user: fallback.id.clone(),
                    widgets: fallback.widgets.clone(),
                },
            )));
        }
        // The tab opened before the profile came, so its asking is due.
        if !refreshed && !reread && editor.wishlist == Wishlist::Loading {
            effects.extend(editor.ask_wishlist());
        }
        // The effect worn comes by its SKU alone: its tile and the preview
        // draw it.
        let worn = self
            .state
            .profile_editor
            .as_ref()
            .filter(|editor| editor.main())
            .and_then(|editor| editor.profile.as_ref())
            .and_then(|profile| {
                let effect = profile.fallback.effect.as_deref();
                self.state.cosmetics.effect(effect).map(str::to_owned)
            });
        effects.extend(worn.and_then(|sku| self.ask_profile_effect(sku)));
        // Fast PFP: the picture downloaded for it goes in now.
        // One still on its way stays, for the editor its coming opens.
        if let Some((kind, path, _)) = self.fast_picture.take_if(|(_, _, came)| *came) {
            let read = self.pick_profile_picture(kind, path.clone());
            // Nothing reads it, as without the Nitro a banner takes.
            if read.is_empty() && crate::chat::is_cut(&path) {
                let _ = std::fs::remove_file(&path);
            }
            effects.extend(read);
        }
        effects
    }

    /// Sets the name style its window chose; Discord's usual font with its
    /// usual white is no style at all. Colours are hex, joined by commas.
    pub(super) fn choose_name_style(&mut self, font: u8, effect: u8, colours: &str) {
        let Some(editor) = self.state.edited_profile() else {
            return;
        };
        let colours: Vec<u32> = colours
            .split(',')
            .filter_map(|colour| parse_colour(colour).ok().flatten())
            .collect();
        if font == 11 && effect <= 1 && colours == [0xf0_f0_f2] {
            editor.name_font = None;
            editor.name_effect = 1;
            editor.name_colours.clear();
        } else {
            editor.name_font = Some(font);
            editor.name_effect = effect.max(1);
            editor.name_colours = colours;
        }
    }

    /// Sets the custom typing indicator its window chose, in the main
    /// profile's editor; none, or one that says nothing, is Discord's own
    /// line. Past three emojis are dropped, as Discord takes no more.
    pub(super) fn choose_typing_style(&mut self, style: Option<TypingStyle>) {
        let Some(editor) = self.state.edited_profile().filter(|editor| editor.main()) else {
            return;
        };
        editor.typing_style = style
            .map(|mut style| {
                style.emojis.truncate(crate::chat::typing_style::EMOJIS);
                style
            })
            .filter(|style| !style.is_empty());
    }

    /// Picks the server whose tag to wear; an empty id for no tag.
    pub(super) fn choose_server_tag(&mut self, server: String) {
        if let Some(editor) = self.state.edited_profile() {
            editor.chosen_tag = Some(Some(server).filter(|server| !server.is_empty()));
        }
    }

    /// Writes a field; a custom emoji written or picked into the bio by its
    /// `:name:` is kept with the bio's own and its picture asked for, so the
    /// preview shows it, still or moving, as saving sends it.
    pub(super) fn write_profile(&mut self, field: ProfileText, text: String) -> Vec<Effect> {
        let named = if matches!(field, ProfileText::Bio) && text.contains(':') {
            let known: Vec<crate::chat::CustomEmoji> = self
                .emoji_sets()
                .into_iter()
                .flat_map(|set| set.emoji)
                .collect();
            crate::chat::named_emoji(&crate::chat::wire_emoji(&text, &known)).1
        } else {
            Vec::new()
        };
        let mut pictures = Vec::new();
        if let Some(editor) = self.state.edited_profile() {
            for found in named {
                if !editor.bio_emoji.iter().any(|known| known.id == found.id) {
                    let found = pictured(found);
                    pictures.push(found.picture.clone());
                    editor.bio_emoji.push(found);
                }
            }
            *match field {
                ProfileText::Name => &mut editor.name,
                ProfileText::Pronouns => &mut editor.pronouns,
                ProfileText::Bio => &mut editor.bio,
                ProfileText::Colour => &mut editor.colour,
                ProfileText::ThemeTop => &mut editor.theme_top,
                ProfileText::ThemeBottom => &mut editor.theme_bottom,
            } = text;
        }
        pictures.retain(|picture| !picture.is_empty());
        if pictures.is_empty() {
            return vec![];
        }
        self.load_pictures(pictures)
    }

    /// Reads a picture chosen for the avatar or banner. One chosen while a
    /// save is on its way too: it didn't go with it, and stays a change.
    pub(super) fn pick_profile_picture(
        &mut self,
        kind: ProfilePicture,
        path: PathBuf,
    ) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.may_picture(kind) && editor.profile.is_some())
        else {
            return vec![];
        };
        editor.reading = Some((kind, path.clone()));
        editor.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ProfilePicture { kind, path },
        ))]
    }

    pub(super) fn profile_picture_read(
        &mut self,
        kind: ProfilePicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    ) {
        let Some(editor) = self.state.edited_profile().filter(|editor| {
            editor
                .reading
                .as_ref()
                .is_some_and(|reading| *reading == (kind, path.clone()))
        }) else {
            return;
        };
        editor.reading = None;
        match result {
            // Discord's client offers Nitro instead of an animated avatar.
            Ok(picked)
                if kind == ProfilePicture::Avatar
                    && picked.mime == "image/gif"
                    && !editor.animated() =>
            {
                editor.error = Some("An animated avatar takes Nitro.".into());
            }
            Ok(picked) => {
                editor.picture_edits += 1;
                match kind {
                    ProfilePicture::Avatar => {
                        editor.recent_avatar = None;
                        editor.avatar = PictureEdit::New(picked);
                    }
                    ProfilePicture::Banner => editor.banner = PictureEdit::New(picked),
                }
            }
            Err(error) => editor.error = Some(error),
        }
    }

    /// Goes back to the fallback's avatar or banner, as Discord's Reset
    /// Avatar in a server and Remove Avatar in the main profile do.
    pub(super) fn reset_profile_picture(&mut self, kind: ProfilePicture) {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.may_picture(kind))
        else {
            return;
        };
        let kept = editor.profile.as_ref().and_then(|profile| match kind {
            ProfilePicture::Avatar => profile.avatar.as_ref(),
            ProfilePicture::Banner => profile.banner.as_ref(),
        });
        let edit = if kept.is_some() {
            PictureEdit::Reset
        } else {
            PictureEdit::Keep
        };
        // One chosen before and still being read would come back over this.
        if editor
            .reading
            .as_ref()
            .is_some_and(|(reading, _)| *reading == kind)
        {
            editor.reading = None;
        }
        editor.picture_edits += 1;
        match kind {
            ProfilePicture::Avatar => {
                editor.recent_avatar = None;
                editor.avatar = edit;
            }
            ProfilePicture::Banner => editor.banner = edit,
        }
    }

    /// Puts back what Discord has, dropping a picture being read.
    pub(super) fn undo_profile_edits(&mut self) {
        let Some(editor) = self.state.edited_profile().filter(|editor| !editor.saving) else {
            return;
        };
        let Some(profile) = &editor.profile else {
            return;
        };
        editor.name.clone_from(&profile.name);
        editor.pronouns.clone_from(&profile.pronouns);
        editor.bio.clone_from(&profile.bio);
        editor.colour = colour_text(profile.accent);
        editor.reset_look();
        editor.typing_style.clone_from(&editor.kept_typing);
        editor.chosen_tag = None;
        editor.recent_avatar = None;
        editor.board = None;
        editor.avatar = PictureEdit::Keep;
        editor.banner = PictureEdit::Keep;
        editor.picture_edits += 1;
        editor.reading = None;
        editor.error = None;
    }

    pub(super) fn save_profile(&mut self) -> Vec<Effect> {
        // Discord's answers don't say which save they're for: one at a time.
        let main = self
            .state
            .edited_profile()
            .is_some_and(|editor| editor.main());
        if main && self.board_move.is_some() {
            self.state.notice = Some(own_people::BOARD_BUSY.to_owned());
            return vec![];
        }
        // A bio's `:name:` goes out as Discord has custom emoji, as a
        // message's does: the bio's own first, then any server's.
        let known: Vec<crate::chat::CustomEmoji> = self
            .emoji_sets()
            .into_iter()
            .flat_map(|set| set.emoji)
            .collect();
        let Some(editor) = self
            .state
            .edited_profile()
            // Until the last save is read back there's no telling what
            // changed: what's written since would go with the editor.
            .filter(|editor| !editor.saving && !editor.refreshing && editor.reading.is_none())
        else {
            return vec![];
        };
        if editor.too_long().is_some()
            || (editor.may_write(ProfileText::Colour) && editor.accent().is_err())
            || (editor.may_write(ProfileText::ThemeTop) && editor.theme().is_err())
        {
            return vec![];
        }
        let Some(mut change) = editor.change() else {
            // Nothing to save closes it, as nothing changed.
            self.state.profile_editor_changed();
            self.state.profile_editor = None;
            return vec![];
        };
        if let Some(bio) = change.bio.as_mut() {
            let emoji: Vec<crate::chat::CustomEmoji> =
                editor.bio_emoji.iter().chain(&known).cloned().collect();
            *bio = crate::chat::wire_emoji(bio, &emoji);
        }
        editor.saving = true;
        editor.error = None;
        editor.sent = Some(Sent {
            saved: false,
            name: editor.name.clone(),
            pronouns: editor.pronouns.clone(),
            bio: editor.bio.clone(),
            colour: editor.colour.clone(),
            theme: editor.theme().ok().flatten(),
            name_style: editor.name_style(),
            typing_style: editor.typing_style.clone(),
            tag: editor.chosen_tag.clone(),
            board: editor.board.clone(),
            avatar: editor.avatar.clone(),
            recent_avatar: editor.recent_avatar.clone(),
            banner: editor.banner.clone(),
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveProfile {
                server: editor.server.clone(),
                change: Box::new(change),
            },
        ))]
    }

    pub(super) fn profile_saved(
        &mut self,
        server: Option<String>,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        let Some(editor) = self
            .state
            .edited_profile()
            .filter(|editor| editor.saving && editor.server == server)
        else {
            // A server's tag put on from its settings, with no editor open.
            return match server {
                // This account's board put in another order, on its profile.
                None if self.board_move.is_some() => match self.board_move.take() {
                    Some(moved) => self.board_move_saved(moved, result),
                    None => vec![],
                },
                None => self.server_tag_adopted(result),
                Some(_) => vec![],
            };
        };
        editor.saving = false;
        editor.refreshing = true;
        let sent = editor.sent.get_or_insert_default();
        match result {
            // It stays open, with nothing left to save. A server member's
            // change comes back with GUILD_MEMBER_UPDATE, the main profile's
            // name and avatar with USER_UPDATE; the rest, its tag, name style
            // and theme among them, shows in the profile, fetched again. What
            // was written since the save stays a change.
            Ok(()) => {
                sent.saved = true;
                let sent = sent.clone();
                editor.error = None;
                editor.kept_tag.clone_from(&sent.tag);
                editor.kept_theme = sent.theme;
                editor.kept_style = sent.name_style;
                editor.kept_typing.clone_from(&sent.typing_style);
                if let Some(profile) = editor.profile.as_mut() {
                    sent.name.trim().clone_into(&mut profile.name);
                    sent.pronouns.trim().clone_into(&mut profile.pronouns);
                    shown_bio(&sent.bio).clone_into(&mut profile.bio);
                    profile.accent = parse_colour(&sent.colour).ok().flatten();
                    // Its games have their names and pictures already.
                    if let Some(board) = &sent.board {
                        profile.fallback.widgets.clone_from(board);
                        profile.fallback.board_asked = true;
                        profile.fallback.board_named = true;
                    }
                }
                // One changed since stays a change.
                if editor.board == sent.board {
                    editor.board = None;
                }
            }
            // A save is up to three requests, and those before the one that
            // failed went through. What Discord now has is asked for again,
            // as in the kept profiles, which the service dropped; the editor
            // keeps all that's written, so what didn't go through is still a
            // change.
            Err(error) => editor.error = Some(error),
        }
        // The save dropped the profile the service kept. The main profile's
        // answer fills the account's card too, so it shows what was saved,
        // with no second request; Discord's client also asks no more.
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server },
        ))]
    }

    /// Opens Discord's Nitro page, from the editor's offer.
    pub(super) fn unlock_nitro(&self) -> Vec<Effect> {
        if self.state.profile_editor.is_none() {
            return vec![];
        }
        vec![Effect::OpenPage(NITRO_PAGE.into())]
    }
}

/// A bio as it's saved: with every blank written, as those at its edges show
/// too, and empty when it's nothing else.
fn shown_bio(bio: &str) -> &str {
    if bio.trim().is_empty() { "" } else { bio }
}

/// A bio's custom emoji with the address of its picture, which says whether
/// it moves: Discord serves an animated emoji as a GIF, a still one as a PNG.
#[cfg_attr(
    not(feature = "discord"),
    allow(unused_mut, reason = "only Discord fills it in")
)]
fn pictured(mut emoji: crate::chat::CustomEmoji) -> crate::chat::CustomEmoji {
    #[cfg(feature = "discord")]
    if emoji.picture.is_empty() {
        emoji.picture = backcord_discord::ready::custom_emoji(
            &emoji.id,
            emoji.animated,
            crate::chat::EMOJI_PICTURE_SIZE,
        );
    }
    emoji
}
