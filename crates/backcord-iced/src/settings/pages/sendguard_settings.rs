//! Secret Guard, Undo Send and Confirm Mass Mentions, in Plugins › Writing
//! and sending: their switches and settings, kept in `layout.json`. Each
//! starts off. What they do is in `crate::sendguard`.

use backcord_core::sendguard_secrets::{Kind, Rules, parse_patterns};
use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::{Pref, pref};
use crate::{
    app::Message,
    controls::choices,
    ctx::{Ctx, Cx},
    form::{self, switch},
    layout::Prefs,
    settings::Extra,
};

/// One of their switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    SecretGuard,
    UndoSend,
    ConfirmMentions,
}

/// A change to one of them, as `Pref::Sendguard` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    Flip(Switch, bool),
    /// Secret Guard looks for a kind, by its place in [`Kind::BUILT_IN`].
    Kind(usize, bool),
    Blocks(bool),
    Patterns(String),
    /// Undo Send's time, by its place in [`UNDO_SECS`]; past them, the
    /// time written.
    Secs(usize),
    CustomSecs(String),
    MentionsAlways(bool),
    MentionsRoles(bool),
    /// It asks only for roles with more loaded members than this.
    RolesOver(String),
}

/// Undo Send's times, in seconds, and the one it starts with.
pub const UNDO_SECS: [u64; 3] = [3, 5, 10];
const UNDO_DEFAULT: u64 = 5;
/// The longest time written that it keeps.
const UNDO_MOST: u64 = 120;

/// The seconds Custom's field gives: its digits, up to [`UNDO_MOST`], or
/// [`UNDO_DEFAULT`] when it holds none (or only zero).
fn custom_secs(digits: &str) -> u64 {
    match digits.parse::<u64>() {
        Ok(secs) if secs > 0 => secs.min(UNDO_MOST),
        _ => UNDO_DEFAULT,
    }
}

impl Switch {
    const ALL: [Switch; 3] = [
        Switch::SecretGuard,
        Switch::UndoSend,
        Switch::ConfirmMentions,
    ];

    /// Where `layout.json` keeps it.
    fn slot(self, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
        match self {
            Switch::SecretGuard => (&mut prefs.secret_guard, "secret_guard"),
            Switch::UndoSend => (&mut prefs.undo_send, "undo_send"),
            Switch::ConfirmMentions => (&mut prefs.confirm_mentions, "confirm_mentions"),
        }
    }

    /// Whether it's on.
    pub fn on(self, prefs: &Prefs) -> bool {
        match self {
            Switch::SecretGuard => prefs.secret_guard,
            Switch::UndoSend => prefs.undo_send,
            Switch::ConfirmMentions => prefs.confirm_mentions,
        }
        // Secret Guard watches from the start; the others wait to be asked.
        .unwrap_or(self == Switch::SecretGuard)
    }

    /// Its card: name, what it does, and the settings its gear opens.
    fn card(self) -> (&'static str, &'static str, Extra) {
        match self {
            Switch::SecretGuard => (
                "Secret Guard",
                "Before a message or an edit goes, looks in it for tokens, API keys, private keys, card numbers and passwords, and asks whether to send it anyway.",
                Extra::SecretGuard,
            ),
            Switch::UndoSend => (
                "Undo Send",
                "Holds each message you send for a few seconds, with Undo over the composer to take it back, with its reply and files, before it goes.",
                Extra::UndoSend,
            ),
            Switch::ConfirmMentions => (
                "Confirm Mass Mentions",
                "Asks before sending a message that mentions @everyone or @here, saying how many people it would notify when that's known.",
                Extra::ConfirmMentions,
            ),
        }
    }
}

/// Where `layout.json` keeps whether Secret Guard looks for a kind.
fn kind_slot(kind: Kind, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
    match kind {
        Kind::DiscordToken => (&mut prefs.secret_guard_tokens, "secret_guard_tokens"),
        Kind::ApiKey => (&mut prefs.secret_guard_keys, "secret_guard_keys"),
        Kind::PrivateKey => (
            &mut prefs.secret_guard_private_keys,
            "secret_guard_private_keys",
        ),
        Kind::Card => (&mut prefs.secret_guard_cards, "secret_guard_cards"),
        Kind::Password | Kind::Custom => {
            (&mut prefs.secret_guard_passwords, "secret_guard_passwords")
        }
    }
}

