//! Making a Discord account from the sign-in screen, as Discord's register
//! page does: the form (an email, a display name, a username checked as
//! it's typed, a password, a date of birth and agreeing to Discord's
//! terms) goes to Discord, its captcha shows in BACKCORD's web view or the
//! browser, and the new account's login links it. What Discord finds
//! wrong in the form comes back under each field.

use super::{Application, DiscordLink, Effect, Secret};

/// A register form as it's sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAccount {
    pub email: String,
    pub display_name: String,
    pub username: String,
    pub password: Secret,
    /// The date of birth as typed: day, month and year.
    pub day: String,
    pub month: String,
    pub year: String,
    /// Discord's Terms of Service and Privacy Policy were agreed to.
    pub consent: bool,
}

impl NewAccount {
    /// The date of birth as Discord takes it, `YYYY-MM-DD`, when it's a
    /// day of the calendar.
    pub fn date_of_birth(&self) -> Option<String> {
        let number = |text: &str| text.trim().parse::<u32>().ok();
        let (day, month, year) = (
            number(&self.day)?,
            number(&self.month)?,
            number(&self.year)?,
        );
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        ((1900..=9999).contains(&year) && (1..=days).contains(&day))
            .then(|| format!("{year:04}-{month:02}-{day:02}"))
    }

    /// Every field is filled in, the date is one, and the terms are agreed
    /// to: the form can go.
    pub fn ready(&self) -> bool {
        !self.email.trim().is_empty()
            && !self.username.trim().is_empty()
            && !self.password.expose().is_empty()
            && self.date_of_birth().is_some()
            && self.consent
    }
}

/// The register form's state in the core: the username's check, and what
/// Discord found wrong in the last form sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub username: Option<UsernameCheck>,
    /// Field by field, as Discord names them (`email`, `username`,
    /// `password`, `date_of_birth`, `global_name`, `consent`, ...),
    /// with Discord's words.
    pub errors: Vec<(String, String)>,
}

impl Registration {
    /// What Discord said about `field` in the last form sent.
    pub fn error(&self, field: &str) -> Option<&str> {
        self.errors
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, words)| words.as_str())
    }

    /// What Discord said about fields the form doesn't show.
    pub fn other_errors(&self) -> impl Iterator<Item = &str> {
        self.errors
            .iter()
            .filter(|(name, _)| !FIELDS.contains(&name.as_str()))
            .map(|(_, words)| words.as_str())
    }
}

/// The fields the form shows, by Discord's names.
pub const FIELDS: [&str; 6] = [
    "email",
    "global_name",
    "username",
    "password",
    "date_of_birth",
    "consent",
];

/// A username's check: the name asked about, and Discord's answer, none
/// while it's awaited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsernameCheck {
    pub name: String,
    pub free: Option<bool>,
}

impl Application {
    /// Sends the register form, unless linking is under way or it isn't
    /// complete; the check takes the card over until Discord answers.
    pub(super) fn register_discord(&mut self, account: NewAccount) -> Vec<Effect> {
        if !self.state.may_link_discord()
            || !account.ready()
            || !matches!(self.state.discord_link, None | Some(DiscordLink::Failed(_)))
        {
            return vec![];
        }
        self.state.registration.errors.clear();
        self.state.discord_link = Some(DiscordLink::Checking);
        vec![Effect::RegisterDiscord(account)]
    }

    /// Asks Discord whether the username typed can be had, while no
    /// linking is under way; an empty one forgets the last answer.
    pub(super) fn check_username(&mut self, name: String) -> Vec<Effect> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.state.registration.username = None;
            return vec![];
        }
        if !self.state.may_link_discord()
            || !matches!(self.state.discord_link, None | Some(DiscordLink::Failed(_)))
            || self
                .state
                .registration
                .username
                .as_ref()
                .is_some_and(|check| check.name == name)
        {
            return vec![];
        }
        self.state.registration.username = Some(UsernameCheck {
            name: name.clone(),
            free: None,
        });
        vec![Effect::CheckUsername(name)]
    }

    /// Discord's answer about a username, kept while it's still the one
    /// asked about; none when Discord didn't answer.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn new_username_checked(&mut self, name: String, free: Option<bool>) {
        match &mut self.state.registration.username {
            Some(check) if check.name == name => match free {
                Some(free) => check.free = Some(free),
                None => self.state.registration.username = None,
            },
            _ => {}
        }
    }

    /// Discord refused the form: its mistakes go under their fields, and the
    /// form shows again.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn registration_refused(&mut self, errors: Vec<(String, String)>) {
        if self.state.discord_link.is_none() {
            return;
        }
        self.state.discord_link = None;
        self.state.registration.errors = errors;
    }
}
