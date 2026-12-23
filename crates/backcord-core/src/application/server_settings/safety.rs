//! Safety Setup: what members must have done before they may talk, whose
//! images Discord filters, whether moderators need two-factor
//! authentication, whether pruning is left to administrators, and where
//! Activity Alerts go. As in Discord's client,
//! each choice is saved as it's made, without the bar: with `PATCH
//! /guilds/{id}`, but the two-factor rule with `POST /guilds/{id}/mfa`.

use crate::chat::{GuildSettings, ServerSettingsChange};

/// The highest verification level, a verified phone.
pub const HIGHEST_VERIFICATION: u8 = 4;
/// The explicit content filter's widest, everyone's images.
pub const FILTER_ALL: u8 = 2;

/// The features that say whether Activity Alerts are on: a Community
/// server has them unless it turned them off, another once it turned them
/// on.
const ALERTS_OFF: &str = "RAID_ALERTS_DISABLED";
const ALERTS_ON: &str = "NON_COMMUNITY_RAID_ALERTS";
/// The feature that leaves pruning members to administrators.
const PRUNE_ADMINS: &str = "PRUNE_REQUIRES_ADMIN";

/// A choice on Safety Setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SafetyChoice {
    /// 0 none to 4 a verified phone.
    Verification(u8),
    /// 0 no one's images, 1 those without roles, 2 everyone's.
    ContentFilter(u8),
    /// Moderators need two-factor authentication.
    RequireMfa(bool),
    /// Activity Alerts on or off; on takes a channel for them.
    ActivityAlerts(bool),
    /// The text channel Activity Alerts go to, by its Discord id.
    AlertsChannel(String),
    /// Only administrators and the owner may prune members.
    PruneAdmins(bool),
}

/// Who may change whether moderators need two-factor authentication, as
/// Discord's client decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MfaRule {
    /// The owner, with two-factor authentication on.
    May,
    /// The owner, without it.
    OwnerWithoutMfa,
    /// Anyone else.
    NotOwner,
}

/// Safety Setup, and a choice Discord is taking.
#[derive(Clone, Debug)]
pub struct SafetyPage {
    /// What Discord has.
    pub settings: GuildSettings,
    pub choosing: Option<SafetyChoice>,
    /// How many of AutoMod's rules are on and how many it could have, for a
    /// Community server's checklist; none until Discord sends them.
    pub automod: Option<(usize, usize)>,
}

impl SafetyPage {
    pub(super) fn new(settings: GuildSettings) -> Self {
        Self {
            settings,
            choosing: None,
            automod: None,
        }
    }

    /// A Community server, where Discord takes away the lowest choices.
    pub fn community(&self) -> bool {
        self.settings.has("COMMUNITY")
    }

    /// The verification level shown: the one Discord is taking, or its own.
    pub fn verification(&self) -> u8 {
        match self.choosing {
            Some(SafetyChoice::Verification(level)) => level,
            _ => self.settings.verification_level,
        }
    }

    pub fn content_filter(&self) -> u8 {
        match self.choosing {
            Some(SafetyChoice::ContentFilter(level)) => level,
            _ => self.settings.explicit_content_filter,
        }
    }

    pub fn requires_mfa(&self) -> bool {
        match self.choosing {
            Some(SafetyChoice::RequireMfa(on)) => on,
            _ => self.settings.mfa_level == 1,
        }
    }

    /// Whether Activity Alerts are on, as the server's features say.
    pub fn activity_alerts(&self) -> bool {
        match self.choosing {
            Some(SafetyChoice::ActivityAlerts(on)) => on,
            _ if self.community() => !self.settings.has(ALERTS_OFF),
            _ => self.settings.has(ALERTS_ON),
        }
    }

    /// The channel Activity Alerts go to, by its Discord id: a Community
    /// server's own updates channel until it chooses one.
    pub fn alerts_channel(&self) -> Option<&str> {
        let settings = &self.settings;
        match &self.choosing {
            Some(SafetyChoice::AlertsChannel(channel)) => Some(channel),
            _ => settings
                .safety_alerts_channel
                .as_deref()
                .or(settings.updates_channel.as_deref()),
        }
    }

