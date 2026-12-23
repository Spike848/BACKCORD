//! Boost Perks: the banner, the invite background and the boost progress
//! bar, each at the boost level that unlocks it, and the Custom Invite
//! Link, as Discord's client shows them on that page and saves them with
//! `PATCH /guilds/{id}` and `PATCH /guilds/{id}/vanity-url`.

use std::sync::Arc;

use crate::{
    application::profile_editor::PictureEdit,
    chat::{GuildSettings, Picture, ServerPicture, ServerSettingsChange},
};

/// Boost Perks, with its draft.
#[derive(Clone, Debug)]
pub struct BoostPage {
    /// What Discord has.
    pub original: GuildSettings,
    pub banner: PictureEdit,
    pub splash: PictureEdit,
    pub progress_bar: bool,
    /// The Custom Invite Link's code as written, empty for none.
    pub vanity: String,
}

/// The longest code Discord takes, in characters.
const VANITY_LIMIT: usize = 25;

impl BoostPage {
    pub(super) fn new(original: GuildSettings) -> Self {
        Self {
            vanity: original.vanity_code.clone().unwrap_or_default(),
            banner: PictureEdit::Keep,
            splash: PictureEdit::Keep,
            progress_bar: original.progress_bar,
            original,
        }
    }

    /// Takes the link's code as typed, a space as a dash, no longer than
    /// Discord takes.
    pub(super) fn write_vanity(&mut self, code: &str) {
        self.vanity = code.replace(' ', "-").chars().take(VANITY_LIMIT).collect();
    }

    /// Whether the server's level unlocks a picture: an invite background
    /// at level 1 (`INVITE_SPLASH`), a banner at 2 (`BANNER`).
    pub fn unlocked(&self, kind: ServerPicture) -> bool {
        let settings = &self.original;
        match kind {
            ServerPicture::Icon | ServerPicture::RoleIcon => true,
            ServerPicture::Webhook | ServerPicture::Emoji | ServerPicture::Sticker => false,
            ServerPicture::Splash => settings.premium_tier >= 1 || settings.has("INVITE_SPLASH"),
            ServerPicture::Banner => settings.premium_tier >= 2 || settings.has("BANNER"),
        }
    }

    /// Whether it may be animated: a banner at level 3
    /// (`ANIMATED_BANNER`); an invite background never.
    pub fn animated(&self, kind: ServerPicture) -> bool {
        let settings = &self.original;
        match kind {
            ServerPicture::Banner => settings.premium_tier >= 3 || settings.has("ANIMATED_BANNER"),
            ServerPicture::Icon
            | ServerPicture::Splash
            | ServerPicture::RoleIcon
            | ServerPicture::Webhook
            | ServerPicture::Emoji
            | ServerPicture::Sticker => false,
        }
    }

    pub(super) fn edit(&mut self, kind: ServerPicture) -> Option<&mut PictureEdit> {
        match kind {
            ServerPicture::Banner => Some(&mut self.banner),
            ServerPicture::Splash => Some(&mut self.splash),
            ServerPicture::Icon
            | ServerPicture::RoleIcon
            | ServerPicture::Webhook
            | ServerPicture::Emoji
            | ServerPicture::Sticker => None,
        }
    }

    /// The banner or background as it would be saved: its address, a new
    /// one's preview, or neither.
    pub fn picture(&self, kind: ServerPicture) -> (Option<&str>, Option<&Arc<Picture>>) {
        let (edit, kept) = match kind {
            ServerPicture::Banner => (&self.banner, self.original.banner.as_deref()),
            ServerPicture::Splash => (&self.splash, self.original.splash.as_deref()),
            ServerPicture::Icon
            | ServerPicture::RoleIcon
            | ServerPicture::Webhook
            | ServerPicture::Emoji
            | ServerPicture::Sticker => return (None, None),
        };
        match edit {
            PictureEdit::Keep => (kept, None),
            PictureEdit::Reset => (None, None),
            PictureEdit::New(picked) => (None, Some(&picked.preview)),
        }
    }

    /// Whether the server may have a Custom Invite Link (`VANITY_URL`),
    /// which Discord gives at level 3 or to a partnered or verified server.
    pub fn vanity_unlocked(&self) -> bool {
        self.original.has("VANITY_URL")
    }

    /// Takes what changed elsewhere, unless the draft changed it; a
    /// GUILD_UPDATE carries the link's code but not its uses.
    pub(super) fn follow(&mut self, settings: GuildSettings) {
        if self.progress_bar == self.original.progress_bar {
            self.progress_bar = settings.progress_bar;
        }
        if self.vanity == self.original.vanity_code.clone().unwrap_or_default() {
            self.vanity = settings.vanity_code.clone().unwrap_or_default();
        }
        let was = std::mem::replace(&mut self.original, settings);
        self.follow_uses(&was);
    }

    /// Lets go of the pictures picked here that Discord took while saving,
    /// so what a save left undone is all that's sent again.
    pub(super) fn landed(&mut self, now: &GuildSettings) {
        if now.banner != self.original.banner {
            self.banner = PictureEdit::Keep;
        }
        if now.splash != self.original.splash {
            self.splash = PictureEdit::Keep;
        }
    }

