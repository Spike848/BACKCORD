//! AutoMod: the server's AutoMod rules, as Discord's client lists them,
//! each with its switch, which goes to Discord at once, and its More menu
//! with Edit Rule and Delete Rule (after asking). A kind the server may
//! still add opens a new rule's form: what sets it off, and what it does. Discord's
//! refusals show on the page or the form. Its exemptions are the roles and
//! channels it leaves alone, picked as Discord's form picks them. See
//! "AutoMod" in docs/discord/server-settings.md.

use std::collections::HashSet;

use super::STOPPED;
use crate::chat::{AutomodAction, AutomodAsk, AutomodDid, AutomodKind, AutomodRule};

/// The timeouts the form offers, in seconds, with their words.
pub const AUTOMOD_TIMEOUTS: [(u32, &str); 6] = [
    (60, "60 seconds"),
    (300, "5 minutes"),
    (600, "10 minutes"),
    (3600, "1 hour"),
    (86_400, "1 day"),
    (604_800, "1 week"),
];
/// Discord's keyword lists for a Preset rule, by number, in its order.
pub const AUTOMOD_PRESETS: [(u8, &str); 3] = [
    (1, "Severe Profanity"),
    (3, "Insults & Slurs"),
    (2, "Sexual Content"),
];
/// Discord's limits on a rule's words and patterns.
pub const KEYWORDS_LIMIT: usize = 1000;
pub const KEYWORD_LENGTH: usize = 60;
pub const REGEX_LIMIT: usize = 10;
pub const REGEX_LENGTH: usize = 260;
pub const MENTION_LIMIT: u8 = 50;
pub const CUSTOM_MESSAGE_LENGTH: usize = 150;
pub const RULE_NAME_LIMIT: usize = 100;
/// Discord's limits on a rule's exempt roles and channels.
pub const EXEMPT_ROLES_LIMIT: usize = 20;
pub const EXEMPT_CHANNELS_LIMIT: usize = 50;
/// The mention limit a new Mention Spam rule starts at.
const DEFAULT_MENTIONS: u8 = 20;

impl AutomodKind {
    /// How many rules of this kind a server may have.
    pub fn limit(self) -> usize {
        match self {
            Self::Keyword => 6,
            Self::Other(_) => 0,
            _ => 1,
        }
    }

    /// The kind in words, as Discord's client names it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Keyword => "Block Custom Words",
            Self::Preset => "Block Commonly Flagged Words",
            Self::Spam => "Block Suspected Spam Content",
            Self::MentionSpam => "Block Mention Spam",
            Self::MemberProfile => "Block Words in Member Profile Names",
            Self::Other(_) => "Other rule",
        }
    }

    /// Whether its rules may time a member out, as Discord allows.
    pub fn times_out(self) -> bool {
        matches!(self, Self::Keyword | Self::MentionSpam)
    }

    /// Whether it looks at messages, which it may block.
    pub fn blocks_messages(self) -> bool {
        !matches!(self, Self::MemberProfile | Self::Other(_))
    }

    /// Whether it has keywords and regex patterns.
    pub fn has_keywords(self) -> bool {
        matches!(self, Self::Keyword | Self::MemberProfile)
    }

    /// Whether it lets some words through, and how many at most.
    pub fn allowed_limit(self) -> Option<usize> {
        match self {
            Self::Keyword | Self::MemberProfile => Some(100),
            Self::Preset => Some(1000),
            _ => None,
        }
    }
}

/// A text of the rule's form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomodText {
    Name,
    /// Separated by commas or lines.
    Keywords,
    /// One a line.
    Regex,
    /// Separated by commas or lines.
    Allowed,
    MentionLimit,
    /// What a blocked message's author is told.
    BlockMessage,
}

/// What's done on AutoMod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomodInput {
    /// Flip a rule's switch, by its id.
    Enable(String),
    /// Opens a rule's More menu, by its id, or closes it.
    Menu(String),
    /// Set Up or Create on a kind, which opens a new rule's form.
    Kind(AutomodKind),
    Edit(String),
    /// Ask before deleting a rule, then delete it.
    Delete(String),
    ConfirmDelete,
    /// Close the menu, the form or the question.
    Cancel,
    Write(AutomodText, String),
    /// Flip one of a Preset rule's lists.
    Preset(u8),
    RaidProtection,
    /// Flip an action.
    Block,
    Alert,
    Timeout,
    /// The channel alerts go to, by its id.
    AlertChannel(String),
    /// Seconds, one of [`AUTOMOD_TIMEOUTS`].
    TimeoutFor(u32),
    /// Exempt a role, or a channel, by its id, or take it back.
    ExemptRole(String),
    ExemptChannel(String),
    Save,
}

/// AutoMod's rules, and what's open over them.
#[derive(Clone, Debug, Default)]
pub struct AutomodPage {
    pub rules: Vec<AutomodRule>,
    /// The rule whose More menu is open, by its id, and whether one is,
    /// which Escape closes before the settings.
    pub menu: Option<String>,
    pub picking: bool,
    pub form: Option<Box<AutomodForm>>,
    /// The rule Delete asks about, by its id.
    pub deleting: Option<String>,
    /// The rule whose switch or deletion Discord is taking.
    pub sending: Option<String>,
    /// Why Discord didn't take a switch or a deletion.
    pub error: Option<String>,
}

