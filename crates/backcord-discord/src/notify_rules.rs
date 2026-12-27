//! Notifications BACKCORD decides on this device alone, as the window's
//! plug-ins hand them over ([`set`]); Discord has none of them, and they
//! decide only what BACKCORD tells of:
//!
//! - Message Notifier: the people whose every message notifies, even where
//!   a server, channel or DM is muted or set to notify for nothing.
//! - Silence Users: the people whose messages and mentions never notify,
//!   count as no mention and leave a channel that was read still read (see
//!   [`crate::unread::Unreads`]), though their messages show as everyone's.
//! - One Ping per DM: a DM notifies once until it's read again.
//! - Bypass Do Not Disturb: people, channels and servers that notify while
//!   the status is Do Not Disturb.
//! - Keyword Notify: words or a regular expression that make a message
//!   notify as a mention, wherever it comes from.
//! - Anti Ping: in servers, mentions neither notify nor show as mentions,
//!   but for the servers and people let through.

use std::sync::Arc;

use serde_json::Value;

/// One Ping per DM: a DM, a group DM or both notify only for the first
/// message after it was read, while it's unread; mentions of this account
/// still notify with `mentions`, and messages from `excluded` always do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnePing {
    pub dms: bool,
    pub groups: bool,
    pub mentions: bool,
    pub excluded: Vec<String>,
}

/// Bypass Do Not Disturb: messages from these people, or in these
/// channels or servers, notify as the account's settings say while the
/// status is Do Not Disturb, by Discord ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bypass {
    pub users: Vec<String>,
    pub channels: Vec<String>,
    pub servers: Vec<String>,
}

/// Anti Ping: in servers, mentions of this account don't notify or count,
/// but in the servers listed, and from the people listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AntiPing {
    pub servers: Vec<String>,
    pub users: Vec<String>,
}

/// Keyword Notify: a message saying one of `words` (whole words) or
/// matching `pattern` notifies as a mention, in any channel this account
/// receives, but in `excluded` servers; with `case`, as written.
#[derive(Clone, Debug, Default)]
pub struct Keywords {
    /// In lower case unless `case`.
    pub words: Vec<String>,
    pub pattern: Option<regex::Regex>,
    pub case: bool,
    pub ignore_bots: bool,
    pub ignore_own: bool,
    pub excluded: Vec<String>,
}

impl PartialEq for Keywords {
    fn eq(&self, other: &Self) -> bool {
        self.words == other.words
            && self.pattern.as_ref().map(regex::Regex::as_str)
                == other.pattern.as_ref().map(regex::Regex::as_str)
            && (self.case, self.ignore_bots, self.ignore_own)
                == (other.case, other.ignore_bots, other.ignore_own)
            && self.excluded == other.excluded
    }
}

impl Eq for Keywords {}

impl Keywords {
    /// Keywords from the words written apart by commas and a regular
    /// expression, none for an empty one; the expression's error when it
    /// isn't one.
    pub fn new(words: &str, pattern: &str, case: bool) -> (Self, Option<String>) {
        let words = words
            .split(',')
            .map(str::trim)
            .filter(|word| !word.is_empty())
            .map(|word| {
                if case {
                    word.to_owned()
                } else {
                    word.to_lowercase()
                }
            })
            .collect();
        let pattern = pattern.trim();
        let (pattern, error) = if pattern.is_empty() {
            (None, None)
        } else {
            match regex::RegexBuilder::new(pattern)
                .case_insensitive(!case)
                .size_limit(1 << 20)
                .build()
            {
                Ok(pattern) => (Some(pattern), None),
                Err(why) => (None, Some(why.to_string())),
            }
        };
        (
            Self {
                words,
                pattern,
                case,
                ..Self::default()
            },
            error,
        )
    }

    /// Whether `text` says one of the words, whole, or matches the
    /// expression.
    pub fn found(&self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self
            .pattern
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(text))
        {
            return true;
        }
        if self.words.is_empty() {
            return false;
        }
        let lower;
        let text = if self.case {
            text
        } else {
            lower = text.to_lowercase();
            &lower
        };
        self.words.iter().any(|word| whole_word(text, word))
    }
}

/// Whether `word` is in `text` with no letter or digit right before or
/// after it.
pub fn whole_word(text: &str, word: &str) -> bool {
    let inside = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(word).any(|(at, _)| {
        !inside(text[..at].chars().next_back()) && !inside(text[at + word.len()..].chars().next())
    })
}

