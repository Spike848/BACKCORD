//! Discord's badge directory, which a click on a badge of a profile opens:
//! their badges, the one clicked chosen, each with its picture, name, when
//! it was unlocked, how it's unlocked and, for one that levels up, its
//! tiers; and this account's own badges beside, with those it can still
//! unlock. What it shows is Discord's, `GET /users/{id}/badges` and `GET
//! /users/@me/badges`; while those load, or when Discord doesn't give
//! them, it shows the profile's badges as they are.

use super::*;
use crate::chat::{BadgesAnswer, DirectoryBadge, ProfileBadge};

/// A badge clicked on someone's profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadgesOpen {
    /// Their Discord user id, name and avatar.
    pub user: String,
    pub name: String,
    pub avatar: Option<String>,
    /// The badges their profile shows, and which was clicked.
    pub badges: Vec<ProfileBadge>,
    pub clicked: usize,
}

/// The badge directory, while it's open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadgeDirectory {
    /// Whose profile it opened from: their user id, name and avatar.
    pub user: String,
    pub name: String,
    pub avatar: Option<String>,
    /// That profile's badges, and the one clicked.
    pub profile_badges: Vec<ProfileBadge>,
    pub clicked: usize,
    /// Their badges and this account's, once Discord answered.
    pub theirs: Option<BadgesAnswer>,
    pub mine: Option<BadgesAnswer>,
    /// It shows this account's own badges.
    pub own: bool,
    /// The profile it opened from is this account's own.
    pub own_profile: bool,
    /// The badge chosen, by its place in [`BadgeDirectory::badges`].
    pub selected: usize,
    /// This account subscribes to Nitro, which a Nitro badge's Get Nitro
    /// then doesn't offer.
    pub nitro: bool,
}

impl BadgeDirectory {
    /// The badges it lists: this account's (those owned, then those it can
    /// still unlock), or theirs as Discord gives them, else as their
    /// profile shows them.
    pub fn badges(&self) -> std::borrow::Cow<'_, [DirectoryBadge]> {
        let answer = if self.own { &self.mine } else { &self.theirs };
        match answer {
            Some(Ok(badges)) if self.own || !badges.is_empty() => {
                std::borrow::Cow::Borrowed(badges.as_slice())
            }
            _ if self.own => std::borrow::Cow::Borrowed(&[]),
            _ => std::borrow::Cow::Owned(
                self.profile_badges
                    .iter()
                    .map(|badge| DirectoryBadge {
                        name: badge.description.clone(),
                        icon: Some(badge.icon.clone()),
                        owned: true,
                        ..DirectoryBadge::default()
                    })
                    .collect(),
            ),
        }
    }

    /// Discord hasn't answered yet for the badges it shows.
    pub fn loading(&self) -> bool {
        if self.own {
            self.mine.is_none()
        } else {
            self.theirs.is_none()
        }
    }

    /// Why Discord didn't give the badges it shows.
    pub fn failed(&self) -> Option<&str> {
        let answer = if self.own { &self.mine } else { &self.theirs };
        answer.as_ref()?.as_ref().err().map(String::as_str)
    }

    /// Whether `badge` is Nitro's, as the profile badge it's matched to or
    /// its tiers say.
    pub fn is_nitro(&self, badge: &DirectoryBadge) -> bool {
        let premium = |profile: &&ProfileBadge| profile.id.starts_with("premium");
        badge
            .tiers
            .iter()
            .any(|tier| tier.key.starts_with("premium"))
            || !self.own
                && self
                    .profile_badges
                    .iter()
                    .filter(premium)
                    .any(|profile| matches(std::slice::from_ref(badge), profile).is_some())
    }

    /// The badge chosen of those it lists.
    fn select_clicked(&mut self) {
        self.selected = if self.own {
            0
        } else {
            let badges = self.badges();
            self.profile_badges
                .get(self.clicked)
                .and_then(|clicked| matches(&badges, clicked))
                .or_else(|| (self.clicked < badges.len()).then_some(self.clicked))
                .unwrap_or(0)
        };
    }
}

/// The file an address names, which a badge's picture keeps wherever it's
/// served from.
fn file(url: &str) -> &str {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/').next().unwrap_or(path)
}