/// A rule being made or changed: the texts as typed, and the actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomodForm {
    /// The rule changed, by its id; none for a new one.
    pub editing: Option<String>,
    pub kind: AutomodKind,
    pub name: String,
    pub keywords: String,
    pub regex: String,
    pub allowed: String,
    pub presets: Vec<u8>,
    pub mention_limit: String,
    pub raid_protection: bool,
    pub block: bool,
    pub block_message: String,
    pub alert: bool,
    pub alert_channel: Option<String>,
    pub timeout: bool,
    pub timeout_seconds: u32,
    /// The roles and channels the rule leaves alone, by id; a Member
    /// Profile rule has no channels.
    pub exempt_roles: Vec<String>,
    pub exempt_channels: Vec<String>,
    /// What the form doesn't change, kept as the rule has it.
    enabled: bool,
    others: Vec<AutomodAction>,
    /// The rule's keywords and allowed words holding a comma, which are one
    /// each although commas separate them in the text.
    whole: [Vec<String>; 2],
    pub saving: bool,
    pub error: Option<String>,
}

/// What a written form says once its rule was deleted elsewhere.
const RULE_GONE: &str = "This rule was deleted. Saving makes it again.";

/// How many rules are on, and how many there are, a kind without any
/// counted as one that's off, as Discord's checklist counts them.
pub(super) fn enabled(rules: &[AutomodRule]) -> (usize, usize) {
    let on = rules.iter().filter(|rule| rule.enabled).count();
    let missing = AutomodKind::ALL
        .into_iter()
        .filter(|kind| rules.iter().all(|rule| rule.kind != *kind))
        .count();
    (on, rules.len() + missing)
}

impl AutomodPage {
    pub(super) fn new(rules: Vec<AutomodRule>) -> Self {
        Self {
            rules,
            ..Self::default()
        }
    }

    /// How many rules of a kind the server has.
    pub fn count(&self, kind: AutomodKind) -> usize {
        self.rules.iter().filter(|rule| rule.kind == kind).count()
    }

    /// The kinds the server may still add a rule of.
    pub fn offered(&self) -> Vec<AutomodKind> {
        AutomodKind::ALL
            .into_iter()
            .filter(|&kind| self.count(kind) < kind.limit())
            .collect()
    }

    /// What a new rule of a kind is called: the kind in words, with the
    /// first number from 2 that no other rule has, as Discord's client
    /// does.
    fn new_name(&self, kind: AutomodKind) -> String {
        let words = kind.words();
        let taken = |name: &str| self.rules.iter().any(|rule| rule.name == name);
        let mut name = words.to_owned();
        let mut number = 2;
        while taken(&name) {
            name = format!("{words} {number}");
            number += 1;
        }
        name
    }

    pub fn rule(&self, id: &str) -> Option<&AutomodRule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    /// Whether the open form holds something not saved, which isn't being
    /// saved either.
    pub(super) fn edited(&self) -> bool {
        let Some(form) = self.form.as_deref().filter(|form| !form.saving) else {
            return false;
        };
        let mut was = match &form.editing {
            Some(id) => match self.rule(id) {
                Some(rule) => AutomodForm::edit(rule),
                None => return true,
            },
            None => AutomodForm {
                name: self.new_name(form.kind),
                ..AutomodForm::new(form.kind)
            },
        };
        was.error.clone_from(&form.error);
        was != *form
    }

    /// Whether Discord has nothing to answer: a list fetched anew before it
    /// does could undo what it then takes.
    pub(super) fn settled(&self) -> bool {
        self.sending.is_none() && self.form.as_ref().is_none_or(|form| !form.saving)
    }

    /// Takes in the rules as they now stand, changed elsewhere. A form
    /// nothing was written in shows its rule anew, or closes with it; a
    /// written one keeps what was written and follows in the rest, and
    /// stays, to make the rule again if it was deleted.
    pub(super) fn follow(&mut self, rules: Vec<AutomodRule>) {
        let written = self.edited();
        let was = self
            .form
            .as_deref()
            .and_then(|form| self.rule(form.editing.as_deref()?))
            .map(AutomodForm::edit);
        let gone = |id: &str| rules.iter().all(|rule| rule.id != id);
        self.menu.take_if(|id| gone(id));
        self.picking = self.menu.is_some();
        self.deleting.take_if(|id| gone(id));
        self.rules = rules;
        let Some(form) = self.form.as_deref() else {
            return;
        };
        let now = match &form.editing {
            Some(id) => self.rule(id).map(AutomodForm::edit),
            None => Some(AutomodForm {
                name: self.new_name(form.kind),
                ..AutomodForm::new(form.kind)
            }),
        };
        let Some(form) = self.form.as_deref_mut() else {
            return;
        };
        match now {
            Some(now) if !written => *form = now,
            Some(now) if form.editing.is_some() => match was {
                Some(was) => form.follow(&was, now),
                None => {
                    form.enabled = now.enabled;
                    form.others = now.others;
                }
            },
            Some(_) => {}
            None if written => {
                form.editing = None;
                form.error = Some(RULE_GONE.to_owned());
            }
            None => self.form = None,
        }
    }