/// What BACKCORD's rules made of a new message: whether it notifies,
/// whether it says a keyword (and goes to Keyword Notify's list), whether
/// it notifies through Do Not Disturb, and whether Anti Ping took its
/// mention away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub notify: bool,
    pub keyword: bool,
    pub bypass: bool,
    pub ping_quieted: bool,
}

/// The rules chosen, by Discord ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifyRules {
    /// Every message of theirs notifies.
    pub watched: Vec<String>,
    /// Nothing of theirs notifies, nor counts as unread or a mention.
    pub silenced: Vec<String>,
    /// One Ping per DM, while it's on.
    pub one_ping: Option<OnePing>,
    /// Bypass Do Not Disturb, while it's on.
    pub bypass: Option<Bypass>,
    /// Keyword Notify, while it's on.
    pub keywords: Option<Keywords>,
    /// Anti Ping, while it's on.
    pub anti_ping: Option<AntiPing>,
}

fn listed(list: &[String], id: &str) -> bool {
    !id.is_empty() && list.iter().any(|known| known == id)
}

impl NotifyRules {
    pub fn watched(&self, user: &str) -> bool {
        listed(&self.watched, user)
    }

    pub fn silenced(&self, user: &str) -> bool {
        listed(&self.silenced, user)
    }

    /// Whether One Ping per DM holds back a message from `author` in a DM,
    /// or with `group` a group DM, that was `unread` already; `mentioned`
    /// says whether it mentions this account.
    pub fn holds_back(&self, author: &str, group: bool, unread: bool, mentioned: bool) -> bool {
        let Some(one) = &self.one_ping else {
            return false;
        };
        unread
            && if group { one.groups } else { one.dms }
            && !(one.mentions && mentioned)
            && !listed(&one.excluded, author)
    }

    /// Whether a message from `author` in `channel` (or the channel
    /// `parent` a thread is in) of `server` notifies through Do Not
    /// Disturb.
    pub fn bypasses(
        &self,
        author: &str,
        channel: &str,
        parent: Option<&str>,
        server: Option<&str>,
    ) -> bool {
        self.bypass.as_ref().is_some_and(|bypass| {
            listed(&bypass.users, author)
                || listed(&bypass.channels, channel)
                || parent.is_some_and(|parent| listed(&bypass.channels, parent))
                || server.is_some_and(|server| listed(&bypass.servers, server))
        })
    }

    /// Whether Anti Ping hides mentions in `server`: it's on, and the
    /// server isn't let through.
    pub fn hides_pings(&self, server: &str) -> bool {
        self.anti_ping
            .as_ref()
            .is_some_and(|anti| !listed(&anti.servers, server))
    }

    /// Whether Anti Ping takes away a mention from `author` in `server`,
    /// none for a DM, where mentions stay.
    pub fn quiets_ping(&self, server: Option<&str>, author: &str) -> bool {
        server.is_some_and(|server| self.hides_pings(server))
            && !self
                .anti_ping
                .as_ref()
                .is_some_and(|anti| listed(&anti.users, author))
    }

    /// Whether Keyword Notify finds one of its words in a gateway message
    /// `message`, as its choices say, for this account `me`.
    pub fn keyword(&self, message: &Value, me: &str) -> bool {
        let Some(keywords) = &self.keywords else {
            return false;
        };
        let author = &message["author"];
        let server = message["guild_id"].as_str().unwrap_or_default();
        if (keywords.ignore_own && author["id"] == me)
            || (keywords.ignore_bots
                && (author["bot"] == true || message["webhook_id"].is_string()))
            || listed(&keywords.excluded, server)
        {
            return false;
        }
        keywords.found(message["content"].as_str().unwrap_or_default())
    }
}

#[cfg(not(test))]
static RULES: std::sync::RwLock<Option<Arc<NotifyRules>>> = std::sync::RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// A test's own rules, so they don't change the others'.
    static TEST_RULES: std::cell::RefCell<Option<Arc<NotifyRules>>> =
        const { std::cell::RefCell::new(None) };
}

/// Hands over the rules chosen; with every plug-in off and nobody chosen,
/// none hold.
pub fn set(rules: NotifyRules) {
    let rules = (rules != NotifyRules::default()).then(|| Arc::new(rules));
    #[cfg(test)]
    TEST_RULES.with(|test| *test.borrow_mut() = rules.clone());
    #[cfg(not(test))]
    {
        *RULES
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = rules;
    }
}

/// The rules now.
pub fn current() -> Arc<NotifyRules> {
    #[cfg(test)]
    let rules = TEST_RULES.with(|test| test.borrow().clone());
    #[cfg(not(test))]
    let rules = RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    rules.unwrap_or_default()
}

