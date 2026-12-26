//! What shows by a person's name with Extra Features' Show Me Your Name,
//! Show Roles in Chat and Staff Tags: their other names, their highest role
//! in its colour, and whether they own, administer or moderate the server.
//! A timeline's author tags are worked out as its rows are (each author
//! once a time), and kept with the rows; the member list's marks with its
//! members' looks. Nothing is read while they're all off.

use std::sync::Arc;

use backcord_core::{
    application::{Application, AuthorFacts, Staff},
    chat::ChatMessage,
};
use iced::{
    Alignment, Color, Element,
    widget::{container, text, tooltip},
};

use crate::{
    app::Message,
    controls,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::{CROWN, faded, hex, rounded},
    widgets::Pic,
};

/// Show Me Your Name's formats, in the order its settings offer them: the
/// name shown, then in brackets the username, the display name, or both.
pub const NAME_FORMATS: [&str; 3] = [
    "Name (username)",
    "Name (display name)",
    "Name (display name, username)",
];

/// Which of the three are on, and how: Show Me Your Name's format, Show
/// Roles in Chat, and the staff Staff Tags marks (owner, administrators,
/// moderators).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub names: Option<usize>,
    pub roles: bool,
    pub staff: [bool; 3],
    /// New User Indicator: accounts younger than [`NEW_ACCOUNT_DAYS`].
    pub new_users: bool,
    /// Relationship Indicators: friends, requests and the blocked.
    pub relations: bool,
    /// User Flags: the labels this account gave people.
    pub flags: bool,
    /// User Messages Pronouns and Message Listening Cover.
    pub pronouns: bool,
    pub covers: bool,
    /// Show Badges in Chat and Dead Members.
    pub badges: bool,
    pub departed: bool,
    /// Impersonation Alert (`impersonation.rs`).
    pub lookalikes: bool,
}

impl Shown {
    pub fn of(prefs: &crate::layout::Prefs) -> Self {
        let staff = prefs.staff_tags.unwrap_or(false);
        Self {
            names: prefs
                .show_me_your_name
                .unwrap_or(false)
                .then(|| prefs.name_format.unwrap_or(0).min(NAME_FORMATS.len() - 1)),
            roles: prefs.roles_in_chat.unwrap_or(false),
            staff: [
                staff && prefs.staff_owner.unwrap_or(true),
                staff && prefs.staff_admin.unwrap_or(true),
                staff && prefs.staff_moderator.unwrap_or(true),
            ],
            new_users: prefs.new_user_indicator.unwrap_or(true),
            relations: prefs.relationship_indicators.unwrap_or(true),
            flags: prefs.user_flags.unwrap_or(false),
            pronouns: crate::settings::people_plus::Switch::Pronouns.on(prefs),
            covers: crate::settings::people_plus::Switch::ListeningCover.on(prefs),
            badges: prefs.show_badges_in_chat.unwrap_or(false),
            departed: prefs.dead_members.unwrap_or(false),
            lookalikes: crate::settings::guard_extras_page::is_on(
                prefs,
                crate::settings::guard_extras_page::GuardExtras::Lookalike,
            ),
        }
    }

    pub fn any(&self) -> bool {
        self.names.is_some()
            || self.roles
            || self.staff.contains(&true)
            || self.new_users
            || self.relations
            || self.flags
            || self.pronouns
            || self.covers
            || self.badges
            || self.departed
            || self.lookalikes
    }

    /// Whether Staff Tags marks `staff`.
    pub fn marks(&self, staff: Staff) -> bool {
        self.staff[match staff {
            Staff::Owner => 0,
            Staff::Admin => 1,
            Staff::Moderator => 2,
        }]
    }
}

/// What shows after a message author's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorTags {
    /// Show Me Your Name's other names, such as `(ann)`.
    pub names: Option<String>,
    /// Their highest role, and its colour.
    pub role: Option<(String, Option<u32>)>,
    pub staff: Option<Staff>,
    /// New User Indicator: how many days old the account is, when young.
    pub new_days: Option<u64>,
    /// Relationship Indicators: how this account stands with them.
    pub bond: Option<Bond>,
    /// User Flags: the label this account gave them.
    pub flag: Option<String>,
    /// User Messages Pronouns: theirs, as their profile said.
    pub pronouns: Option<String>,
    /// Message Listening Cover: the cover of what they listen to, and the
    /// song.
    pub cover: Option<(String, String)>,
    /// Show Badges in Chat: their badges, each its icon's hash and name.
    pub badges: Vec<(&'static str, &'static str)>,
    /// Dead Members: they're no longer in the server.
    pub left: bool,
    /// Impersonation Alert: the friend whose name theirs passes for.
    pub lookalike: Option<String>,
}