/// The place in `badges` of the one a profile's badge is: by the picture
/// of its level, then by its own picture, then by its name.
fn matches(badges: &[DirectoryBadge], profile: &ProfileBadge) -> Option<usize> {
    let by_level = profile.level_icon.as_deref().and_then(|level| {
        badges
            .iter()
            .position(|badge| badge.simple_icon.as_deref() == Some(level))
    });
    let picture = file(&profile.icon);
    by_level
        .or_else(|| {
            badges.iter().position(|badge| {
                badge
                    .icon
                    .iter()
                    .chain(badge.tiers.iter().filter_map(|tier| tier.icon.as_ref()))
                    .any(|icon| file(icon) == picture)
            })
        })
        .or_else(|| {
            badges
                .iter()
                .position(|badge| badge.name == profile.description)
        })
}

impl Application {
    /// Opens the badge directory at the badge clicked, and asks Discord for
    /// the badges: theirs, or this account's when it's its own profile.
    pub(super) fn open_badge_directory(&mut self, open: BadgesOpen) -> Vec<Effect> {
        let own_profile = self.state.discord_user.as_deref() == Some(open.user.as_str());
        let mut directory = BadgeDirectory {
            user: open.user,
            name: open.name,
            avatar: open.avatar,
            profile_badges: open.badges,
            clicked: open.clicked,
            theirs: None,
            mine: None,
            own: own_profile,
            own_profile,
            selected: 0,
            nitro: self.discord_nitro(),
        };
        directory.select_clicked();
        let user = (!own_profile).then(|| directory.user.clone());
        self.state.badges = Some(directory);
        self.ask_badges(user)
    }