    /// Keeps the link's uses an answer that left them out had before.
    pub(super) fn follow_uses(&mut self, was: &GuildSettings) {
        if self.original.vanity_uses.is_none() && self.original.vanity_code == was.vanity_code {
            self.original.vanity_uses = was.vanity_uses;
        }
    }

    /// Why the draft can't be saved: a code with more than letters,
    /// numbers and dashes, in Discord's words.
    pub fn problem(&self) -> Option<String> {
        let code = self.vanity.trim();
        (!code
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '-'))
        .then(|| "Custom Invite Links can only contain letters, numbers, or dashes.".to_owned())
    }

    /// What saving would change; none when nothing does.
    pub fn change(&self) -> Option<ServerSettingsChange> {
        let picture = |edit: &PictureEdit, kept: &Option<String>| match edit {
            PictureEdit::Keep => None,
            PictureEdit::Reset => kept.is_some().then_some(None),
            PictureEdit::New(picked) => Some(Some(picked.clone())),
        };
        let banner = picture(&self.banner, &self.original.banner);
        let splash = picture(&self.splash, &self.original.splash);
        let progress_bar =
            (self.progress_bar != self.original.progress_bar).then_some(self.progress_bar);
        let code = self.vanity.trim();
        let vanity = (code
            != self
                .original
                .vanity_code
                .as_deref()
                .unwrap_or_default()
                .trim())
        .then(|| (!code.is_empty()).then(|| code.to_owned()));
        (banner.is_some() || splash.is_some() || progress_bar.is_some() || vanity.is_some())
            .then_some(ServerSettingsChange::Guild {
                system_channel: None,
                system_flags: None,
                default_notifications: None,
                afk_channel: None,
                afk_timeout: None,
                widget: None,
                banner,
                splash,
                progress_bar,
                verification_level: None,
                explicit_content_filter: None,
                vanity,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_picture_unlocks_at_its_level() {
        let at = |premium_tier, features: &[&str]| {
            BoostPage::new(GuildSettings {
                premium_tier,
                features: features
                    .iter()
                    .map(|feature| (*feature).to_owned())
                    .collect(),
                ..Default::default()
            })
        };
        let none = at(0, &[]);
        assert!(!none.unlocked(ServerPicture::Splash) && !none.unlocked(ServerPicture::Banner));
        let one = at(1, &[]);
        assert!(one.unlocked(ServerPicture::Splash) && !one.unlocked(ServerPicture::Banner));
        let two = at(2, &[]);
        assert!(two.unlocked(ServerPicture::Banner) && !two.animated(ServerPicture::Banner));
        assert!(at(0, &["BANNER", "ANIMATED_BANNER"]).animated(ServerPicture::Banner));
    }

    #[test]
    fn a_custom_invite_link_is_changed_or_taken_off() {
        let mut page = BoostPage::new(GuildSettings {
            premium_tier: 3,
            features: vec!["VANITY_URL".into()],
            vanity_code: Some("crew".into()),
            vanity_uses: Some(12),
            ..Default::default()
        });
        assert!(page.vanity_unlocked() && page.change().is_none());
        page.vanity = "crew hq".into();
        assert!(page.problem().is_some());
        page.vanity = "crew-hq".into();
        let Some(ServerSettingsChange::Guild { vanity, .. }) = page.change() else {
            panic!("a change");
        };
        assert_eq!(vanity, Some(Some("crew-hq".into())));
        page.vanity.clear();
        let Some(ServerSettingsChange::Guild { vanity, .. }) = page.change() else {
            panic!("a change");
        };
        assert_eq!(vanity, Some(None), "an empty code takes it off");
        // A GUILD_UPDATE elsewhere keeps the uses it doesn't carry.
        page.vanity = "crew".into();
        page.follow(GuildSettings {
            features: vec!["VANITY_URL".into()],
            vanity_code: Some("crew".into()),
            ..Default::default()
        });
        assert_eq!(page.original.vanity_uses, Some(12));
    }

    #[test]
    fn a_typed_code_has_dashes_for_spaces_and_an_end() {
        let mut page = BoostPage::new(GuildSettings::default());
        page.write_vanity("crew hq");
        assert_eq!(page.vanity, "crew-hq");
        page.write_vanity(&"x".repeat(40));
        assert_eq!(page.vanity.len(), VANITY_LIMIT);
    }

    #[test]
    fn removing_a_picture_discord_has_changes_it() {
        let mut page = BoostPage::new(GuildSettings {
            premium_tier: 2,
            banner: Some("https://cdn/banner.png".into()),
            ..Default::default()
        });
        page.splash = PictureEdit::Reset;
        assert!(page.change().is_none(), "there was no background to remove");
        page.banner = PictureEdit::Reset;
        let Some(ServerSettingsChange::Guild { banner, splash, .. }) = page.change() else {
            panic!("a change");
        };
        assert!(matches!(banner, Some(None)) && splash.is_none());
        assert_eq!(page.picture(ServerPicture::Banner), (None, None));
    }
}
