//! Server Tag: the tag a server's members may wear beside their names,
//! its letters, badge and colours, as Discord's client shows them on that
//! page and saves them with `PATCH /guilds/{id}/profile`.

use super::{AppState, Application, Command, DiscordCommand, Effect, Page, discord};
use crate::chat::{ProfileChange, ServerSettingsChange, TagChange, TagSettings};

/// What the preview says in place of adopting a tag.
const PREVIEW: &str = "The preview can't change a Discord account.";

/// The fewest and most letters a tag has.
pub const TAG_LEAST: usize = 2;
pub const TAG_LIMIT: usize = 4;

/// The badges Discord's client offers, in its order: each badge type, its
/// name, and the pack feature that unlocks it, if one does. Types 10 to 20
/// can no longer be chosen.
pub const TAG_BADGES: [(u8, &str, Option<&str>); 30] = [
    (0, "Sword badge", None),
    (1, "Water drop badge", None),
    (2, "Skull badge", None),
    (3, "Toadstool badge", None),
    (4, "Moon badge", None),
    (5, "Lightning badge", None),
    (6, "Leaf badge", None),
    (7, "Heart badge", None),
    (8, "Fire badge", None),
    (9, "Compass badge", None),
    (21, "Bunny badge", Some(PETS)),
    (22, "Dog badge", Some(PETS)),
    (23, "Frog badge", Some(PETS)),
    (24, "Goat badge", Some(PETS)),
    (25, "Cat badge", Some(PETS)),
    (26, "Diamond badge", Some(FLEX)),
    (27, "Crown badge", Some(FLEX)),
    (28, "Trophy badge", Some(FLEX)),
    (29, "Money bag badge", Some(FLEX)),
    (30, "Dollar sign badge", Some(FLEX)),
    (31, "Clover badge", Some(PLANT)),
    (32, "Blossom badge", Some(PLANT)),
    (33, "Potted plant badge", Some(PLANT)),
    (34, "Maple leaf badge", Some(PLANT)),
    (35, "Wilted flower badge", Some(PLANT)),
    (36, "Butterfly badge", Some(CRAWLIES)),
    (37, "Snail badge", Some(CRAWLIES)),
    (38, "Caterpillar badge", Some(CRAWLIES)),
    (39, "Spider badge", Some(CRAWLIES)),
    (40, "Bee badge", Some(CRAWLIES)),
];
/// The badges without a pack, in the order the page offers them.
const FREE: [u8; 10] = [6, 0, 7, 8, 1, 2, 4, 5, 9, 3];
/// The badge a new tag starts on.
const FIRST: u8 = 6;
const PETS: &str = "GUILD_TAGS_BADGE_PACK_PETS";
const FLEX: &str = "GUILD_TAGS_BADGE_PACK_FLEX";
const PLANT: &str = "GUILD_TAGS_BADGE_PACK_PLANT";
const CRAWLIES: &str = "GUILD_TAGS_BADGE_PACK_CREEPY_CRAWLIES";
/// Each pack's name.
const PACKS: [(&str, &str); 4] = [
    (PETS, "Pet Badge Pack"),
    (FLEX, "Flex Badge Pack"),
    (PLANT, "Plant Badge Pack"),
    (CRAWLIES, "Creepy Crawlies Badge Pack"),
];

/// Discord's colour pairs for a badge, primary then secondary, with their
/// names.
pub const TAG_PALETTES: [(&str, &str, &str, &str); 13] = [
    ("#ff1c90", "#ff7fc0", "Hot pink", "Light pink"),
    ("#ff8f1c", "#ffae77", "Bright orange", "Peach"),
    ("#eebe1a", "#fffc7f", "Golden yellow", "Light yellow"),
    ("#32a070", "#57b59e", "Teal", "Mint green"),
    ("#32839a", "#71c2d9", "Blue teal", "Light blue"),
    ("#8a43ff", "#bd95ff", "Purple", "Lavender"),
    ("#9b3fe5", "#cc8dff", "Violet", "Mauve"),
    ("#942e8f", "#d46cb5", "Deep purple", "Orchid"),
    ("#d14242", "#ff8989", "Red", "Salmon"),
    ("#814300", "#a88a6c", "Brown", "Tan"),
    ("#717224", "#c3c3c3", "Olive green", "Gray"),
    ("#5d1d47", "#c58fbb", "Burgundy", "Rose"),
    ("#222222", "#cccccc", "Dark gray", "Light gray"),
];