/// How this account stands with someone, as Relationship Indicators marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bond {
    /// A friend request: sent to this account, or by it.
    Incoming,
    Outgoing,
    Blocked,
}

/// Relationship Indicators' mark for `user`: none for friends (a heart by
/// every friend's name only crowded it), strangers, bots and this account.
pub fn bond(state: &backcord_core::application::AppState, user: &str) -> Option<Bond> {
    use backcord_core::application::Relation;
    if state.is_blocked(user) {
        return Some(Bond::Blocked);
    }
    match state.relation(user) {
        Relation::Incoming => Some(Bond::Incoming),
        Relation::Outgoing => Some(Bond::Outgoing),
        Relation::Friend | Relation::Me | Relation::Bot | Relation::Stranger => None,
    }
}

/// Relationship Indicators' mark: its icon in its colour, with what it
/// means under the pointer.
pub fn bond_mark<'a>(look: crate::look::Look<'a>, bond: Bond, size: f32) -> Element<'a, Message> {
    let theme = look.theme;
    let (icon, ink, tip) = match bond {
        Bond::Incoming => (Icon::UserPlus, theme.secondary, "Sent you a friend request"),
        Bond::Outgoing => (Icon::UserPlus, theme.muted, "Friend request sent"),
        Bond::Blocked => (Icon::Ban, theme.danger, "Blocked"),
    };
    tooltip(
        look.glyph(icon, size as u32, ink),
        controls::tip(theme, backcord_iced_kit::i18n::tr(tip)),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// User Flags' chip: the label in the muted ink on a faint ground.
pub fn flag_chip<'a>(
    look: crate::look::Look<'a>,
    flag: &'a str,
    size: f32,
) -> Element<'a, Message> {
    let ink = look.theme.secondary;
    let ground = Color { a: 0.16, ..ink };
    tooltip(
        container(text(flag).size(size).font(SEMIBOLD).color(ink))
            .padding([1.0, size * 0.4])
            .align_y(Alignment::Center)
            .style(move |_| rounded(ground, 4)),
        controls::tip(look.theme, backcord_iced_kit::i18n::tr("Your local label")),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// `message`'s author's tags in `place`, as `shown` asks; none for
/// someone not on Discord, or with nothing to show.
pub fn author_tags(
    app: &Application,
    place: &str,
    shown: &Shown,
    message: &ChatMessage,
) -> Option<Arc<AuthorTags>> {
    let user = backcord_core::discord::sender_user(&message.sender)?;
    if message.notice.is_some() || !shown.any() {
        return None;
    }
    let wants_facts = shown.names.is_some() || shown.roles;
    let facts = if wants_facts {
        app.author_facts(place, user)
    } else {
        AuthorFacts::default()
    };
    let (left, badges) =
        crate::server_plugins::author_marks(shown.departed, shown.badges, place, user);
    let tags = AuthorTags {
        badges,
        left,
        names: shown
            .names
            .and_then(|format| other_names(format, &message.author, &facts)),
        role: facts.role.filter(|_| shown.roles),
        staff: app.staff(place, user).filter(|staff| shown.marks(*staff)),
        new_days: shown.new_users.then(|| account_days(user)).flatten(),
        bond: shown.relations.then(|| bond(&app.state, user)).flatten(),
        flag: shown
            .flags
            .then(|| backcord_core::backcord_discord::local_notes::FLAGS.of(user))
            .flatten(),
        pronouns: shown
            .pronouns
            .then(|| backcord_core::backcord_discord::people_plus::pronouns(user))
            .flatten(),
        cover: shown
            .covers
            .then(|| crate::people_plus::listening_cover(&app.state, user))
            .flatten(),
        lookalike: (shown.lookalikes && !message.bot)
            .then(|| crate::impersonation::of(&app.state, user, &message.author))
            .flatten(),
    };
    (tags != AuthorTags::default()).then(|| Arc::new(tags))
}

/// How young an account New User Indicator marks, in days.
pub const NEW_ACCOUNT_DAYS: u64 = 14;

/// A Discord account's age in whole days from its id's snowflake, when it's
/// younger than [`NEW_ACCOUNT_DAYS`].
pub fn account_days(user: &str) -> Option<u64> {
    /// When Discord's snowflakes start: 2015 began, in Unix milliseconds.
    const DISCORD_EPOCH: u64 = 1_420_070_400_000;
    const DAY: u64 = 24 * 60 * 60 * 1000;
    let id: u64 = user.parse().ok()?;
    let created = (id >> 22).saturating_add(DISCORD_EPOCH);
    let age = backcord_core::clock::now_ms().checked_sub(created)?;
    (age < NEW_ACCOUNT_DAYS * DAY).then_some(age / DAY)
}

/// New User Indicator's NEW chip, on the theme's green, with the account's
/// age under the pointer.
pub fn new_mark<'a>(look: crate::look::Look<'a>, days: u64, size: f32) -> Element<'a, Message> {
    let theme = look.theme;
    let fill = crate::style::good(theme);
    let chip = container(
        text(backcord_iced_kit::i18n::tr("NEW"))
            .size(size * 0.7)
            .font(BOLD)
            .color(Color::WHITE),
    )
    .padding([0.0, size * 0.28])
    .height(size + 2.0)
    .align_y(Alignment::Center)
    .style(move |_| rounded(fill, 4));
    let tip = match days {
        0 => backcord_iced_kit::i18n::tr("Account created today").to_owned(),
        1 => backcord_iced_kit::i18n::tr("Account created yesterday").to_owned(),
        days => backcord_iced_kit::i18n::tr("Account created {days} days ago")
            .replace("{days}", &days.to_string()),
    };
    tooltip(chip, controls::tip(theme, tip), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// Show Me Your Name's brackets after `name` in `format` (by its place in
/// [`NAME_FORMATS`]): the names it asks for that aren't `name` already.
pub fn other_names(format: usize, name: &str, facts: &AuthorFacts) -> Option<String> {
    let display = facts.display.as_deref();
    let username = facts.username.as_deref();
    let asked = match format {
        0 => [username, None],
        1 => [display, None],
        _ => [display, username],
    };
    let mut others: Vec<&str> = Vec::with_capacity(2);
    for other in asked.into_iter().flatten() {
        let other = other.trim();
        if !other.is_empty()
            && !other.eq_ignore_ascii_case(name.trim())
            && !others.iter().any(|seen| seen.eq_ignore_ascii_case(other))
        {
            others.push(other);
        }
    }
    (!others.is_empty()).then(|| format!("({})", others.join(", ")))
}

/// Staff Tags' mark by a name, `size` pixels tall: the owner's crown, as
/// the member list draws it, or ADMIN or MOD on the theme's red or green;
/// each says what it is under the pointer.
pub fn staff_mark<'a>(
    look: crate::look::Look<'a>,
    staff: Staff,
    size: f32,
    opacity: f32,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (label, tip) = match staff {
        Staff::Owner => ("", "Server Owner"),
        Staff::Admin => ("ADMIN", "Administrator"),
        Staff::Moderator => ("MOD", "Moderator"),
    };
    let mark: Element<'a, Message> = if staff == Staff::Owner {
        let gold = crate::theme::rgb(crate::style::seen(theme, CROWN));
        Pic::square(look.icon(Icon::Crown, size as u32, gold), size)
            .opacity(opacity)
            .into()
    } else {
        let fill = faded(
            if staff == Staff::Admin {
                theme.danger
            } else {
                crate::style::good(theme)
            },
            opacity,
        );
        container(
            text(label)
                .size(size * 0.7)
                .font(BOLD)
                .color(faded(Color::WHITE, opacity)),
        )
        .padding([0.0, size * 0.28])
        .height(size + 2.0)
        .align_y(Alignment::Center)
        .style(move |_| rounded(fill, 4))
        .into()
    };
    tooltip(
        mark,
        controls::tip(theme, backcord_iced_kit::i18n::tr(tip)),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Show Roles in Chat's chip: the role's name in its colour (the muted
/// grey without one), on a faint ground of it.
pub fn role_chip<'a>(
    look: crate::look::Look<'a>,
    name: &'a str,
    color: Option<u32>,
    size: f32,
) -> Element<'a, Message> {
    let ink = color.map_or(look.theme.muted, hex);
    let ground = Color { a: 0.14, ..ink };
    container(text(name).size(size).font(SEMIBOLD).color(ink))
        .padding([1.0, size * 0.4])
        .align_y(Alignment::Center)
        .style(move |_| rounded(ground, 4))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(display: &str, username: &str) -> AuthorFacts {
        AuthorFacts {
            display: Some(display.into()),
            username: Some(username.into()),
            ..AuthorFacts::default()
        }
    }

    #[test]
    fn show_me_your_name_brackets_only_names_not_shown_already() {
        let ann = facts("Ann Lee", "ann");
        assert_eq!(other_names(0, "Annie", &ann).as_deref(), Some("(ann)"));
        assert_eq!(other_names(1, "Annie", &ann).as_deref(), Some("(Ann Lee)"));
        assert_eq!(
            other_names(2, "Annie", &ann).as_deref(),
            Some("(Ann Lee, ann)")
        );
        // Without a nickname the name shown is the display name.
        assert_eq!(other_names(1, "Ann Lee", &ann), None);
        assert_eq!(other_names(2, "Ann Lee", &ann).as_deref(), Some("(ann)"));
        // Without a display name, it's the username.
        assert_eq!(other_names(2, "ann", &facts("ann", "ann")), None);
        assert_eq!(other_names(0, "Annie", &AuthorFacts::default()), None);
    }

    #[test]
    fn new_user_indicator_marks_only_young_accounts() {
        const DISCORD_EPOCH: u64 = 1_420_070_400_000;
        let made = |ms: u64| ((ms - DISCORD_EPOCH) << 22).to_string();
        let now = backcord_core::clock::now_ms();
        let day = 24 * 60 * 60 * 1000;
        assert_eq!(account_days(&made(now - 3 * day - 1000)), Some(3));
        assert_eq!(account_days(&made(now - 1000)), Some(0));
        assert_eq!(account_days(&made(now - 30 * day)), None);
        assert_eq!(account_days("not a snowflake"), None);
    }

    #[test]
    fn an_authors_tags_are_read_from_the_server_once_turned_on() {
        use backcord_core::discord;
        let app = backcord_core::application::member_server(&["30"]);
        let general = "discord:10:11";
        let said = |user: &str, author: &str| ChatMessage {
            author: author.into(),
            sender: discord::sender_id(user),
            ..ChatMessage::default()
        };
        let all = Shown {
            names: Some(0),
            roles: true,
            staff: [true; 3],
            new_users: false,
            relations: false,
            flags: false,
            pronouns: false,
            covers: false,
            badges: false,
            departed: false,
            lookalikes: false,
        };
        assert_eq!(
            author_tags(&app, general, &Shown::default(), &said("1", "Al")),
            None,
            "nothing read while they're off"
        );
        let alice = author_tags(&app, general, &all, &said("1", "Al")).expect("Alice's");
        assert_eq!(alice.names.as_deref(), Some("(alice)"));
        assert_eq!(alice.role, Some(("Staff".into(), None)));
        assert_eq!(alice.staff, Some(Staff::Moderator));
        let gus = author_tags(&app, general, &all, &said("6", "Gus")).expect("Gus's");
        assert_eq!(
            (gus.names.as_deref(), gus.staff),
            (None, Some(Staff::Admin))
        );
        let owen = author_tags(&app, general, &all, &said("99", "Owen")).expect("Owen's");
        assert_eq!(owen.staff, Some(Staff::Owner));
        let no_mods = Shown {
            staff: [true, true, false],
            ..Shown::default()
        };
        assert_eq!(author_tags(&app, general, &no_mods, &said("1", "Al")), None);
        assert_eq!(
            author_tags(&app, general, &all, &said("4", "Dave")).and_then(|tags| tags.staff),
            None,
            "Crew may do nothing"
        );
    }

    #[test]
    fn what_shows_follows_the_settings() {
        let mut prefs = crate::layout::Prefs::default();
        // Relationship Indicators, New User Indicator and Impersonation
        // Alert are on until turned off.
        assert!(Shown::of(&prefs).relations);
        prefs.relationship_indicators = Some(false);
        prefs.new_user_indicator = Some(false);
        prefs.mp5_on.insert(
            crate::settings::guard_extras_page::GuardExtras::Lookalike
                .key()
                .to_owned(),
            false,
        );
        assert!(!Shown::of(&prefs).any(), "the rest off at first");
        prefs.staff_tags = Some(true);
        prefs.staff_moderator = Some(false);
        let shown = Shown::of(&prefs);
        assert!(shown.marks(Staff::Owner) && shown.marks(Staff::Admin));
        assert!(!shown.marks(Staff::Moderator));
        prefs.show_me_your_name = Some(true);
        prefs.name_format = Some(9);
        assert_eq!(Shown::of(&prefs).names, Some(2), "within the formats");
    }
}