fn kind_on(kind: Kind, prefs: &Prefs) -> bool {
    match kind {
        Kind::DiscordToken => prefs.secret_guard_tokens,
        Kind::ApiKey => prefs.secret_guard_keys,
        Kind::PrivateKey => prefs.secret_guard_private_keys,
        Kind::Card => prefs.secret_guard_cards,
        Kind::Password | Kind::Custom => prefs.secret_guard_passwords,
    }
    .unwrap_or(true)
}

/// The patterns as written, a line each: the field has one line, where
/// `;;` parts them.
fn pattern_lines(prefs: &Prefs) -> String {
    prefs
        .secret_guard_patterns
        .as_deref()
        .unwrap_or_default()
        .replace(";;", "\n")
}

/// Secret Guard, while it's on: what it looks for, and whether it blocks
/// rather than asks.
pub fn secret_guard(prefs: &Prefs) -> Option<(Rules, bool)> {
    Switch::SecretGuard.on(prefs).then(|| {
        let rules = Rules {
            kinds: Kind::BUILT_IN
                .into_iter()
                .filter(|kind| kind_on(*kind, prefs))
                .collect(),
            custom: parse_patterns(&pattern_lines(prefs)).0,
        };
        (rules, prefs.secret_guard_blocks.unwrap_or(false))
    })
}

/// Undo Send's time, while it's on.
pub fn undo_send(prefs: &Prefs) -> Option<std::time::Duration> {
    Switch::UndoSend.on(prefs).then(|| {
        let secs = prefs.undo_send_secs.unwrap_or(UNDO_DEFAULT);
        std::time::Duration::from_secs(secs.clamp(1, UNDO_MOST))
    })
}

/// Confirm Mass Mentions, while it's on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mentions {
    /// It asks even where this account's @everyone notifies nobody.
    pub always: bool,
    /// It asks for roles too: those with more loaded members than
    /// `roles_over`, every role at 0.
    pub roles: bool,
    pub roles_over: u64,
}

pub fn confirm_mentions(prefs: &Prefs) -> Option<Mentions> {
    Switch::ConfirmMentions.on(prefs).then(|| Mentions {
        always: prefs.confirm_mentions_always.unwrap_or(false),
        roles: prefs.confirm_mentions_roles.unwrap_or(false),
        roles_over: prefs
            .confirm_mentions_roles_over
            .as_deref()
            .and_then(|written| written.parse().ok())
            .unwrap_or(0),
    })
}

/// Makes a change and keeps it.
pub fn change(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::Flip(switch, on) => {
            let (slot, key) = switch.slot(prefs);
            *slot = Some(on);
            cx.keep(key, on);
        }
        Setting::Kind(at, on) => {
            let Some(kind) = Kind::BUILT_IN.get(at) else {
                return;
            };
            let (slot, key) = kind_slot(*kind, prefs);
            *slot = Some(on);
            cx.keep(key, on);
        }
        Setting::Blocks(blocks) => {
            prefs.secret_guard_blocks = Some(blocks);
            cx.keep("secret_guard_blocks", blocks);
        }
        Setting::Patterns(written) => {
            prefs.secret_guard_patterns = Some(written.clone());
            cx.keep("secret_guard_patterns", written);
        }
        Setting::Secs(at) => {
            let custom = at >= UNDO_SECS.len();
            prefs.undo_send_custom = Some(custom);
            // Custom waits what its field says, not the preset before it.
            let secs = UNDO_SECS
                .get(at)
                .copied()
                .unwrap_or_else(|| custom_secs(prefs.undo_send_written.as_deref().unwrap_or("")));
            prefs.undo_send_secs = Some(secs);
            cx.keep("undo_send_custom", custom);
            cx.keep("undo_send_secs", secs);
        }
        Setting::CustomSecs(written) => {
            let digits: String = written
                .chars()
                .filter(char::is_ascii_digit)
                .take(3)
                .collect();
            let secs = custom_secs(&digits);
            prefs.undo_send_secs = Some(secs);
            prefs.undo_send_written = Some(digits.clone());
            cx.keep("undo_send_secs", secs);
            cx.keep("undo_send_written", digits);
        }
        Setting::MentionsAlways(on) => {
            prefs.confirm_mentions_always = Some(on);
            cx.keep("confirm_mentions_always", on);
        }
        Setting::MentionsRoles(on) => {
            prefs.confirm_mentions_roles = Some(on);
            cx.keep("confirm_mentions_roles", on);
        }
        Setting::RolesOver(written) => {
            let digits: String = written
                .chars()
                .filter(char::is_ascii_digit)
                .take(6)
                .collect();
            prefs.confirm_mentions_roles_over = Some(digits.clone());
            cx.keep("confirm_mentions_roles_over", digits);
        }
    }
}

