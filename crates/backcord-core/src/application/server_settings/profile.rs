//! Server Profile: the server's name, icon, banner colour, traits,
//! description and who sees them, as Discord's client shows them on that
//! page and saves them with `PATCH /guilds/{id}/profile`.

use super::*;
use crate::{
    application::profile_editor::PictureEdit,
    chat::{ServerProfile, ServerSettingsChange, ServerTrait},
};

/// The longest name and description Discord takes, in characters, and the
/// shortest name.
pub const NAME_LIMIT: usize = 100;
pub const NAME_LEAST: usize = 2;
pub const DESCRIPTION_LIMIT: usize = 300;
/// How many traits a server has at most, and how long each is.
const TRAITS: usize = 5;
const TRAIT_LIMIT: usize = 24;
/// The banner colours Discord offers after the icon's own.
pub const BANNERS: [&str; 9] = [
    "#ff1c90", "#e81d1e", "#e86e1d", "#e8c02f", "#71368a", "#029FFC", "#4fe2ca", "#406601",
    "#272727",
];
/// A profile anyone sees, and one only the server's members do.
const PUBLIC: u8 = 1;
const RESTRICTED: u8 = 2;

/// A text of a settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsText {
    Name,
    Description,
    /// A trait of Server Profile's, by its place.
    Trait(usize),
    /// A trait's emoji, by its place: the emoji picker's key, or nothing
    /// for none.
    TraitEmoji(usize),
    /// Server Tag's letters.
    Tag,
    /// Boost Perks' Custom Invite Link.
    Vanity,
    /// Official Messages' custom colour, `rrggbb`.
    OfficialColor,
}

/// Server Profile, with its draft.
#[derive(Clone, Debug)]
pub struct ProfilePage {
    /// What Discord has.
    pub original: ServerProfile,
    pub name: String,
    pub description: String,
    pub icon: PictureEdit,
    /// The banner's colour, `#rrggbb`; none for its icon's.
    pub banner: Option<String>,
    /// All [`TRAITS`] of them, those not used empty.
    pub traits: Vec<ServerTrait>,
    /// Only members see the profile.
    pub private: bool,
}

/// Whether a trait says something: one of spaces alone doesn't.
fn worded(one: &ServerTrait) -> bool {
    !one.label.trim().is_empty()
}

/// `traits` as they're saved: those that say something, without spaces at
/// the ends.
fn kept_traits(traits: &[ServerTrait]) -> Vec<ServerTrait> {
    traits
        .iter()
        .filter(|one| worded(one))
        .map(|one| ServerTrait {
            label: one.label.trim().to_owned(),
            ..one.clone()
        })
        .collect()
}

impl ProfilePage {
    pub(super) fn new(original: ServerProfile) -> Self {
        Self {
            name: original.name.clone(),
            description: original.description.clone(),
            icon: PictureEdit::Keep,
            banner: original.banner.clone(),
            traits: (0..TRAITS)
                .map(|index| original.traits.get(index).cloned().unwrap_or_default())
                .collect(),
            private: original.visibility == Some(RESTRICTED),
            original,
        }
    }

    pub(super) fn write(&mut self, field: SettingsText, text: String) {
        match field {
            SettingsText::Name => self.name = text,
            SettingsText::Description => self.description = text,
            SettingsText::Trait(index) => {
                let Some(slot) = self.traits.get_mut(index) else {
                    return;
                };
                slot.label = text.chars().take(TRAIT_LIMIT).collect();
            }
            SettingsText::TraitEmoji(_)
            | SettingsText::Tag
            | SettingsText::Vanity
            | SettingsText::OfficialColor => {}
        }
    }

    /// Gives the trait at `index` the emoji of the picker's `key`, or none
    /// for an empty one; `animated` says whether a custom one moves.
    pub(super) fn choose_emoji(&mut self, index: usize, key: &str, animated: bool) {
        let Some(slot) = self.traits.get_mut(index) else {
            return;
        };
        (slot.emoji_id, slot.emoji) = match key.rsplit_once(':') {
            Some((name, id)) => (Some(id.to_owned()), Some(name.trim_matches(':').to_owned())),
            None => (None, crate::emoji::discord_name(key)),
        };
        slot.animated = animated && slot.emoji_id.is_some();
    }

    pub(super) fn undo(&mut self) {
        *self = Self::new(std::mem::take(&mut self.original));
    }