/// Server Tag, with its draft.
#[derive(Clone, Debug)]
pub struct TagPage {
    /// What Discord has.
    pub original: TagSettings,
    /// Enable Server Tag.
    pub enabled: bool,
    pub tag: String,
    pub badge: u8,
    /// The badge's colours, `#rrggbb`; none for the badge's own.
    pub primary: Option<String>,
    pub secondary: Option<String>,
    /// The tag is being put on this account's profile, and why it wasn't.
    pub adopting: bool,
    pub adopt_error: Option<String>,
}

impl TagPage {
    pub(super) fn new(original: TagSettings) -> Self {
        Self {
            enabled: original.tag.is_some(),
            tag: original.tag.clone().unwrap_or_default(),
            badge: if original.tag.is_some() {
                original.badge
            } else {
                FIRST
            },
            primary: original.primary.clone(),
            secondary: original.secondary.clone(),
            adopting: false,
            adopt_error: None,
            original,
        }
    }

    /// The badges this server may choose: those without a pack, those of
    /// the packs it has, and the one it wears.
    pub fn badges(&self) -> impl Iterator<Item = (u8, &'static str)> + '_ {
        let free = FREE
            .into_iter()
            .filter_map(|badge| TAG_BADGES.into_iter().find(|(known, _, _)| *known == badge));
        let packed = TAG_BADGES
            .into_iter()
            .filter(|(badge, _, pack)| pack.is_some_and(|pack| self.unlocked(*badge, pack)));
        free.chain(packed).map(|(badge, name, _)| (badge, name))
    }

    /// The badges of the packs this server hasn't, each with its name and
    /// its pack's.
    pub fn locked(&self) -> impl Iterator<Item = (u8, &'static str, &'static str)> + '_ {
        TAG_BADGES.into_iter().filter_map(|(badge, name, pack)| {
            let pack = pack.filter(|pack| !self.unlocked(badge, pack))?;
            let (_, title) = PACKS.into_iter().find(|(known, _)| *known == pack)?;
            Some((badge, name, title))
        })
    }

    /// Whether the server has `pack`, or already wears `badge` from it.
    fn unlocked(&self, badge: u8, pack: &str) -> bool {
        self.original.packs.iter().any(|has| has == pack)
            || (self.original.tag.is_some() && badge == self.original.badge)
    }

    /// Saving would change the letters members already wear, which takes the
    /// tag off them.
    pub fn renames(&self) -> bool {
        self.enabled
            && self
                .original
                .tag
                .as_deref()
                .is_some_and(|tag| tag.trim() != self.tag.trim())
    }

    /// Whether the badge as Discord drew it is the draft's.
    pub fn drawn(&self) -> bool {
        self.original.tag.is_some() && self.badge == self.original.badge && self.same_colors()
    }

    /// Whether the draft's colours are those Discord has, whatever their
    /// letters' case.
    fn same_colors(&self) -> bool {
        let same = |kept: Option<&str>, drafted: Option<&str>| match (kept, drafted) {
            (Some(kept), Some(drafted)) => kept.eq_ignore_ascii_case(drafted),
            (None, None) => true,
            _ => false,
        };
        same(self.original.primary.as_deref(), self.primary.as_deref())
            && same(
                self.original.secondary.as_deref(),
                self.secondary.as_deref(),
            )
    }

    pub(super) fn write(&mut self, text: &str) {
        self.tag = text.chars().take(TAG_LIMIT).collect();
    }

    pub(super) fn toggle(&mut self) {
        self.enabled = !self.enabled;
    }

    pub(super) fn choose_badge(&mut self, badge: u8) {
        if self.badges().any(|(offered, _)| offered == badge) {
            self.badge = badge;
        }
    }

    pub(super) fn choose_colors(&mut self, palette: usize) {
        if let Some((primary, secondary, _, _)) = TAG_PALETTES.get(palette) {
            self.color(primary, secondary);
        }
    }

    /// Back to the badge's own colours.
    pub(super) fn default_colors(&mut self) {
        self.primary = None;
        self.secondary = None;
    }