    /// Takes what was done, giving what to ask Discord.
    pub(super) fn input(&mut self, input: AutomodInput) -> Option<AutomodAsk> {
        let before = self.menu.take();
        if let AutomodInput::Menu(id) = &input
            && self.form.is_none()
            && before.as_ref() != Some(id)
        {
            self.menu = Some(id.clone());
        }
        self.picking = self.menu.is_some();
        if let Some(form) = self.form.as_mut().filter(|form| !form.saving) {
            match form.input(&input) {
                Some(true) => {}
                Some(false) => return None,
                None => {
                    // Save, or Cancel.
                    if input == AutomodInput::Cancel {
                        self.form = None;
                        return None;
                    }
                    if form.problem().is_some() {
                        return None;
                    }
                    form.saving = true;
                    form.error = None;
                    let rule = Box::new(form.rule());
                    return Some(if form.editing.is_some() {
                        AutomodAsk::Edit(rule)
                    } else {
                        AutomodAsk::Create(rule)
                    });
                }
            }
        }
        if self.form.is_some() {
            return None;
        }
        match input {
            AutomodInput::Enable(id) => {
                if self.sending.is_some() {
                    return None;
                }
                let rule = self.rules.iter_mut().find(|rule| rule.id == id)?;
                rule.enabled = !rule.enabled;
                let enabled = rule.enabled;
                self.sending = Some(id.clone());
                self.error = None;
                Some(AutomodAsk::Enable { rule: id, enabled })
            }
            AutomodInput::Kind(kind) if self.offered().contains(&kind) => {
                let mut form = AutomodForm::new(kind);
                form.name = self.new_name(kind);
                self.form = Some(Box::new(form));
                None
            }
            AutomodInput::Edit(id) => {
                let rule = self.rule(&id).filter(|rule| rule.kind.limit() > 0)?;
                self.form = Some(Box::new(AutomodForm::edit(rule)));
                None
            }
            AutomodInput::Delete(id) if self.rule(&id).is_some() => {
                self.deleting = Some(id);
                None
            }
            AutomodInput::ConfirmDelete if self.sending.is_none() => {
                let id = self.deleting.clone()?;
                self.sending = Some(id.clone());
                self.error = None;
                Some(AutomodAsk::Delete(id))
            }
            AutomodInput::Cancel => {
                if self.sending.is_none() || self.sending != self.deleting {
                    self.deleting = None;
                }
                None
            }
            _ => None,
        }
    }

    /// No answer can come any more: what was asked fails, as when Discord
    /// refuses it, and an open form stays.
    pub(super) fn stopped(&mut self) {
        if self.form.as_ref().is_some_and(|form| form.saving) {
            self.done(AutomodDid::Created, Err(STOPPED.to_owned()));
        }
        if let Some(id) = self.sending.clone() {
            let did = if self.deleting.as_ref() == Some(&id) {
                AutomodDid::Deleted(id)
            } else {
                AutomodDid::Enabled(id)
            };
            self.done(did, Err(STOPPED.to_owned()));
        }
    }

    /// What Discord did with what was asked.
    pub(super) fn done(
        &mut self,
        did: AutomodDid,
        result: Result<Option<Box<AutomodRule>>, String>,
    ) {
        match did {
            AutomodDid::Created | AutomodDid::Edited(_) => {
                let Some(form) = self.form.as_mut().filter(|form| form.saving) else {
                    // Closed meanwhile: the list still takes the rule.
                    if let Ok(Some(rule)) = result {
                        self.put(*rule);
                    }
                    return;
                };
                match result {
                    Ok(rule) => {
                        if let Some(rule) = rule {
                            self.put(*rule);
                        }
                        self.form = None;
                    }
                    Err(error) => {
                        form.saving = false;
                        form.error = Some(error);
                    }
                }
            }
            AutomodDid::Enabled(id) => {
                if self.sending.as_ref() == Some(&id) {
                    self.sending = None;
                }
                match result {
                    Ok(Some(rule)) => self.put(*rule),
                    Ok(None) => {}
                    Err(error) => {
                        if let Some(rule) = self.rules.iter_mut().find(|rule| rule.id == id) {
                            rule.enabled = !rule.enabled;
                        }
                        self.error = Some(error);
                    }
                }
            }
            AutomodDid::Deleted(id) => {
                if self.sending.as_ref() == Some(&id) {
                    self.sending = None;
                }
                if self.deleting.as_ref() == Some(&id) {
                    self.deleting = None;
                }
                match result {
                    Ok(_) => self.rules.retain(|rule| rule.id != id),
                    Err(error) => self.error = Some(error),
                }
            }
        }
    }

    /// A rule as Discord has it, in its place or after the others.
    fn put(&mut self, rule: AutomodRule) {
        match self.rules.iter_mut().find(|known| known.id == rule.id) {
            Some(known) => *known = rule,
            None => self.rules.push(rule),
        }
    }
}

impl AutomodForm {
    /// A new rule's form, with Discord's defaults: messages blocked, or a
    /// member's interactions for a Member Profile rule.
    pub fn new(kind: AutomodKind) -> Self {
        Self {
            editing: None,
            kind,
            name: kind.words().to_owned(),
            keywords: String::new(),
            regex: String::new(),
            allowed: String::new(),
            presets: Vec::new(),
            mention_limit: DEFAULT_MENTIONS.to_string(),
            raid_protection: false,
            block: kind.blocks_messages(),
            block_message: String::new(),
            alert: false,
            alert_channel: None,
            timeout: false,
            timeout_seconds: AUTOMOD_TIMEOUTS[0].0,
            enabled: true,
            exempt_roles: Vec::new(),
            exempt_channels: Vec::new(),
            others: Vec::new(),
            whole: Default::default(),
            saving: false,
            error: None,
        }
    }

    /// A rule's form, as the rule stands.
    pub fn edit(rule: &AutomodRule) -> Self {
        let mut form = Self::new(rule.kind);
        form.editing = Some(rule.id.clone());
        form.name.clone_from(&rule.name);
        form.keywords = rule.keywords.join(", ");
        form.regex = rule.regex.join("\n");
        form.allowed = rule.allowed.join(", ");
        form.whole = [with_commas(&rule.keywords), with_commas(&rule.allowed)];
        form.presets.clone_from(&rule.presets);
        if rule.kind == AutomodKind::MentionSpam {
            form.mention_limit = rule.mention_limit.to_string();
        }
        form.raid_protection = rule.raid_protection;
        form.block = false;
        for action in &rule.actions {
            match action {
                AutomodAction::Block { message } => {
                    form.block = true;
                    form.block_message = message.clone().unwrap_or_default();
                }
                AutomodAction::Alert { channel } => {
                    form.alert = true;
                    form.alert_channel = Some(channel.clone());
                }
                AutomodAction::Timeout { seconds } => {
                    form.timeout = true;
                    form.timeout_seconds = *seconds;
                }
                // Always so for a Member Profile rule, and only there.
                AutomodAction::BlockInteraction => {}
                AutomodAction::Other { .. } => form.others.push(action.clone()),
            }
        }
        form.enabled = rule.enabled;
        form.exempt_roles.clone_from(&rule.exempt_roles);
        form.exempt_channels.clone_from(&rule.exempt_channels);
        form
    }