    /// Takes a name or icon changed elsewhere, unless the draft changed it.
    #[cfg(feature = "discord")]
    pub(super) fn follow(&mut self, name: String, icon: Option<String>) {
        if self.name == self.original.name {
            self.name.clone_from(&name);
        }
        self.original.name = name;
        self.original.icon = icon;
    }

    /// Whether the profile's privacy may change: Discord said it, and the
    /// server isn't in Server Discovery.
    pub fn may_hide(&self) -> bool {
        self.original.visibility.is_some() && !self.original.discoverable
    }

    /// The traits in use, as they'd be saved: one without words isn't kept.
    pub fn shown_traits(&self) -> impl Iterator<Item = &ServerTrait> {
        self.traits.iter().filter(|one| worded(one))
    }

    /// Whether a trait was given an emoji but no words, which wouldn't be
    /// kept. One Discord has that way holds nothing back.
    pub fn wordless_trait(&self) -> bool {
        self.traits.iter().enumerate().any(|(index, one)| {
            let emoji = one.emoji.is_some() || one.emoji_id.is_some();
            emoji && !worded(one) && self.original.traits.get(index) != Some(one)
        })
    }

    /// Whether Discord takes the name's length.
    pub fn name_fits(&self) -> bool {
        (NAME_LEAST..=NAME_LIMIT).contains(&self.name.trim().chars().count())
    }

    /// The icon as it would be saved: its address, a new one's preview, or
    /// neither.
    pub fn icon(&self) -> (Option<&str>, Option<&Arc<Picture>>) {
        match &self.icon {
            PictureEdit::Keep => (self.original.icon.as_deref(), None),
            PictureEdit::Reset => (None, None),
            PictureEdit::New(picked) => (None, Some(&picked.preview)),
        }
    }

    /// Why the draft can't be saved as it is: a name too short or long, a
    /// trait with an emoji and no words, or a description too long, as Discord's client says it.
    pub fn problem(&self) -> Option<String> {
        if !self.name_fits() {
            return Some(format!(
                "The server name must be between {NAME_LEAST} and {NAME_LIMIT} characters."
            ));
        }
        if self.wordless_trait() {
            return Some("Give each trait with an emoji some words too.".into());
        }
        let description = self.description.trim().chars().count();
        (description > DESCRIPTION_LIMIT)
            .then(|| format!("The description can be up to {DESCRIPTION_LIMIT} characters."))
    }