    /// Any two colours, 0xrrggbb.
    pub(super) fn custom_colors(&mut self, primary: u32, secondary: u32) {
        self.color(
            &format!("#{:06x}", primary & 0xff_ffff),
            &format!("#{:06x}", secondary & 0xff_ffff),
        );
    }

    fn color(&mut self, primary: &str, secondary: &str) {
        self.primary = Some(primary.to_owned());
        self.secondary = Some(secondary.to_owned());
    }

    /// The palette the colours are, if they're one of Discord's.
    pub fn palette(&self) -> Option<usize> {
        let (mine, other) = (self.primary.as_deref()?, self.secondary.as_deref()?);
        TAG_PALETTES.iter().position(|(primary, secondary, _, _)| {
            primary.eq_ignore_ascii_case(mine) && secondary.eq_ignore_ascii_case(other)
        })
    }

    /// Whether the badge has its own colours.
    pub fn plain(&self) -> bool {
        self.primary.is_none() && self.secondary.is_none()
    }

    /// Why the draft can't be saved: letters Discord won't take, in
    /// Discord's words.
    pub fn problem(&self) -> Option<String> {
        let letters = self.tag.trim();
        let count = letters.chars().count();
        let fits =
            (TAG_LEAST..=TAG_LIMIT).contains(&count) && letters.chars().all(char::is_alphanumeric);
        (self.enabled && !fits)
            .then(|| "You may use max 4 characters, alphabet and numbers.".to_owned())
    }

    /// What saving would change; none when nothing does.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        let old = &self.original;
        if !self.enabled {
            return old.tag.is_some().then_some(ServerSettingsChange::Tag(None));
        }
        let tag = self.tag.trim();
        let same = old.tag.as_deref().map(str::trim) == Some(tag)
            && old.badge == self.badge
            && self.same_colors();
        (!same).then(|| {
            ServerSettingsChange::Tag(Some(TagChange {
                tag: tag.to_owned(),
                badge: self.badge,
                primary: self.primary.clone(),
                secondary: self.secondary.clone(),
            }))
        })
    }

    /// Takes the badge packs a server's features, changed elsewhere, now
    /// unlock.
    pub(super) fn follow(&mut self, features: &[String]) {
        self.original.packs = features
            .iter()
            .filter(|feature| feature.starts_with("GUILD_TAGS_BADGE_PACK_"))
            .cloned()
            .collect();
    }

    /// The page as Discord saved it, keeping the packs its answer leaves
    /// out.
    pub(super) fn carry(mut self, was: &Self) -> Self {
        if self.original.packs.is_empty() {
            self.original.packs.clone_from(&was.original.packs);
        }
        self.adopting = was.adopting;
        self
    }
}

impl AppState {
    /// Whether this account wears `server`'s tag beside its name.
    pub fn wears_tag_of(&self, server: &str) -> bool {
        self.account_profile
            .as_ref()
            .and_then(|profile| profile.tag.as_ref()?.guild)
            .is_some_and(|guild| {
                discord::parse_server(server).is_some_and(|id| id == guild.to_string())
            })
    }
}