    /// Takes from the rule as it's `now` all that was left as it `was`:
    /// Save sends the whole rule, and would undo what changed elsewhere.
    fn follow(&mut self, was: &Self, now: Self) {
        fn take<T: PartialEq>(mine: &mut T, was: &T, now: T) {
            if *mine == *was {
                *mine = now;
            }
        }
        let [keywords, allowed] = now.whole;
        if self.keywords == was.keywords {
            self.keywords = now.keywords;
            self.whole[0] = keywords;
        }
        if self.allowed == was.allowed {
            self.allowed = now.allowed;
            self.whole[1] = allowed;
        }
        take(&mut self.name, &was.name, now.name);
        take(&mut self.regex, &was.regex, now.regex);
        take(&mut self.presets, &was.presets, now.presets);
        take(
            &mut self.mention_limit,
            &was.mention_limit,
            now.mention_limit,
        );
        take(
            &mut self.raid_protection,
            &was.raid_protection,
            now.raid_protection,
        );
        take(&mut self.block, &was.block, now.block);
        take(
            &mut self.block_message,
            &was.block_message,
            now.block_message,
        );
        take(&mut self.alert, &was.alert, now.alert);
        take(
            &mut self.alert_channel,
            &was.alert_channel,
            now.alert_channel,
        );
        take(&mut self.timeout, &was.timeout, now.timeout);
        take(
            &mut self.timeout_seconds,
            &was.timeout_seconds,
            now.timeout_seconds,
        );
        take(&mut self.exempt_roles, &was.exempt_roles, now.exempt_roles);
        take(
            &mut self.exempt_channels,
            &was.exempt_channels,
            now.exempt_channels,
        );
        // Its switch, and what the form can't show, aren't written.
        self.enabled = now.enabled;
        self.others = now.others;
    }

    /// Takes a change: whether it was the form's to take (none for Save
    /// and Cancel, which are the page's).
    fn input(&mut self, input: &AutomodInput) -> Option<bool> {
        let kind = self.kind;
        match input {
            AutomodInput::Save | AutomodInput::Cancel => return None,
            AutomodInput::Write(field, text) => {
                let text = text.clone();
                match field {
                    AutomodText::Name => self.name = text,
                    AutomodText::Keywords => self.keywords = text,
                    AutomodText::Regex => self.regex = text,
                    AutomodText::Allowed => self.allowed = text,
                    AutomodText::MentionLimit => {
                        if text.chars().all(|c| c.is_ascii_digit()) && text.len() <= 2 {
                            self.mention_limit = text;
                        }
                    }
                    AutomodText::BlockMessage => self.block_message = text,
                }
            }
            AutomodInput::Preset(preset) if kind == AutomodKind::Preset => {
                if let Some(at) = self.presets.iter().position(|known| known == preset) {
                    self.presets.remove(at);
                } else if AUTOMOD_PRESETS.iter().any(|(known, _)| known == preset) {
                    self.presets.push(*preset);
                    self.presets.sort_unstable();
                }
            }
            AutomodInput::RaidProtection if kind == AutomodKind::MentionSpam => {
                self.raid_protection = !self.raid_protection;
            }
            AutomodInput::Block if kind.blocks_messages() => self.block = !self.block,
            AutomodInput::Alert => self.alert = !self.alert,
            AutomodInput::Timeout if kind.times_out() => self.timeout = !self.timeout,
            AutomodInput::AlertChannel(channel) => {
                self.alert_channel = Some(channel.clone());
                self.alert = true;
            }
            AutomodInput::TimeoutFor(seconds)
                if kind.times_out()
                    && AUTOMOD_TIMEOUTS.iter().any(|(known, _)| known == seconds) =>
            {
                self.timeout_seconds = *seconds;
                self.timeout = true;
            }
            AutomodInput::ExemptRole(role) => {
                toggle(&mut self.exempt_roles, role, EXEMPT_ROLES_LIMIT);
            }
            AutomodInput::ExemptChannel(channel) if kind != AutomodKind::MemberProfile => {
                toggle(&mut self.exempt_channels, channel, EXEMPT_CHANNELS_LIMIT);
            }
            _ => return Some(false),
        }
        Some(true)
    }