/// Whether `user` is silenced now.
pub(crate) fn silenced(user: &str) -> bool {
    current().silenced(user)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn one_ping_holds_back_what_it_should() {
        let rules = NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: false,
                mentions: true,
                excluded: vec!["9".into()],
            }),
            ..NotifyRules::default()
        };
        // A DM read till now notifies; one already unread doesn't.
        assert!(!rules.holds_back("2", false, false, false));
        assert!(rules.holds_back("2", false, true, false));
        // A mention does, as do the excluded; groups aren't chosen.
        assert!(!rules.holds_back("2", false, true, true));
        assert!(!rules.holds_back("9", false, true, false));
        assert!(!rules.holds_back("2", true, true, false));
        assert!(!NotifyRules::default().holds_back("2", false, true, false));
    }

    #[test]
    fn rules_handed_over_are_those_read() {
        assert_eq!(*current(), NotifyRules::default());
        set(NotifyRules {
            watched: vec!["2".into()],
            silenced: vec!["3".into()],
            ..NotifyRules::default()
        });
        assert!(current().watched("2") && !current().watched("3"));
        assert!(silenced("3") && !silenced("2"));
        set(NotifyRules::default());
        assert!(!silenced("3"));
    }

    #[test]
    fn bypass_covers_people_channels_threads_and_servers() {
        let rules = NotifyRules {
            bypass: Some(Bypass {
                users: vec!["2".into()],
                channels: vec!["20".into()],
                servers: vec!["10".into()],
            }),
            ..NotifyRules::default()
        };
        assert!(rules.bypasses("2", "99", None, None));
        assert!(rules.bypasses("3", "20", None, Some("11")));
        assert!(rules.bypasses("3", "21", Some("20"), Some("11")));
        assert!(rules.bypasses("3", "21", None, Some("10")));
        assert!(!rules.bypasses("3", "21", None, Some("11")));
        assert!(!NotifyRules::default().bypasses("2", "20", None, Some("10")));
    }

    #[test]
    fn anti_ping_quiets_servers_but_those_let_through() {
        let rules = NotifyRules {
            anti_ping: Some(AntiPing {
                servers: vec!["10".into()],
                users: vec!["7".into()],
            }),
            ..NotifyRules::default()
        };
        assert!(rules.quiets_ping(Some("11"), "2"));
        assert!(!rules.quiets_ping(Some("10"), "2"), "a server let through");
        assert!(!rules.quiets_ping(Some("11"), "7"), "someone let through");
        assert!(!rules.quiets_ping(None, "2"), "DMs stay");
        assert!(rules.hides_pings("11") && !rules.hides_pings("10"));
        assert!(!NotifyRules::default().quiets_ping(Some("11"), "2"));
    }

    #[test]
    fn keywords_find_whole_words_and_expressions() {
        let (keywords, error) = Keywords::new(" Rust , release ", "", false);
        assert!(error.is_none());
        assert!(keywords.found("I love rust!"));
        assert!(keywords.found("RELEASE day"));
        assert!(!keywords.found("trusty"), "only whole words");
        assert!(!keywords.found(""));
        let (cased, _) = Keywords::new("Rust", "", true);
        assert!(cased.found("Rust 2024") && !cased.found("rust 2024"));
        let (pattern, error) = Keywords::new("", r"v\d+\.\d+", false);
        assert!(error.is_none());
        assert!(pattern.found("out now: V1.2") && !pattern.found("v1"));
        let (_, error) = Keywords::new("", "(", false);
        assert!(error.is_some(), "not an expression");
    }

    #[test]
    fn keyword_notify_follows_its_choices() {
        let (keywords, _) = Keywords::new("deploy", "", false);
        let rules = NotifyRules {
            keywords: Some(Keywords {
                ignore_bots: true,
                ignore_own: true,
                excluded: vec!["10".into()],
                ..keywords
            }),
            ..NotifyRules::default()
        };
        let said = |author: Value, guild: &str| json!({"author": author, "guild_id": guild, "content": "Deploy at 5"});
        assert!(rules.keyword(&said(json!({"id": "2"}), "11"), "1"));
        assert!(!rules.keyword(&said(json!({"id": "1"}), "11"), "1"), "own");
        assert!(!rules.keyword(&said(json!({"id": "2", "bot": true}), "11"), "1"));
        assert!(
            !rules.keyword(&said(json!({"id": "2"}), "10"), "1"),
            "excluded"
        );
        assert!(!NotifyRules::default().keyword(&said(json!({"id": "2"}), "11"), "1"));
    }
}