fn set(setting: Setting) -> Message {
    pref(Pref::Sendguard(setting))
}

/// Their cards on Plugins: each one's name, what it does, whether it's on,
/// what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    Switch::ALL
        .into_iter()
        .map(|switch| {
            let (name, about, extra) = switch.card();
            let on = switch.on(prefs);
            (
                tr(name),
                tr(about),
                on,
                Pref::Sendguard(Setting::Flip(switch, !on)),
                Some(extra),
            )
        })
        .collect()
}

/// A feature's settings dialog: its name, what it does, and its settings.
pub fn dialog<'a>(ctx: Ctx<'a>, extra: Extra) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let prefs = &ctx.layout.prefs;
    match extra {
        Extra::SecretGuard => {
            let blocks = prefs.secret_guard_blocks.unwrap_or(false);
            let mut rows = vec![form::heading(theme, tr("LOOK FOR"))];
            rows.extend(Kind::BUILT_IN.into_iter().enumerate().map(|(at, kind)| {
                let on = kind_on(kind, prefs);
                switch(tr(kind.name()), on, Some(set(Setting::Kind(at, !on)))).view(look)
            }));
            rows.push(
                switch(
                    tr("Block the message"),
                    blocks,
                    Some(set(Setting::Blocks(!blocks))),
                )
                .description(tr(
                    "On, a message that seems to carry a secret isn't sent and stays in the composer; off, it asks whether to send it anyway.",
                ))
                .view(look),
            );
            rows.push(form::heading(theme, tr("YOUR PATTERNS")));
            rows.push(
                form::field(
                    theme,
                    "secret-guard-patterns",
                    "INT-\\d{4} ;; (?i)internal only",
                    prefs.secret_guard_patterns.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| set(Setting::Patterns(typed)))
                .into(),
            );
            let bad = parse_patterns(&pattern_lines(prefs)).1;
            rows.push(form::note(
                theme,
                if bad > 0 {
                    t(format!(
                        "Regular expressions, separated by ;; ({bad} can't be read and is skipped)."
                    ))
                } else {
                    tr("Regular expressions, separated by ;; and looked for as well.").to_owned()
                },
            ));
            (tr("Secret Guard"), tr(Switch::SecretGuard.card().1), rows)
        }
        Extra::UndoSend => {
            let secs = prefs.undo_send_secs.unwrap_or(UNDO_DEFAULT);
            let custom = prefs.undo_send_custom.unwrap_or(false);
            let at = UNDO_SECS
                .iter()
                .position(|kept| *kept == secs)
                .filter(|_| !custom)
                .unwrap_or(UNDO_SECS.len());
            let names = ["3 seconds", "5 seconds", "10 seconds", "Custom"].map(tr);
            let mut rows = vec![
                form::heading(theme, tr("HOLD EACH MESSAGE FOR")),
                choices(theme, &names, at, |at| set(Setting::Secs(at))),
            ];
            if at == UNDO_SECS.len() {
                rows.push(
                    form::field(
                        theme,
                        "undo-send-secs",
                        tr("Seconds"),
                        prefs.undo_send_written.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| set(Setting::CustomSecs(typed)))
                    .into(),
                );
            }
            rows.push(form::note(
                theme,
                tr(
                    "A held message goes at once when you open another channel or quit BACKCORD. Commands, edits and scheduled messages aren't held.",
                ),
            ));
            (tr("Undo Send"), tr(Switch::UndoSend.card().1), rows)
        }
        Extra::ConfirmMentions => {
            let always = prefs.confirm_mentions_always.unwrap_or(false);
            let roles = prefs.confirm_mentions_roles.unwrap_or(false);
            let mut rows = vec![
                    switch(
                        tr("Ask everywhere"),
                        always,
                        Some(set(Setting::MentionsAlways(!always))),
                    )
                    .description(tr(
                        "On, it asks even in channels where your @everyone and @here notify nobody; off, only where you may mention everyone.",
                    ))
                    .view(look),
                    switch(
                        tr("Ask for roles too"),
                        roles,
                        Some(set(Setting::MentionsRoles(!roles))),
                    )
                    .description(tr(
                        "Asks before a message that mentions a role, too, with how many of the members already loaded for the server hold it.",
                    ))
                    .view(look),
            ];
            if roles {
                rows.push(form::heading(
                    theme,
                    tr("ONLY ROLES WITH MORE MEMBERS THAN"),
                ));
                rows.push(
                    form::field(
                        theme,
                        "confirm-mentions-roles-over",
                        "0",
                        prefs
                            .confirm_mentions_roles_over
                            .as_deref()
                            .unwrap_or_default(),
                    )
                    .on_input(|typed| set(Setting::RolesOver(typed)))
                    .into(),
                );
                rows.push(form::note(
                    theme,
                    tr(
                        "Counted among the members BACKCORD has loaded, without asking Discord: a role may have more. At 0 it asks for every role.",
                    ),
                ));
            }
            (
                tr("Confirm Mass Mentions"),
                tr(Switch::ConfirmMentions.card().1),
                rows,
            )
        }
        _ => (tr("Plugins"), "", Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_starts_off_and_reads_back_what_it_sets() {
        let mut prefs = Prefs::default();
        // Secret Guard watches from the start; the others wait.
        assert!(secret_guard(&prefs).is_some());
        assert!(undo_send(&prefs).is_none());
        assert!(confirm_mentions(&prefs).is_none());
        for switch in Switch::ALL {
            assert_eq!(
                switch.on(&prefs),
                switch == Switch::SecretGuard,
                "{switch:?}"
            );
            *switch.slot(&mut prefs).0 = Some(true);
            assert!(switch.on(&prefs), "{switch:?} reads its own slot");
        }
        assert_eq!(cards(&prefs).len(), Switch::ALL.len());
        assert_eq!(
            undo_send(&prefs),
            Some(std::time::Duration::from_secs(5)),
            "five seconds unless chosen"
        );
        assert_eq!(
            confirm_mentions(&prefs),
            Some(Mentions {
                always: false,
                roles: false,
                roles_over: 0,
            })
        );
    }

    #[test]
    fn secret_guard_looks_for_every_kind_unless_turned_off() {
        let mut prefs = Prefs {
            secret_guard: Some(true),
            secret_guard_patterns: Some("INT-\\d+ ;; (bad".into()),
            ..Prefs::default()
        };
        let (rules, blocks) = secret_guard(&prefs).expect("on");
        assert_eq!(rules.kinds, Kind::BUILT_IN);
        assert_eq!(rules.custom.len(), 1, "the pattern that can be read");
        assert!(!blocks);
        for kind in Kind::BUILT_IN {
            *kind_slot(kind, &mut prefs).0 = Some(false);
            assert!(!kind_on(kind, &prefs), "{kind:?} reads its own slot");
        }
        assert!(secret_guard(&prefs).expect("on").0.kinds.is_empty());
    }
}