    /// Why the rule can't be saved as it is, in Discord's limits.
    pub fn problem(&self) -> Option<&'static str> {
        let kind = self.kind;
        let name = self.name.trim();
        if name.is_empty() {
            return Some("Give the rule a name.");
        }
        if name.chars().count() > RULE_NAME_LIMIT {
            return Some("A rule's name can be up to 100 characters.");
        }
        if kind.has_keywords() {
            let (keywords, regex) = (self.keyword_list(), self.regex_list());
            if keywords.is_empty() && regex.is_empty() {
                return Some("Please enter at least one keyword or one regex pattern.");
            }
            if keywords.len() > KEYWORDS_LIMIT {
                return Some("A rule can have up to 1000 keywords.");
            }
            if keywords
                .iter()
                .any(|word| word.chars().count() > KEYWORD_LENGTH)
            {
                return Some("Each keyword can be up to 60 characters.");
            }
            if regex.len() > REGEX_LIMIT {
                return Some("A rule can have up to 10 regex patterns.");
            }
            if regex
                .iter()
                .any(|pattern| pattern.chars().count() > REGEX_LENGTH)
            {
                return Some("Each regex pattern can be up to 260 characters.");
            }
        }
        if let Some(limit) = kind.allowed_limit() {
            let allowed = self.allowed_list();
            if allowed.len() > limit {
                return Some(if limit == 100 {
                    "A rule can allow up to 100 words."
                } else {
                    "A rule can allow up to 1000 words."
                });
            }
            if allowed
                .iter()
                .any(|word| word.chars().count() > KEYWORD_LENGTH)
            {
                return Some("Each allowed word can be up to 60 characters.");
            }
        }
        if kind == AutomodKind::Preset && self.presets.is_empty() {
            return Some("Choose at least one list.");
        }
        if kind == AutomodKind::MentionSpam && self.mentions().is_none() {
            return Some("Enter a number between 1 and 50.");
        }
        if self.block
            && kind.blocks_messages()
            && self.block_message.chars().count() > CUSTOM_MESSAGE_LENGTH
        {
            return Some("The custom message can be up to 150 characters.");
        }
        if self.alert && self.alert_channel.is_none() {
            return Some("Choose a channel for the alerts.");
        }
        if self.actions().is_empty() {
            return Some("Please add at least one action to this rule.");
        }
        None
    }

    /// How many more a list may have, or characters a text, below none
    /// once past Discord's limit.
    pub fn left(&self, field: AutomodText) -> i64 {
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        let (limit, used) = match field {
            AutomodText::Name => (RULE_NAME_LIMIT, self.name.trim().chars().count()),
            AutomodText::Keywords => (KEYWORDS_LIMIT, self.keyword_list().len()),
            AutomodText::Regex => (REGEX_LIMIT, self.regex_list().len()),
            AutomodText::Allowed => (
                self.kind.allowed_limit().unwrap_or(0),
                self.allowed_list().len(),
            ),
            AutomodText::BlockMessage => {
                (CUSTOM_MESSAGE_LENGTH, self.block_message.chars().count())
            }
            AutomodText::MentionLimit => (0, 0),
        };
        count(limit) - count(used)
    }

    fn keyword_list(&self) -> Vec<String> {
        items(&self.keywords, &['\n', ','], &self.whole[0])
    }

    fn regex_list(&self) -> Vec<String> {
        items(&self.regex, &['\n'], &[])
    }

    fn allowed_list(&self) -> Vec<String> {
        items(&self.allowed, &['\n', ','], &self.whole[1])
    }

    fn mentions(&self) -> Option<u8> {
        self.mention_limit
            .trim()
            .parse()
            .ok()
            .filter(|limit| (1..=MENTION_LIMIT).contains(limit))
    }

    /// The actions chosen, as far as the kind allows them, then those
    /// BACKCORD doesn't know.
    fn actions(&self) -> Vec<AutomodAction> {
        let kind = self.kind;
        let mut actions = Vec::new();
        if self.block && kind.blocks_messages() {
            let message = self.block_message.trim();
            actions.push(AutomodAction::Block {
                message: (!message.is_empty()).then(|| message.to_owned()),
            });
        }
        if self.alert
            && let Some(channel) = &self.alert_channel
        {
            actions.push(AutomodAction::Alert {
                channel: channel.clone(),
            });
        }
        if self.timeout && kind.times_out() {
            actions.push(AutomodAction::Timeout {
                seconds: self.timeout_seconds,
            });
        }
        if kind == AutomodKind::MemberProfile {
            actions.push(AutomodAction::BlockInteraction);
        }
        actions.extend(self.others.iter().cloned());
        actions
    }

    /// The rule as the form would save it.
    pub fn rule(&self) -> AutomodRule {
        let kind = self.kind;
        let keywords = kind.has_keywords();
        AutomodRule {
            id: self.editing.clone().unwrap_or_default(),
            name: self.name.trim().to_owned(),
            kind,
            enabled: self.enabled,
            keywords: if keywords {
                self.keyword_list()
            } else {
                Vec::new()
            },
            regex: if keywords {
                self.regex_list()
            } else {
                Vec::new()
            },
            allowed: if kind.allowed_limit().is_some() {
                self.allowed_list()
            } else {
                Vec::new()
            },
            presets: if kind == AutomodKind::Preset {
                self.presets.clone()
            } else {
                Vec::new()
            },
            mention_limit: if kind == AutomodKind::MentionSpam {
                self.mentions().unwrap_or(DEFAULT_MENTIONS)
            } else {
                0
            },
            raid_protection: kind == AutomodKind::MentionSpam && self.raid_protection,
            actions: self.actions(),
            exempt_roles: self.exempt_roles.clone(),
            exempt_channels: self.exempt_channels.clone(),
        }
    }
}

/// Takes an id out of a list, or adds it while the list is under its limit.
fn toggle(list: &mut Vec<String>, id: &str, limit: usize) {
    if let Some(at) = list.iter().position(|known| known == id) {
        list.remove(at);
    } else if list.len() < limit {
        list.push(id.to_owned());
    }
}

/// Those of a rule's `words` holding a comma, which bots and other clients can
/// give it: the form's text keeps each whole. One whose pieces are all words
/// of the rule too is left out, as in the text it can't be told from them.
fn with_commas(words: &[String]) -> Vec<String> {
    let known = |piece: &str| words.iter().any(|word| word.trim() == piece.trim());
    words
        .iter()
        .filter(|word| word.contains(',') && !word.split(',').all(known))
        .cloned()
        .collect()
}