    /// Whether only administrators and the owner may prune members.
    pub fn prune_admins(&self) -> bool {
        match self.choosing {
            Some(SafetyChoice::PruneAdmins(on)) => on,
            _ => self.settings.has(PRUNE_ADMINS),
        }
    }

    /// The server's features with `feature` put on or taken off.
    fn features(&self, feature: &str, on: bool) -> ServerSettingsChange {
        let mut features: Vec<String> = self
            .settings
            .features
            .iter()
            .filter(|known| *known != feature)
            .cloned()
            .collect();
        if on {
            features.push(feature.to_owned());
        }
        ServerSettingsChange::SafetyFeatures {
            features: Some(features),
            channel: None,
        }
    }

    /// Whether Discord offers a verification level: a Community server
    /// can't have none.
    pub fn offers_verification(&self, level: u8) -> bool {
        level <= HIGHEST_VERIFICATION && (level > 0 || !self.community())
    }

    /// Whether Discord offers a filter: a Community server filters
    /// everyone's.
    pub fn offers_filter(&self, level: u8) -> bool {
        level <= FILTER_ALL && (level == FILTER_ALL || !self.community())
    }

    /// Why the two-factor switch can't move, as Discord's client says it,
    /// if it can't: a Discoverable server keeps it on.
    pub fn mfa_lock(&self, rule: MfaRule) -> Option<&'static str> {
        if self.settings.mfa_level == 1 && self.settings.has("DISCOVERABLE") {
            return Some("2FA is required while this server is in Server Discovery");
        }
        match rule {
            MfaRule::May => None,
            MfaRule::OwnerWithoutMfa => {
                Some("To change this setting, first enable 2FA on your account.")
            }
            MfaRule::NotOwner => Some(
                "This setting can only be changed by a server owner with 2FA enabled on their account.",
            ),
        }
    }

    /// What a choice sends, if Discord offers it and it changes anything.
    pub(super) fn choose(
        &self,
        choice: &SafetyChoice,
        rule: MfaRule,
    ) -> Option<ServerSettingsChange> {
        let settings = &self.settings;
        let guild = |verification_level, explicit_content_filter| ServerSettingsChange::Guild {
            system_channel: None,
            system_flags: None,
            default_notifications: None,
            afk_channel: None,
            afk_timeout: None,
            widget: None,
            banner: None,
            splash: None,
            progress_bar: None,
            verification_level,
            explicit_content_filter,
            vanity: None,
        };
        match *choice {
            SafetyChoice::Verification(level)
                if self.offers_verification(level) && level != settings.verification_level =>
            {
                Some(guild(Some(level), None))
            }
            SafetyChoice::ContentFilter(level)
                if self.offers_filter(level) && level != settings.explicit_content_filter =>
            {
                Some(guild(None, Some(level)))
            }
            SafetyChoice::RequireMfa(on)
                if self.mfa_lock(rule).is_none() && on != (settings.mfa_level == 1) =>
            {
                Some(ServerSettingsChange::MfaLevel(u8::from(on)))
            }
            // Turning them on takes a channel first, as Discord's client
            // says: "Select a channel to turn on Activity Alerts."
            SafetyChoice::ActivityAlerts(on)
                if on != self.activity_alerts() && (!on || self.alerts_channel().is_some()) =>
            {
                Some(if self.community() {
                    self.features(ALERTS_OFF, !on)
                } else {
                    self.features(ALERTS_ON, on)
                })
            }
            // Discord's client leaves this one to the owner.
            SafetyChoice::PruneAdmins(on)
                if rule != MfaRule::NotOwner && on != settings.has(PRUNE_ADMINS) =>
            {
                Some(self.features(PRUNE_ADMINS, on))
            }
            SafetyChoice::AlertsChannel(ref channel)
                if settings.safety_alerts_channel.as_ref() != Some(channel) =>
            {
                Some(ServerSettingsChange::SafetyFeatures {
                    features: None,
                    channel: Some(channel.clone()),
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_community_server_keeps_its_lowest_choices_out_of_reach() {
        let mut page = SafetyPage::new(GuildSettings {
            verification_level: 1,
            ..Default::default()
        });
        assert!(page.offers_verification(0) && page.offers_filter(0));
        page.settings.features = vec!["COMMUNITY".into()];
        assert!(!page.offers_verification(0) && page.offers_verification(4));
        assert!(!page.offers_filter(1) && page.offers_filter(2));
        assert!(
            page.choose(&SafetyChoice::Verification(0), MfaRule::May)
                .is_none()
        );
        assert!(matches!(
            page.choose(&SafetyChoice::Verification(3), MfaRule::May),
            Some(ServerSettingsChange::Guild {
                verification_level: Some(3),
                explicit_content_filter: None,
                ..
            })
        ));
    }

    #[test]
    fn activity_alerts_take_a_channel_then_turn_on_and_off() {
        let alerts = |change| match change {
            Some(ServerSettingsChange::SafetyFeatures { features, channel }) => {
                Some((features, channel))
            }
            _ => None,
        };
        // A Community server's are on until it turns them off, another's
        // off until it turns them on.
        let mut page = SafetyPage::new(GuildSettings::default());
        assert!(!page.activity_alerts());
        page.settings.safety_alerts_channel = Some("7".into());
        assert_eq!(
            alerts(page.choose(&SafetyChoice::ActivityAlerts(true), MfaRule::NotOwner)),
            Some((Some(vec![ALERTS_ON.into()]), None))
        );
        let mut page = SafetyPage::new(GuildSettings {
            features: vec!["COMMUNITY".into(), ALERTS_OFF.into()],
            ..Default::default()
        });
        assert!(!page.activity_alerts());
        let on = SafetyChoice::ActivityAlerts(true);
        assert!(page.choose(&on, MfaRule::May).is_none());
        assert_eq!(
            alerts(page.choose(&SafetyChoice::AlertsChannel("7".into()), MfaRule::May)),
            Some((None, Some("7".into())))
        );
        page.settings.safety_alerts_channel = Some("7".into());
        assert_eq!(
            alerts(page.choose(&on, MfaRule::May)),
            Some((Some(vec!["COMMUNITY".into()]), None))
        );
        page.settings.features.pop();
        assert!(page.activity_alerts() && page.choose(&on, MfaRule::May).is_none());
        assert_eq!(
            alerts(page.choose(&SafetyChoice::ActivityAlerts(false), MfaRule::May)),
            Some((Some(vec!["COMMUNITY".into(), ALERTS_OFF.into()]), None))
        );
    }

    #[test]
    fn only_the_owner_leaves_pruning_to_administrators() {
        let mut page = SafetyPage::new(GuildSettings::default());
        let on = SafetyChoice::PruneAdmins(true);
        assert!(!page.prune_admins() && page.choose(&on, MfaRule::NotOwner).is_none());
        assert!(matches!(
            page.choose(&on, MfaRule::OwnerWithoutMfa),
            Some(ServerSettingsChange::SafetyFeatures { features: Some(features), .. })
                if features == [PRUNE_ADMINS]
        ));
        page.settings.features = vec![PRUNE_ADMINS.into()];
        assert!(page.prune_admins());
    }

    #[test]
    fn only_an_owner_with_2fa_changes_whether_moderators_need_it() {
        let mut page = SafetyPage::new(GuildSettings::default());
        let on = SafetyChoice::RequireMfa(true);
        assert!(page.choose(&on, MfaRule::NotOwner).is_none());
        assert!(page.choose(&on, MfaRule::OwnerWithoutMfa).is_none());
        assert!(matches!(
            page.choose(&on, MfaRule::May),
            Some(ServerSettingsChange::MfaLevel(1))
        ));
        page.settings.mfa_level = 1;
        page.settings.features = vec!["DISCOVERABLE".into()];
        assert_eq!(
            page.mfa_lock(MfaRule::May),
            Some("2FA is required while this server is in Server Discovery")
        );
    }
}
