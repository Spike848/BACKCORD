//! Server Tag: the tag a server's members may wear beside their names,
//! its letters, badge and colours, as Discord's client shows them on that
//! page and saves them with `PATCH /guilds/{id}/profile`.

use crate::chat::{ServerSettingsChange, TagChange, TagSettings};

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
const PETS: &str = "GUILD_TAGS_BADGE_PACK_PETS";
const FLEX: &str = "GUILD_TAGS_BADGE_PACK_FLEX";
const PLANT: &str = "GUILD_TAGS_BADGE_PACK_PLANT";
const CRAWLIES: &str = "GUILD_TAGS_BADGE_PACK_CREEPY_CRAWLIES";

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
    /// The badge's colours, `#rrggbb`.
    pub primary: String,
    pub secondary: String,
}

impl TagPage {
    pub(super) fn new(original: TagSettings) -> Self {
        let (primary, secondary) = (TAG_PALETTES[0].0, TAG_PALETTES[0].1);
        Self {
            enabled: original.tag.is_some(),
            tag: original.tag.clone().unwrap_or_default(),
            badge: original.badge,
            primary: original
                .primary
                .clone()
                .unwrap_or_else(|| primary.to_owned()),
            secondary: original
                .secondary
                .clone()
                .unwrap_or_else(|| secondary.to_owned()),
            original,
        }
    }

    /// The badges this server may choose: those without a pack, those of
    /// the packs it has, and the one it wears.
    pub fn badges(&self) -> impl Iterator<Item = (u8, &'static str)> + '_ {
        TAG_BADGES
            .into_iter()
            .filter(|(badge, _, pack)| {
                pack.is_none_or(|pack| self.original.packs.iter().any(|has| has == pack))
                    || *badge == self.original.badge
            })
            .map(|(badge, name, _)| (badge, name))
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
            (*primary).clone_into(&mut self.primary);
            (*secondary).clone_into(&mut self.secondary);
        }
    }

    /// The palette the colours are, if they're one of Discord's.
    pub fn palette(&self) -> Option<usize> {
        TAG_PALETTES.iter().position(|(primary, secondary, _, _)| {
            primary.eq_ignore_ascii_case(&self.primary)
                && secondary.eq_ignore_ascii_case(&self.secondary)
        })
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
        // A tag saved without colours shows the first palette, as the draft
        // does, and colours compare without their letters' case: neither is
        // a change until the draft picks other colours.
        let colour = |kept: Option<&str>, fallback: &str, drafted: &str| {
            kept.unwrap_or(fallback).eq_ignore_ascii_case(drafted)
        };
        let same = old.tag.as_deref().map(str::trim) == Some(tag)
            && old.badge == self.badge
            && colour(old.primary.as_deref(), TAG_PALETTES[0].0, &self.primary)
            && colour(old.secondary.as_deref(), TAG_PALETTES[0].1, &self.secondary);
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
        self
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
            badge_url: None,
            packs: vec![PETS.into()],
        })
    }

    #[test]
    fn a_tag_without_colours_or_in_capitals_is_no_change() {
        let bare = TagPage::new(TagSettings {
            tag: Some("BUG".into()),
            badge: 6,
            primary: None,
            secondary: None,
            badge_url: None,
            packs: vec![],
        });
        assert!(bare.change().is_none(), "the first palette stands in");
        let capitals = TagPage::new(TagSettings {
            tag: Some("BUG".into()),
            badge: 6,
            primary: Some("#32A070".into()),
            secondary: Some("#57B59E".into()),
            badge_url: None,
            packs: vec![],
        });
        assert!(capitals.change().is_none());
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
            (change.tag.as_str(), change.badge, change.primary.as_str()),
            ("CREW", 21, "#ff1c90")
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
        assert!(page.badges().any(|(badge, _)| badge == 25));
        page.choose_badge(26);
        assert_eq!(page.badge, 6, "the flex pack is locked");
        page.write("A-B");
        assert!(page.problem().is_some(), "letters and numbers only");
    }
}