    /// What saving would change; none when nothing does.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        // Discord may keep spaces or a newline at the ends that the draft
        // trims: they aren't a change until the text is.
        let text = |written: &str, kept: &str| {
            let written = written.trim();
            (written != kept.trim()).then(|| written.to_owned())
        };
        let name = text(&self.name, &self.original.name);
        let description = text(&self.description, &self.original.description);
        let icon = match &self.icon {
            PictureEdit::Keep => None,
            PictureEdit::Reset => self.original.icon.is_some().then_some(None),
            PictureEdit::New(picked) => Some(Some(picked.clone())),
        };
        let banner = (self.banner != self.original.banner).then(|| self.banner.clone());
        let traits = kept_traits(&self.traits);
        let traits = (traits != kept_traits(&self.original.traits)).then_some(traits);
        let was = self.original.visibility == Some(RESTRICTED);
        let visibility =
            (self.private != was).then_some(if self.private { RESTRICTED } else { PUBLIC });
        (name.is_some()
            || description.is_some()
            || icon.is_some()
            || banner.is_some()
            || traits.is_some()
            || visibility.is_some())
        .then_some(ServerSettingsChange::Profile {
            name,
            description,
            icon,
            banner,
            traits,
            visibility,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> ProfilePage {
        ProfilePage::new(ServerProfile {
            name: "Crew".into(),
            description: String::new(),
            icon: Some("https://cdn/icon.png".into()),
            ..Default::default()
        })
    }

    #[test]
    fn a_page_changes_only_what_the_draft_does() {
        let mut page = page();
        assert!(page.change().is_none());
        page.write(SettingsText::Name, " Crew ".into());
        assert!(page.change().is_none(), "spaces at the ends don't count");
        page.write(SettingsText::Description, "Hi".into());
        page.icon = PictureEdit::Reset;
        let Some(ServerSettingsChange::Profile {
            name,
            description,
            icon,
            ..
        }) = page.change()
        else {
            panic!("a change");
        };
        assert_eq!((name, description.as_deref()), (None, Some("Hi")));
        assert!(matches!(icon, Some(None)));
        page.undo();
        assert!(page.change().is_none());
        assert_eq!(page.description, "");
    }

    #[test]
    fn a_banner_traits_and_privacy_are_saved_as_they_differ() {
        let trait_ = |label: &str| ServerTrait {
            emoji: Some("penguin".into()),
            label: label.into(),
            ..Default::default()
        };
        let mut page = ProfilePage::new(ServerProfile {
            name: "Crew".into(),
            traits: vec![trait_("Chill"), trait_("Late")],
            visibility: Some(3),
            ..Default::default()
        });
        assert!(page.change().is_none() && page.may_hide() && !page.private);
        page.write(SettingsText::Trait(0), String::new());
        page.write(SettingsText::Trait(4), "x".repeat(30));
        page.write(SettingsText::Trait(5), "beyond".into());
        page.banner = Some(BANNERS[1].into());
        page.private = true;
        let Some(ServerSettingsChange::Profile {
            name: None,
            banner,
            traits: Some(traits),
            visibility,
            ..
        }) = page.change()
        else {
            panic!("a change");
        };
        assert_eq!(banner, Some(Some("#e81d1e".into())));
        assert_eq!(visibility, Some(2));
        assert_eq!(traits[0], trait_("Late"), "the emptied one is gone");
        assert_eq!((traits.len(), traits[1].label.len()), (2, TRAIT_LIMIT));
        page.undo();
        assert!(page.change().is_none());
    }

    #[test]
    fn a_trait_of_spaces_isnt_kept_and_one_with_only_an_emoji_wants_words() {
        let mut page = page();
        page.write(SettingsText::Trait(0), "   ".into());
        assert!(page.change().is_none() && page.problem().is_none());
        page.choose_emoji(0, "🐧", false);
        assert!(page.wordless_trait() && page.problem().is_some());
        page.write(SettingsText::Trait(0), " Chill ".into());
        assert!(page.problem().is_none());
        let Some(ServerSettingsChange::Profile {
            traits: Some(traits),
            ..
        }) = page.change()
        else {
            panic!("a change");
        };
        assert_eq!(traits.len(), 1);
        assert_eq!(traits[0].label, "Chill");
    }

    #[test]
    fn a_traits_emoji_is_kept_as_discord_names_it() {
        let mut page = page();
        page.write(SettingsText::Trait(0), "Chill".into());
        page.choose_emoji(0, "🐧", true);
        assert_eq!(page.traits[0].emoji.as_deref(), Some("penguin"));
        assert_eq!(
            (&page.traits[0].emoji_id, page.traits[0].animated),
            (&None, false)
        );
        page.choose_emoji(0, "party:123", true);
        assert_eq!(page.traits[0].emoji.as_deref(), Some("party"));
        assert_eq!(page.traits[0].emoji_id.as_deref(), Some("123"));
        assert!(page.traits[0].animated);
        page.choose_emoji(0, "", false);
        assert_eq!(
            page.traits[0],
            ServerTrait {
                label: "Chill".into(),
                ..Default::default()
            }
        );
        page.choose_emoji(9, "🐧", false);
    }

    #[test]
    fn spaces_discord_keeps_at_the_ends_are_no_change() {
        let page = ProfilePage::new(ServerProfile {
            name: "Crew ".into(),
            description: "Hi there\n".into(),
            ..Default::default()
        });
        assert!(page.change().is_none());
    }

    #[test]
    fn a_name_discord_refuses_holds_the_save_back() {
        let mut page = page();
        page.write(SettingsText::Name, "C".into());
        assert!(page.problem().is_some());
        page.write(SettingsText::Name, "C".repeat(NAME_LIMIT + 1));
        assert!(page.problem().is_some());
        page.write(SettingsText::Name, "Co".into());
        assert!(page.problem().is_none());
    }

    #[test]
    #[cfg(feature = "discord")]
    fn a_change_elsewhere_follows_unless_the_draft_changed_it() {
        let mut page = page();
        page.follow("Crew 2".into(), None);
        assert_eq!(page.name, "Crew 2");
        assert!(page.change().is_none());
        page.write(SettingsText::Name, "Mine".into());
        page.follow("Crew 3".into(), None);
        assert_eq!(page.name, "Mine");
        assert_eq!(page.original.name, "Crew 3");
    }
}