    /// Asks Discord for someone's badges, or this account's with none.
    fn ask_badges(&mut self, user: Option<String>) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        if !self.state.discord_online {
            self.show_badges(user, Err("Discord is out of reach".to_owned()));
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Badges {
            user,
        }))]
    }

    /// "View Your Badges", or back to theirs.
    pub(super) fn view_own_badges(&mut self, own: bool) -> Vec<Effect> {
        let Some(directory) = self.state.badges.as_mut() else {
            return vec![];
        };
        if directory.own_profile || directory.own == own {
            return vec![];
        }
        directory.own = own;
        directory.select_clicked();
        if own && directory.mine.is_none() {
            return self.ask_badges(None);
        }
        vec![]
    }

    /// Another badge chosen in the list.
    pub(super) fn pick_badge(&mut self, at: usize) {
        if let Some(directory) = self.state.badges.as_mut()
            && at < directory.badges().len()
        {
            directory.selected = at;
        }
    }

    /// What Discord said of someone's badges, or this account's: its own
    /// listed as Discord's directory lists them, those owned first, then
    /// those it can still unlock.
    pub(super) fn show_badges(&mut self, user: Option<String>, result: BadgesAnswer) {
        let Some(directory) = self.state.badges.as_mut() else {
            return;
        };
        if let Err(error) = &result {
            tracing::debug!(%error, "Discord didn't give the badge directory");
        }
        let user_shown = user.is_none() == directory.own;
        match user {
            None => {
                let result = result.map(|badges| {
                    let (owned, rest): (Vec<_>, Vec<_>) =
                        badges.into_iter().partition(|badge| badge.owned);
                    owned.into_iter().chain(rest).collect()
                });
                directory.mine = Some(result);
            }
            Some(user) if user == directory.user => {
                directory.theirs = Some(result);
            }
            Some(_) => return,
        }
        // The list shown changed: the badge clicked is found in it again.
        if user_shown {
            directory.select_clicked();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::DirectoryTier;

    fn profile_badge(id: &str, description: &str, icon: &str) -> ProfileBadge {
        ProfileBadge {
            id: id.into(),
            description: description.into(),
            icon: format!("https://cdn.discordapp.com/badge-icons/{icon}.png"),
            link: None,
            level: None,
            level_icon: None,
        }
    }

    fn opened(app: &mut Application, clicked: usize) -> Vec<Effect> {
        app.dispatch(Action::ShowBadgeDirectory(BadgesOpen {
            user: "7".into(),
            name: "Saky".into(),
            avatar: None,
            badges: vec![
                profile_badge("hypesquad_house_1", "HypeSquad Bravery", "brave"),
                profile_badge("premium", "Subscriber since Nov 19, 2026", "nitro"),
            ],
            clicked,
        }))
    }

    fn nitro() -> DirectoryBadge {
        DirectoryBadge {
            name: "Nitro".into(),
            info: "Subscriber since 19/11/26".into(),
            icon: Some("https://cdn.discordapp.com/assets/content/starter.png".into()),
            owned: true,
            current_tier: Some("starter".into()),
            tiers: vec![
                DirectoryTier {
                    key: "starter".into(),
                    name: "Starter".into(),
                    icon: Some("https://cdn.discordapp.com/badge-icons/nitro.png".into()),
                    owned: true,
                    ..Default::default()
                },
                DirectoryTier {
                    key: "bronze".into(),
                    name: "Bronze".into(),
                    milestone: "1 month".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn a_clicked_badge_opens_the_directory_at_it_once_discord_answers() {
        let mut app = Application::default();
        app.state.discord_online = true;
        app.state.discord_user = Some("1".into());
        let effects = opened(&mut app, 1);
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Badges { user: Some(user) }))]
                if user == "7"
        ));
        let directory = app.state.badges.as_ref().expect("open");
        assert!(directory.loading() && !directory.own);
        // Until Discord answers, the profile's badges show, the clicked one chosen.
        assert_eq!(
            directory.badges()[directory.selected].name,
            "Subscriber since Nov 19, 2026"
        );
        let bravery = DirectoryBadge {
            name: "HypeSquad Bravery".into(),
            icon: Some("https://cdn.discordapp.com/badge-icons/brave.png".into()),
            owned: true,
            ..Default::default()
        };
        // Discord lists Nitro first: the badge clicked is found by its tier's picture.
        app.apply(Event::Badges {
            user: Some("7".into()),
            result: Ok(vec![nitro(), bravery]),
        });
        let directory = app.state.badges.as_ref().expect("open");
        assert_eq!(directory.selected, 0);
        assert!(
            directory.is_nitro(&directory.badges()[0]),
            "its profile badge is premium"
        );
        assert!(!directory.is_nitro(&directory.badges()[1]));
        app.dispatch(Action::PickBadge(1));
        assert_eq!(app.state.badges.as_ref().unwrap().selected, 1);
        app.dispatch(Action::PickBadge(5));
        assert_eq!(
            app.state.badges.as_ref().unwrap().selected,
            1,
            "no such badge"
        );
        // Another person's answer isn't theirs.
        app.apply(Event::Badges {
            user: Some("8".into()),
            result: Ok(vec![]),
        });
        assert_eq!(app.state.badges.as_ref().unwrap().badges().len(), 2);
        app.dispatch(Action::CloseBadgeDirectory);
        assert!(app.state.badges.is_none());
    }

    #[test]
    fn view_your_badges_lists_this_accounts_owned_first_and_goes_back() {
        let mut app = Application::default();
        app.state.discord_online = true;
        app.state.discord_user = Some("1".into());
        let _ = opened(&mut app, 0);
        let effects = app.dispatch(Action::ViewOwnBadges(true));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Badges {
                user: None
            }))]
        ));
        let directory = app.state.badges.as_ref().unwrap();
        assert!(directory.own && directory.loading() && directory.badges().is_empty());
        let locked = DirectoryBadge {
            name: "Quest".into(),
            ..Default::default()
        };
        app.apply(Event::Badges {
            user: None,
            result: Ok(vec![locked, nitro()]),
        });
        let directory = app.state.badges.as_ref().unwrap();
        assert_eq!(
            directory
                .badges()
                .iter()
                .map(|badge| badge.name.as_str())
                .collect::<Vec<_>>(),
            ["Nitro", "Quest"],
            "those owned first"
        );
        assert_eq!(directory.selected, 0);
        // Back to theirs, at the badge clicked; their answer failed, so their
        // profile's show.
        app.apply(Event::Badges {
            user: Some("7".into()),
            result: Err("out of reach".into()),
        });
        assert!(app.dispatch(Action::ViewOwnBadges(false)).is_empty());
        let directory = app.state.badges.as_ref().unwrap();
        assert!(!directory.own);
        assert_eq!(
            directory.badges()[directory.selected].name,
            "HypeSquad Bravery"
        );
        // This account's own are asked once.
        assert!(app.dispatch(Action::ViewOwnBadges(true)).is_empty());
    }

    #[test]
    fn on_its_own_profile_it_shows_this_accounts_badges() {
        let mut app = Application::default();
        app.state.discord_online = true;
        app.state.discord_user = Some("7".into());
        let effects = opened(&mut app, 0);
        assert!(matches!(
            effects.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Badges {
                user: None
            }))]
        ));
        let directory = app.state.badges.as_ref().unwrap();
        assert!(directory.own && directory.own_profile);
        assert!(app.dispatch(Action::ViewOwnBadges(false)).is_empty());
        assert!(
            app.state.badges.as_ref().unwrap().own,
            "nobody else's to go back to"
        );
    }
}