impl Application {
    /// Puts the open server's tag, as Discord has it, on this account's
    /// profile: once, until Discord answers.
    pub(super) fn adopt_server_tag(&mut self) -> Vec<Effect> {
        let board = self.board_move.is_some();
        let preview = self.state.preview;
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let (Some(guild), Some(Page::ServerTag(page))) = (
            discord::parse_server(&settings.server),
            settings.page.as_mut(),
        ) else {
            return vec![];
        };
        if page.adopting || page.original.tag.is_none() {
            return vec![];
        }
        page.adopt_error = None;
        if board {
            page.adopt_error = Some(crate::application::own_people::BOARD_BUSY.to_owned());
            return vec![];
        }
        if preview {
            page.adopt_error = Some(PREVIEW.to_owned());
            return vec![];
        }
        page.adopting = true;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SaveProfile {
                server: None,
                change: Box::new(ProfileChange {
                    primary_server: Some(Some(guild.to_owned())),
                    ..Default::default()
                }),
            },
        ))]
    }

    /// Discord took the adopted tag, or didn't. The account's profile is
    /// asked for again, which its card and this page read the tag from.
    pub(in crate::application) fn server_tag_adopted(
        &mut self,
        result: Result<(), String>,
    ) -> Vec<Effect> {
        let Some(page) =
            self.state
                .server_settings
                .as_mut()
                .and_then(|settings| match settings.page.as_mut() {
                    Some(Page::ServerTag(page)) if page.adopting => Some(page),
                    _ => None,
                })
        else {
            return vec![];
        };
        page.adopting = false;
        page.adopt_error = result.err();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OwnProfile { server: None },
        ))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(tag: Option<&str>) -> TagPage {
        TagPage::new(TagSettings {
            tag: tag.map(str::to_owned),
            badge: 6,
            primary: Some("#32a070".into()),
            secondary: Some("#57b59e".into()),
            packs: vec![PETS.into()],
            ..Default::default()
        })
    }

    #[test]
    fn a_tag_without_colours_or_in_capitals_is_no_change() {
        let bare = TagPage::new(TagSettings {
            tag: Some("BUG".into()),
            badge: 6,
            ..Default::default()
        });
        assert!(bare.change().is_none() && bare.plain());
        let capitals = TagPage::new(TagSettings {
            tag: Some("BUG".into()),
            badge: 6,
            primary: Some("#32A070".into()),
            secondary: Some("#57B59E".into()),
            ..Default::default()
        });
        assert!(capitals.change().is_none() && capitals.drawn());
    }

    #[test]
    fn colours_go_back_to_the_badges_own_or_to_any_two() {
        let mut page = page(Some("BUG"));
        page.default_colors();
        assert!(page.plain() && page.palette().is_none() && !page.drawn());
        let Some(ServerSettingsChange::Tag(Some(change))) = page.change() else {
            panic!("a tag");
        };
        assert_eq!((change.primary, change.secondary), (None, None));
        page.custom_colors(0x00_00ff, 0xab_cdef);
        assert_eq!(page.primary.as_deref(), Some("#0000ff"));
        assert_eq!(page.secondary.as_deref(), Some("#abcdef"));
        assert!(!page.plain() && page.palette().is_none());
    }

    #[test]
    fn only_other_letters_take_the_tag_off_its_members() {
        let mut page = page(Some("BUG"));
        page.choose_badge(0);
        assert!(!page.renames());
        page.write("BUGS");
        assert!(page.renames());
        assert!(!self::page(None).renames(), "nobody wears it yet");
    }

    #[test]
    fn a_tag_is_made_whole_and_taken_off_with_its_switch() {
        let mut page = page(None);
        assert!(!page.enabled && page.change().is_none());
        page.toggle();
        assert!(page.problem().is_some(), "no letters yet");
        page.write("CREWS");
        assert_eq!(page.tag, "CREW", "four letters at most");
        page.choose_badge(21);
        page.choose_colors(0);
        assert_eq!(page.problem(), None);
        let Some(ServerSettingsChange::Tag(Some(change))) = page.change() else {
            panic!("a tag");
        };
        assert_eq!(
            (change.tag.as_str(), change.badge, change.primary.as_deref()),
            ("CREW", 21, Some("#ff1c90"))
        );
        let mut worn = self::page(Some("BUG"));
        assert!(worn.change().is_none());
        assert_eq!(worn.palette(), Some(3));
        worn.toggle();
        assert!(matches!(
            worn.change(),
            Some(ServerSettingsChange::Tag(None))
        ));
    }

    #[test]
    fn only_the_packs_the_server_has_are_offered() {
        let mut page = page(Some("BUG"));
        let offered: Vec<u8> = page.badges().map(|(badge, _)| badge).collect();
        assert_eq!(offered[..4], [6, 0, 7, 8], "the leaf first");
        assert_eq!(offered[10..], [21, 22, 23, 24, 25], "then its packs'");
        assert_eq!(page.locked().count(), 15);
        assert_eq!(
            page.locked().next(),
            Some((26, "Diamond badge", "Flex Badge Pack"))
        );
        page.choose_badge(26);
        assert_eq!(page.badge, 6, "the flex pack is locked");
        page.write("A-B");
        assert!(page.problem().is_some(), "letters and numbers only");
    }
}