/// A list typed as text: split at each of `marks` but those in one of
/// `whole`, each trimmed, the empty and repeated left out.
fn items(text: &str, marks: &[char], whole: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut found: Vec<String> = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        // The longest of the whole ones that is here, and nothing more.
        let kept = whole
            .iter()
            .map(|phrase| phrase.trim())
            .filter(|phrase| {
                rest.strip_prefix(*phrase).is_some_and(|after| {
                    let after = after.trim_start_matches([' ', '\t', '\r']);
                    after.is_empty() || after.starts_with(marks)
                })
            })
            .map(str::len)
            .max()
            .unwrap_or(0);
        let end = rest[kept..].find(marks).map(|at| kept + at);
        let item = rest[..end.unwrap_or(rest.len())].trim();
        if !item.is_empty() && seen.insert(item) {
            found.push(item.to_owned());
        }
        let Some(end) = end else {
            return found;
        };
        // Every mark is one byte.
        rest = &rest[end + 1..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, kind: AutomodKind) -> AutomodRule {
        AutomodRule {
            id: id.into(),
            name: format!("rule {id}"),
            kind,
            enabled: true,
            keywords: vec![],
            regex: vec![],
            allowed: vec![],
            presets: vec![],
            mention_limit: 0,
            raid_protection: false,
            actions: vec![AutomodAction::Block { message: None }],
            exempt_roles: vec![],
            exempt_channels: vec![],
        }
    }

    fn write(page: &mut AutomodPage, field: AutomodText, text: &str) {
        assert_eq!(page.input(AutomodInput::Write(field, text.into())), None);
    }

    #[test]
    fn rules_changed_elsewhere_keep_what_was_written() {
        let form = |page: &AutomodPage| page.form.as_deref().cloned().unwrap();
        let mut page = AutomodPage::new(vec![rule("1", AutomodKind::Keyword)]);
        page.input(AutomodInput::Edit("1".into()));
        let mut renamed = rule("1", AutomodKind::Keyword);
        renamed.name = "Theirs".into();
        renamed.keywords = vec!["spam".into()];
        page.follow(vec![renamed.clone()]);
        assert_eq!(form(&page).name, "Theirs", "nothing was written");

        write(&mut page, AutomodText::Name, "Mine");
        renamed.enabled = false;
        renamed.keywords = vec!["spam".into(), "one, two".into()];
        renamed.exempt_roles = vec!["20".into()];
        renamed.actions.push(AutomodAction::Alert {
            channel: "11".into(),
        });
        page.follow(vec![renamed.clone()]);
        let kept = form(&page);
        assert_eq!(kept.name, "Mine");
        assert!(!kept.rule().enabled, "its switch follows");
        // So does all that wasn't written, which saving would undo.
        let saved = kept.rule();
        assert_eq!(saved.keywords, renamed.keywords);
        assert_eq!(saved.exempt_roles, renamed.exempt_roles);
        assert_eq!(saved.actions, renamed.actions);

        // Deleted elsewhere, what was written may make it again.
        page.follow(vec![]);
        let kept = form(&page);
        assert_eq!((kept.name.as_str(), kept.editing.as_ref()), ("Mine", None));
        assert_eq!(kept.error.as_deref(), Some(RULE_GONE));
        assert!(matches!(
            page.input(AutomodInput::Save),
            Some(AutomodAsk::Create(_))
        ));
        assert!(!page.settled(), "Discord is taking it");

        // Without anything written, the form and the question go with it.
        let mut page = AutomodPage::new(vec![rule("1", AutomodKind::Keyword)]);
        page.input(AutomodInput::Edit("1".into()));
        page.follow(vec![]);
        assert!(page.form.is_none());
        let mut page = AutomodPage::new(vec![rule("1", AutomodKind::Keyword)]);
        page.input(AutomodInput::Delete("1".into()));
        page.follow(vec![]);
        assert_eq!(page.input(AutomodInput::ConfirmDelete), None);
    }

    #[test]
    fn create_rule_offers_only_the_kinds_under_their_limit() {
        let mut rules: Vec<AutomodRule> = (0..5)
            .map(|n| rule(&n.to_string(), AutomodKind::Keyword))
            .collect();
        rules.push(rule("10", AutomodKind::Spam));
        rules.push(rule("11", AutomodKind::Other(7)));
        let mut page = AutomodPage::new(rules);
        assert_eq!(
            page.offered(),
            [
                AutomodKind::Keyword,
                AutomodKind::Preset,
                AutomodKind::MentionSpam,
                AutomodKind::MemberProfile
            ]
        );
        page.rules.push(rule("5", AutomodKind::Keyword));
        assert!(
            !page.offered().contains(&AutomodKind::Keyword),
            "six at most"
        );
        page.input(AutomodInput::Menu("5".into()));
        assert!(page.picking && page.menu.as_deref() == Some("5"));
        page.input(AutomodInput::Menu("5".into()));
        assert!(!page.picking && page.menu.is_none());
        assert_eq!(page.input(AutomodInput::Kind(AutomodKind::Spam)), None);
        assert!(page.form.is_none(), "the server has its spam rule");
        page.input(AutomodInput::Kind(AutomodKind::Preset));
        assert_eq!(
            page.form.as_ref().map(|form| form.kind),
            Some(AutomodKind::Preset)
        );
        // A kind BACKCORD doesn't set up isn't edited.
        page.input(AutomodInput::Cancel);
        page.input(AutomodInput::Edit("11".into()));
        assert!(page.form.is_none());
    }

    #[test]
    fn a_keyword_rule_is_saved_with_its_lists_and_actions() {
        let mut page = AutomodPage::new(vec![]);
        page.input(AutomodInput::Kind(AutomodKind::Keyword));
        assert_eq!(
            page.form.as_ref().and_then(|form| form.problem()),
            Some("Please enter at least one keyword or one regex pattern.")
        );
        write(&mut page, AutomodText::Name, " No spoilers ");
        write(
            &mut page,
            AutomodText::Keywords,
            "spoiler, ending\n*leak*, spoiler",
        );
        write(&mut page, AutomodText::Regex, "a{1,3}b\n\n");
        write(&mut page, AutomodText::Allowed, "spoilerfree");
        page.input(AutomodInput::Alert);
        assert_eq!(
            page.form.as_ref().and_then(|form| form.problem()),
            Some("Choose a channel for the alerts.")
        );
        page.input(AutomodInput::AlertChannel("30".into()));
        page.input(AutomodInput::TimeoutFor(600));
        write(&mut page, AutomodText::BlockMessage, "Not here.");
        let Some(AutomodAsk::Create(rule)) = page.input(AutomodInput::Save) else {
            panic!("not created");
        };
        assert_eq!(rule.name, "No spoilers");
        assert_eq!(rule.keywords, ["spoiler", "ending", "*leak*"]);
        assert_eq!(rule.regex, ["a{1,3}b"], "a pattern keeps its commas");
        assert_eq!(rule.allowed, ["spoilerfree"]);
        assert_eq!(
            rule.actions,
            [
                AutomodAction::Block {
                    message: Some("Not here.".into())
                },
                AutomodAction::Alert {
                    channel: "30".into()
                },
                AutomodAction::Timeout { seconds: 600 },
            ]
        );
        assert!(rule.enabled, "on, as Discord's client makes them");
        assert_eq!(page.input(AutomodInput::Save), None, "once");

        // Discord's refusal shows on the form, which stays to try again.
        page.done(AutomodDid::Created, Err("Invalid regex".into()));
        let form = page.form.as_ref().unwrap();
        assert!(!form.saving && form.error.as_deref() == Some("Invalid regex"));
        page.input(AutomodInput::Save);
        let mut made = *rule;
        made.id = "40".into();
        page.done(AutomodDid::Created, Ok(Some(Box::new(made))));
        assert!(page.form.is_none());
        assert_eq!(page.count(AutomodKind::Keyword), 1);
    }

    #[test]
    fn each_kind_saves_only_what_it_has() {
        let form = |kind| {
            let mut form = AutomodForm::new(kind);
            form.keywords = "word".into();
            form.allowed = "fine".into();
            form.alert = true;
            form.alert_channel = Some("30".into());
            form.timeout = true;
            form.raid_protection = true;
            form
        };
        // Spam: nothing more, and no timeout.
        let spam = form(AutomodKind::Spam).rule();
        assert!(spam.keywords.is_empty() && spam.allowed.is_empty());
        assert!(
            !spam
                .actions
                .contains(&AutomodAction::Timeout { seconds: 60 })
        );
        assert!(!spam.raid_protection);
        // Presets: the lists and allowed words.
        let mut preset = form(AutomodKind::Preset);
        assert_eq!(preset.problem(), Some("Choose at least one list."));
        for list in [3, 2, 1, 2] {
            preset.input(&AutomodInput::Preset(list));
        }
        assert_eq!(preset.rule().presets, [1, 3]);
        assert_eq!(preset.rule().allowed, ["fine"]);
        assert!(preset.rule().keywords.is_empty());
        // Mentions: the limit, from 1 to 50, and raid protection.
        let mut mentions = form(AutomodKind::MentionSpam);
        assert_eq!(mentions.rule().mention_limit, 20);
        assert!(mentions.rule().raid_protection);
        mentions.mention_limit = "51".into();
        assert_eq!(mentions.problem(), Some("Enter a number between 1 and 50."));
        mentions.mention_limit = "0".into();
        assert!(mentions.problem().is_some());
        // A member's profile: interactions blocked, never a message, nor a
        // timeout.
        let profile = form(AutomodKind::MemberProfile).rule();
        assert_eq!(
            profile.actions,
            [
                AutomodAction::Alert {
                    channel: "30".into()
                },
                AutomodAction::BlockInteraction
            ]
        );
        assert_eq!(profile.keywords, ["word"]);
        let mut none = AutomodForm::new(AutomodKind::Spam);
        none.block = false;
        assert_eq!(
            none.problem(),
            Some("Please add at least one action to this rule.")
        );
    }

    #[test]
    fn limits_are_discords() {
        let mut form = AutomodForm::new(AutomodKind::Keyword);
        form.keywords = "x".repeat(61);
        assert_eq!(
            form.problem(),
            Some("Each keyword can be up to 60 characters.")
        );
        form.keywords = (0..1001)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(form.problem(), Some("A rule can have up to 1000 keywords."));
        form.keywords = "ok".into();
        form.regex = (0..11)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            form.problem(),
            Some("A rule can have up to 10 regex patterns.")
        );
        form.regex.clear();
        form.allowed = (0..101)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(form.problem(), Some("A rule can allow up to 100 words."));
        let mut preset = AutomodForm::new(AutomodKind::Preset);
        preset.allowed = form.allowed.clone();
        preset.presets = vec![1];
        assert_eq!(preset.problem(), None, "a Preset rule allows 1000");
        form.allowed.clear();
        form.block_message = "x".repeat(151);
        assert_eq!(
            form.problem(),
            Some("The custom message can be up to 150 characters.")
        );
        form.block_message.clear();
        form.name = "  ".into();
        assert_eq!(form.problem(), Some("Give the rule a name."));
    }

    #[test]
    fn editing_keeps_what_the_form_doesnt_show() {
        let mut kept = rule("7", AutomodKind::Keyword);
        kept.keywords = vec!["a".into(), "b".into()];
        kept.regex = vec!["x,y".into(), "z".into()];
        kept.enabled = false;
        kept.exempt_roles = vec!["20".into()];
        kept.exempt_channels = vec!["30".into()];
        kept.actions.push(AutomodAction::Other {
            kind: 9,
            metadata: serde_json::json!({"x": 1}),
        });
        let mut page = AutomodPage::new(vec![kept.clone()]);
        page.input(AutomodInput::Edit("7".into()));
        let form = page.form.as_ref().unwrap();
        assert_eq!(
            (form.keywords.as_str(), form.regex.as_str()),
            ("a, b", "x,y\nz")
        );
        assert_eq!(
            (form.exempt_roles.len(), form.exempt_channels.len()),
            (1, 1)
        );
        let Some(AutomodAsk::Edit(edited)) = page.input(AutomodInput::Save) else {
            panic!("not edited");
        };
        assert_eq!(*edited, kept, "unchanged, it saves the rule as it was");
    }

    #[test]
    fn a_word_holding_a_comma_stays_one_as_its_rule_is_edited() {
        let mut kept = rule("7", AutomodKind::Keyword);
        kept.keywords = vec!["one".into(), "well, actually".into(), "two".into()];
        kept.allowed = vec!["yes, sir".into()];
        let mut page = AutomodPage::new(vec![kept.clone()]);
        page.input(AutomodInput::Edit("7".into()));
        assert!(!page.edited());
        let saved = |page: &AutomodPage| page.form.as_ref().unwrap().rule();
        assert_eq!(saved(&page), kept, "unchanged, it saves the rule as it was");
        write(
            &mut page,
            AutomodText::Keywords,
            "well, actually, new, well, actually then\nwell",
        );
        assert_eq!(
            saved(&page).keywords,
            ["well, actually", "new", "well", "actually then"],
            "only that phrase, and nothing longer"
        );
        // One whose pieces are words of the rule too reads as those.
        kept.keywords = vec!["a".into(), "b".into(), "a, b".into()];
        let mut page = AutomodPage::new(vec![kept]);
        page.input(AutomodInput::Edit("7".into()));
        assert_eq!(saved(&page).keywords, ["a", "b"]);
    }

    #[test]
    fn a_kinds_next_rule_is_numbered_after_the_names_taken() {
        let mut first = rule("1", AutomodKind::Keyword);
        first.name = AutomodKind::Keyword.words().into();
        let mut page = AutomodPage::new(vec![first]);
        page.input(AutomodInput::Kind(AutomodKind::Keyword));
        assert_eq!(page.form.as_ref().unwrap().name, "Block Custom Words 2");
        // As it opened, the form has nothing to lose.
        assert!(!page.edited());
        page.input(AutomodInput::Alert);
        assert!(page.edited());
        page.input(AutomodInput::Cancel);
        page.input(AutomodInput::Edit("1".into()));
        assert!(!page.edited());
        write(&mut page, AutomodText::Keywords, "spoiler");
        assert!(page.edited());
    }

    #[test]
    fn exemptions_are_picked_and_taken_back_within_discords_limits() {
        let mut words = rule("7", AutomodKind::Keyword);
        words.keywords = vec!["bad".into()];
        let mut page = AutomodPage::new(vec![words]);
        page.input(AutomodInput::Edit("7".into()));
        page.input(AutomodInput::ExemptRole("20".into()));
        page.input(AutomodInput::ExemptChannel("30".into()));
        page.input(AutomodInput::ExemptChannel("31".into()));
        page.input(AutomodInput::ExemptChannel("30".into()));
        for role in 0..30 {
            page.input(AutomodInput::ExemptRole(format!("r{role}")));
        }
        let Some(AutomodAsk::Edit(edited)) = page.input(AutomodInput::Save) else {
            panic!("not edited");
        };
        assert_eq!(edited.exempt_roles.len(), EXEMPT_ROLES_LIMIT);
        assert_eq!(edited.exempt_roles[0], "20");
        assert_eq!(edited.exempt_channels, ["31"]);

        let mut page = AutomodPage::new(vec![]);
        page.input(AutomodInput::Kind(AutomodKind::MemberProfile));
        page.input(AutomodInput::ExemptChannel("30".into()));
        page.input(AutomodInput::ExemptRole("20".into()));
        let form = page.form.as_ref().unwrap();
        assert!(
            form.exempt_channels.is_empty(),
            "a profile isn't in a channel"
        );
        assert_eq!(form.exempt_roles, ["20"]);
    }

    #[test]
    fn the_switch_shows_at_once_and_goes_back_if_refused_and_delete_asks_first() {
        let mut page = AutomodPage::new(vec![rule("7", AutomodKind::Spam)]);
        assert_eq!(
            page.input(AutomodInput::Enable("7".into())),
            Some(AutomodAsk::Enable {
                rule: "7".into(),
                enabled: false
            })
        );
        assert!(!page.rules[0].enabled);
        assert_eq!(
            page.input(AutomodInput::Enable("7".into())),
            None,
            "one at a time"
        );
        page.done(
            AutomodDid::Enabled("7".into()),
            Err("Missing Permissions".into()),
        );
        assert!(page.rules[0].enabled && page.sending.is_none());
        assert_eq!(page.error.as_deref(), Some("Missing Permissions"));

        assert_eq!(page.input(AutomodInput::Delete("7".into())), None);
        assert_eq!(page.deleting.as_deref(), Some("7"));
        assert_eq!(
            page.input(AutomodInput::ConfirmDelete),
            Some(AutomodAsk::Delete("7".into()))
        );
        page.done(AutomodDid::Deleted("7".into()), Ok(None));
        assert!(page.rules.is_empty() && page.deleting.is_none());
    }
}
