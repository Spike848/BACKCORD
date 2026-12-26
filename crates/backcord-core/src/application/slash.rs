//! The `/` picker in the composer and the app command being written there:
//! which commands fit the channel, the options as the person fills them, and
//! the checks Discord leaves to the client before a command goes. See
//! docs/discord/messages.md, "Apps' commands".
//!
//! A command is written one option at a time. The composer's text is the
//! focused option's, so the draft of a room in command mode is that text,
//! never saved; Tab moves between options, and Enter runs the command once
//! every option passes its checks. docs.discord.food says these checks are
//! the client's alone ("This validation is client-side only").
//!
//! The index is asked for only once the person types `/`, and kept, by
//! application/commands.rs, which also says which of its commands the person
//! may use; autocomplete only on a keystroke in an option that has it; a
//! command runs only on Enter, or from a menu's "Apps" (application/commands.rs).

use std::cell::OnceCell;

use serde_json::{Value, json};

use super::*;
use crate::built_in::BuiltIn;
use crate::chat::{CommandRun, Permission};

// Option types, as docs.discord.food lists them
// (interactions/application-commands, "Application Command Option Type").
const SUB_COMMAND: u64 = 1;
const SUB_COMMAND_GROUP: u64 = 2;
const STRING: u64 = 3;
const INTEGER: u64 = 4;
const BOOLEAN: u64 = 5;
const USER: u64 = 6;
const CHANNEL: u64 = 7;
const ROLE: u64 = 8;
const MENTIONABLE: u64 = 9;
const NUMBER: u64 = 10;
const ATTACHMENT: u64 = 11;

/// How many of an app's autocomplete answers a command being written keeps.
const ANSWERS_KEPT: usize = 32;

/// How many people, roles or channels an option offers at once.
const OPTION_SUGGESTIONS: usize = 10;

/// The picker and the command being written in a channel's composer.
#[derive(Default)]
pub struct Slash {
    /// The room the picker is open in, and what follows the `/`.
    query: Option<(String, String)>,
    /// The picker was closed with Escape; it stays closed until the draft
    /// no longer starts with `/`.
    dismissed: bool,
    /// The command being written.
    command: Option<CommandDraft>,
    /// How many commands were started, which numbers each.
    started: u64,
    /// Commands sent, until their answers come.
    sent: Vec<SentCommand>,
    /// The commands this account used, which come first in the picker.
    pub(super) used: CommandsUsed,
    /// A built-in command picked in a room: the composer's text stays its
    /// while it starts with the command's name, an app's of the same name
    /// notwithstanding.
    built_in: Option<(String, BuiltIn)>,
}

/// The app commands this account used, as Discord's `FrecencyUserSettings`
/// counts them, with this session's added: the picker lists the most used
/// lately first, as Discord's "Frequently Used".
#[derive(Default)]
pub(super) struct CommandsUsed {
    /// By command id, as Discord's clients counted them (each command's
    /// keys, for its subcommands and servers, together), with this
    /// session's uses added.
    uses: std::collections::HashMap<String, crate::chat::PlaceUses>,
    /// This session's uses, added again to each count that comes.
    pending: Vec<(String, u64)>,
    /// Discord's counts came, or were asked for.
    fresh: bool,
    asked: bool,
}

/// The most commands the picker lists first as frequently used.
const FREQUENT_COMMANDS: usize = 5;

impl CommandsUsed {
    /// Asks for Discord's counts once, the first time the picker opens.
    fn ask(&mut self) -> bool {
        let ask = !self.fresh && !self.asked;
        self.asked |= ask;
        ask
    }

    /// Counts a use of the command `id` at `now`.
    fn used(&mut self, id: &str, now: u64) {
        self.pending.push((id.to_owned(), now));
        super::place_search::track(&mut self.uses, id, now);
    }

    /// Takes Discord's counts in place of the old, with this session's uses
    /// added again.
    pub(super) fn came(&mut self, result: Result<Vec<(String, crate::chat::PlaceUses)>, String>) {
        self.asked = false;
        match result {
            Ok(commands) => {
                self.fresh = true;
                self.uses.clear();
                for (key, uses) in commands {
                    // Discord's key starts with the command's id.
                    let id: String = key.chars().take_while(char::is_ascii_digit).collect();
                    if id.is_empty() {
                        continue;
                    }
                    let known = self.uses.entry(id).or_default();
                    known.total += uses.total;
                    known.recent.extend(uses.recent);
                    known.recent.sort_unstable();
                    let over = known.recent.len().saturating_sub(10);
                    known.recent.drain(..over);
                }
                for (id, at) in std::mem::take(&mut self.pending) {
                    super::place_search::track(&mut self.uses, &id, at);
                    self.pending.push((id, at));
                }
            }
            Err(error) => tracing::debug!(%error, "could not fetch the commands used"),
        }
    }

    /// The most used commands' ids at `now`, the most used lately first.
    pub(super) fn frequent(&self, now: u64) -> Vec<&str> {
        let mut ranked: Vec<(&str, u32)> = self
            .uses
            .iter()
            .map(|(id, uses)| (id.as_str(), super::place_search::frecency(uses, now)))
            .filter(|(_, frecency)| *frecency > 0)
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        ranked.truncate(FREQUENT_COMMANDS);
        ranked.into_iter().map(|(id, _)| id).collect()
    }
}

/// A command sent, which its channel shows as "Sending command…" until the
/// app's answer comes, or, when it failed, as why, with Retry.
struct SentCommand {
    run: CommandRun,
    app_name: String,
    app_icon: Option<String>,
    /// The interaction's id, which its answer names in
    /// `interaction_metadata`, once Discord gave it.
    interaction: Option<String>,
    /// Why it failed.
    failed: Option<String>,
}

/// What a command row's item starts with.
const SENT_COMMAND: &str = "c:";

/// A command picked from the picker, with what was entered for its options.
pub struct CommandDraft {
    /// Its number among those started, as the same one may be picked again.
    pub serial: u64,
    room: String,
    application: String,
    app_name: String,
    app_icon: Option<String>,
    /// The command as the index gives it, sent along with it.
    command: Arc<Value>,
    /// Its name with its subcommand's, as "config set".
    pub name: String,
    /// The subcommand group and subcommand chosen, outermost first.
    path: Vec<String>,
    pub options: Vec<OptionDraft>,
    /// The option the composer writes.
    pub focused: usize,
    /// Enter was pressed with an option missing or wrong: every option shows
    /// what's wrong with it, the required ones too.
    tried: bool,
    /// The newest autocomplete asked, by nonce, with the option and the
    /// text it asked for; older answers are dropped.
    autocomplete: Option<(String, usize, String)>,
    /// The app's answers so far, by option and text, newest last: text
    /// answered before isn't asked again, as Discord's client keeps them.
    answered: Vec<(usize, String, Vec<Suggestion>)>,
    /// What the app suggested for the focused option.
    suggested: Vec<Suggestion>,
    /// The focused option's suggestions were closed with Escape.
    choices_dismissed: bool,
}

impl CommandDraft {
    /// Which command it is and where it's written: its room, its app and its
    /// name, so a file dialog's answer finds the command it was opened for.
    pub fn id(&self) -> String {
        format!("{} {} {}", self.room, self.application, self.name)
    }

    /// Option `changed` took another value: what the app answered for the
    /// others may go by it, so they're asked again.
    fn forget_answers(&mut self, changed: usize) {
        self.answered.retain(|(option, ..)| *option == changed);
    }
}

/// An option of the command being written.
pub struct OptionDraft {
    /// The option as the index gives it.
    spec: Value,
    pub name: String,
    pub description: String,
    pub kind: u64,
    pub required: bool,
    /// What the composer shows for it: typed, or a choice's name.
    pub text: String,
    /// The choice taken, by the text it put in, and its value.
    chosen: Option<(String, Value)>,
    /// A file for an attachment option.
    pub file: Option<PathBuf>,
    /// For a channel option with `channel_types`, the channels of those
    /// types, by id, as the command was picked; none for any channel.
    channels: Option<HashSet<String>>,
}

impl OptionDraft {
    pub fn is_attachment(&self) -> bool {
        self.kind == ATTACHMENT
    }

    /// What its pill shows: the text, or a file's name.
    pub fn shown(&self) -> String {
        match &self.file {
            Some(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self.text.clone(),
        }
    }
}

/// A row of the list above the composer: a command the picker offers, or a
/// value the focused option may take.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandRow {
    /// The app's name, for a command; nothing for a value.
    pub app: String,
    /// The app's icon or the person's avatar, by address.
    pub icon: Option<String>,
    pub name: String,
    pub description: String,
    /// One of Discord's built-in commands, listed after the apps'.
    pub built_in: bool,
}

/// What Enter does with a built-in command written out in the composer.
pub(super) enum BuiltInSend {
    /// Nothing: it needs a message after its name.
    Nothing,
    /// Sends `text` in its place, read aloud with `tts`.
    Message { text: String, tts: bool },
    /// Changes this account's nickname in the server.
    Nick(String),
}

/// A value an option may take, from its choices, the app's autocomplete,
/// or the people, roles and channels a mention would offer.
#[derive(Clone, Debug, PartialEq)]
struct Suggestion {
    name: String,
    detail: String,
    picture: Option<String>,
    value: Value,
}

fn kind(value: &Value) -> u64 {
    value.get("type").and_then(Value::as_u64).unwrap_or(0)
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// A choice's name, in the account's language where the app gives it.
fn choice_name(choice: &Value) -> &str {
    choice
        .get("name_localized")
        .and_then(Value::as_str)
        .unwrap_or(text(choice, "name"))
}

/// Whether the app itself suggests what `option` may take.
fn autocompletes(option: &OptionDraft) -> bool {
    option.spec.get("autocomplete") == Some(&Value::Bool(true))
}

fn list<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value
        .get(field)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn command_nonce() -> String {
    #[cfg(feature = "discord")]
    {
        backcord_discord::message::nonce()
    }
    #[cfg(not(feature = "discord"))]
    {
        uuid::Uuid::new_v4().simple().to_string()
    }
}

/// What a `<@id>`, `<@&id>` or `<#id>` mention points at.
fn mention_id(mention: &str) -> Option<&str> {
    let inner = mention.strip_prefix('<')?.strip_suffix('>')?;
    inner
        .strip_prefix("@&")
        .or_else(|| inner.strip_prefix('@'))
        .or_else(|| inner.strip_prefix('#'))
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Numbers as Discord prints them: whole ones without a point.
fn number(value: &Value) -> String {
    match value.as_f64() {
        Some(float) if float.fract() == 0.0 && float.abs() < 1e15 => format!("{}", float as i64),
        Some(float) => float.to_string(),
        None => value.to_string(),
    }
}

impl AppState {
    /// The command being written in the selected room's composer.
    pub fn command_draft(&self) -> Option<&CommandDraft> {
        let room = self.selected.as_deref()?;
        self.slash
            .command
            .as_ref()
            .filter(|command| command.room == room)
    }

    /// The command being written, in whichever room, if it's still the one
    /// numbered `serial`.
    pub fn command_started(&self, serial: u64) -> Option<&CommandDraft> {
        let command = self.slash.command.as_ref();
        command.filter(|command| command.serial == serial)
    }

    /// The `/` picker is open over the selected room's composer, with what
    /// follows the `/`.
    pub fn slash_query(&self) -> Option<&str> {
        let room = self.selected.as_deref()?;
        match &self.slash.query {
            Some((at, query))
                if at == room && !self.slash.dismissed && self.draft_in(room).starts_with('/') =>
            {
                Some(query)
            }
            _ => None,
        }
    }

    /// The app answered that nothing fits what the focused option holds,
    /// where the app suggests its values: the list says so.
    pub fn no_options_match(&self) -> bool {
        let Some(command) = self.command_draft() else {
            return false;
        };
        let Some(option) = command.options.get(command.focused) else {
            return false;
        };
        let chosen = option
            .chosen
            .as_ref()
            .is_some_and(|(text, _)| *text == option.text);
        autocompletes(option)
            && !command.choices_dismissed
            && !chosen
            && command.answered.iter().any(|(at, typed, answer)| {
                *at == command.focused && *typed == option.text && answer.is_empty()
            })
    }

    /// The values the focused option may take, matching what was typed.
    fn option_suggestions(&self) -> Vec<Suggestion> {
        self.option_suggestions_among(&OnceCell::new())
    }

    /// [`Self::option_suggestions`], with the people, roles and channels a
    /// mention would offer worked out at most once into `known`.
    fn option_suggestions_among(&self, known: &OnceCell<Vec<Candidate>>) -> Vec<Suggestion> {
        let Some(command) = self.command_draft() else {
            return vec![];
        };
        let Some(option) = command.options.get(command.focused) else {
            return vec![];
        };
        if command.choices_dismissed
            || option
                .chosen
                .as_ref()
                .is_some_and(|(text, _)| text == &option.text)
        {
            return vec![];
        }
        let typed = option.text.trim().to_lowercase();
        let choices = list(&option.spec, "choices");
        if !choices.is_empty() {
            return choices
                .iter()
                .filter(|choice| choice_name(choice).to_lowercase().contains(&typed))
                .map(|choice| Suggestion {
                    name: choice_name(choice).to_owned(),
                    detail: String::new(),
                    picture: None,
                    value: choice.get("value").cloned().unwrap_or(Value::Null),
                })
                .collect();
        }
        if autocompletes(option) {
            return command.suggested.clone();
        }
        match option.kind {
            BOOLEAN => [("True", true), ("False", false)]
                .into_iter()
                .filter(|(name, _)| name.to_lowercase().starts_with(&typed))
                .map(|(name, value)| Suggestion {
                    name: name.into(),
                    detail: String::new(),
                    picture: None,
                    value: Value::Bool(value),
                })
                .collect(),
            USER | ROLE | MENTIONABLE | CHANNEL => {
                let candidates: Vec<&Candidate> = known
                    .get_or_init(|| self.mention_candidates())
                    .iter()
                    .filter(|candidate| takes(option, candidate))
                    .collect();
                let typed = typed.trim_start_matches(['@', '#']);
                mention::matching(&candidates, typed, OPTION_SUGGESTIONS)
                    .into_iter()
                    .filter_map(|candidate| {
                        Some(Suggestion {
                            name: candidate.name.clone(),
                            detail: candidate.username.clone().unwrap_or_default(),
                            picture: candidate.avatar.clone(),
                            value: Value::String(mention_id(&candidate.mention)?.to_owned()),
                        })
                    })
                    .collect()
            }
            _ => vec![],
        }
    }

    /// The option's value as `/interactions` takes it, none when it's
    /// empty, or why it can't be sent. The wording is BACKCORD's: Discord's
    /// own is not documented.
    fn option_value(&self, option: &OptionDraft) -> Result<Option<Value>, String> {
        self.option_sent(option, &OnceCell::new())
    }

    /// [`Self::option_value_among`], as it goes to the app: text written in
    /// an option names people, roles, channels and emoji in Discord's form,
    /// as a message's does. A choice goes as the app gave it.
    fn option_sent(
        &self,
        option: &OptionDraft,
        known: &OnceCell<Vec<Candidate>>,
    ) -> Result<Option<Value>, String> {
        let value = self.option_value_among(option, known)?;
        let chosen = option
            .chosen
            .as_ref()
            .is_some_and(|(text, _)| *text == option.text);
        if option.kind != STRING || chosen || !list(&option.spec, "choices").is_empty() {
            return Ok(value);
        }
        Ok(value.map(|value| match value {
            Value::String(typed) => {
                let named = if typed.contains(['@', '#']) {
                    mention::wire(&typed, known.get_or_init(|| self.mention_candidates()))
                } else {
                    typed
                };
                Value::String(crate::emoji::unicode(&named))
            }
            value => value,
        }))
    }

    /// [`Self::option_value`], with the people, roles and channels a
    /// mention would offer worked out at most once into `known`.
    fn option_value_among(
        &self,
        option: &OptionDraft,
        known: &OnceCell<Vec<Candidate>>,
    ) -> Result<Option<Value>, String> {
        if option.kind == ATTACHMENT {
            return Ok(option.file.as_ref().map(|_| Value::Null));
        }
        if let Some((text, value)) = &option.chosen
            && text == &option.text
        {
            return Ok(Some(value.clone()));
        }
        let typed = option.text.trim();
        if typed.is_empty() {
            return Ok(None);
        }
        let choices = list(&option.spec, "choices");
        if !choices.is_empty() {
            let choice = named(choices, typed, |choice| {
                [choice_name(choice), text(choice, "name")]
            });
            return choice
                .and_then(|choice| choice.get("value").cloned())
                .map(Some)
                .ok_or_else(|| "Pick one of the choices".into());
        }
        let bound = |field: &str| option.spec.get(field).and_then(Value::as_f64);
        let in_range = |value: f64| -> Result<(), String> {
            if let Some(min) = bound("min_value").filter(|min| value < *min) {
                return Err(format!("Must be at least {}", number(&json!(min))));
            }
            if let Some(max) = bound("max_value").filter(|max| value > *max) {
                return Err(format!("Must be at most {}", number(&json!(max))));
            }
            Ok(())
        };
        match option.kind {
            STRING => {
                let length = typed.chars().count() as f64;
                if let Some(min) = bound("min_length").filter(|min| length < *min) {
                    return Err(format!("Must be at least {min} characters"));
                }
                if let Some(max) = bound("max_length").filter(|max| length > *max) {
                    return Err(format!("Must be at most {max} characters"));
                }
                Ok(Some(Value::String(typed.to_owned())))
            }
            INTEGER => {
                let value: i64 = typed
                    .parse()
                    .map_err(|_| "Must be a whole number".to_owned())?;
                in_range(value as f64)?;
                Ok(Some(json!(value)))
            }
            NUMBER => {
                let parsed: f64 = typed
                    .parse()
                    .ok()
                    .filter(|value: &f64| value.is_finite())
                    .ok_or_else(|| "Must be a number".to_owned())?;
                in_range(parsed)?;
                Ok(Some(json!(parsed)))
            }
            BOOLEAN => match typed.to_lowercase().as_str() {
                "true" => Ok(Some(Value::Bool(true))),
                "false" => Ok(Some(Value::Bool(false))),
                _ => Err("Pick True or False".into()),
            },
            USER | ROLE | MENTIONABLE | CHANNEL => {
                // A mention or an id pasted in names one BACKCORD may not
                // have listed.
                let id = mention_id(typed)
                    .or_else(|| {
                        typed
                            .bytes()
                            .all(|byte| byte.is_ascii_digit())
                            .then_some(typed)
                    })
                    .filter(|id| id.len() >= 17);
                if let Some(id) = id {
                    return Ok(Some(Value::String(id.to_owned())));
                }
                let name = typed.trim_start_matches(['@', '#']);
                let candidates: Vec<&Candidate> = known
                    .get_or_init(|| self.mention_candidates())
                    .iter()
                    .filter(|candidate| takes(option, candidate))
                    .collect();
                named(&candidates, name, |candidate| [candidate.name.as_str()])
                    .and_then(|candidate| mention_id(&candidate.mention).map(str::to_owned))
                    .map(|id| Some(Value::String(id)))
                    .ok_or_else(|| {
                        match option.kind {
                            USER => "Pick a member",
                            ROLE => "Pick a role",
                            CHANNEL => "Pick a channel",
                            _ => "Pick a member or a role",
                        }
                        .into()
                    })
            }
            _ => Err("BACKCORD can't fill this option yet".into()),
        }
    }

    /// What's wrong with each option, for its pill: a value that can't be
    /// sent, or, once Enter was pressed, a required one left empty. The
    /// people and roles an option may name are listed once for all.
    pub fn option_errors(&self, command: &CommandDraft) -> Vec<Option<String>> {
        let known = OnceCell::new();
        command
            .options
            .iter()
            .map(|option| match self.option_value_among(option, &known) {
                Err(error) => Some(error),
                Ok(None) if option.required && command.tried => Some("Required".into()),
                Ok(_) => None,
            })
            .collect()
    }
}

/// Which of `list` is called `typed`: the one written so, else the first that
/// differs only in case, in any alphabet, as the list above the composer
/// matches them.
fn named<'a, T, const N: usize>(
    list: &'a [T],
    typed: &str,
    names: impl Fn(&'a T) -> [&'a str; N],
) -> Option<&'a T> {
    let lower = typed.to_lowercase();
    list.iter()
        .find(|one| names(one).contains(&typed))
        .or_else(|| {
            list.iter()
                .find(|one| names(one).iter().any(|name| name.to_lowercase() == lower))
        })
}

/// Whether a mention candidate fits a user, role, mentionable or channel
/// option: a channel option with `channel_types` takes the channels of
/// those types.
fn takes(option: &OptionDraft, candidate: &Candidate) -> bool {
    let role = candidate.group && candidate.mention.starts_with("<@&");
    let person = !candidate.group;
    match option.kind {
        USER => person,
        ROLE => role,
        MENTIONABLE => person || role,
        CHANNEL => {
            candidate.channel
                && option.channels.as_ref().is_none_or(|ids| {
                    mention_id(&candidate.mention).is_some_and(|id| ids.contains(id))
                })
        }
        _ => false,
    }
}

impl Application {
    /// What the picker says above `rows`, [`Self::command_rows`]'s, or in
    /// their place: what it lists, that the commands are on their way, or
    /// why they aren't.
    pub fn command_heading(&self, rows: &[CommandRow]) -> String {
        let state = &self.state;
        if let Some(command) = state.command_draft() {
            return command
                .options
                .get(command.focused)
                .map(|option| option.name.to_uppercase())
                .unwrap_or_default();
        }
        let (Some(room), Some(_)) = (state.selected.as_deref(), state.slash_query()) else {
            return String::new();
        };
        if state.app_commands.loading(room) {
            return "Loading commands…".into();
        }
        if let Some(error) = &state.app_commands.error {
            return error.clone();
        }
        if rows.is_empty() {
            "No commands match".into()
        } else if rows.iter().all(|row| row.built_in) {
            "BUILT-IN".into()
        } else {
            "COMMANDS".into()
        }
    }

    /// The rows the list above the composer shows: the commands the picker
    /// offers, or the values the focused option may take.
    pub fn command_rows(&self) -> Vec<CommandRow> {
        let state = &self.state;
        if state.command_draft().is_some() {
            return state
                .option_suggestions_among(&OnceCell::new())
                .into_iter()
                .map(|suggestion| CommandRow {
                    app: String::new(),
                    icon: suggestion.picture,
                    name: suggestion.name,
                    description: suggestion.detail,
                    built_in: false,
                })
                .collect();
        }
        let (Some(room), Some(query)) = (state.selected.as_deref(), state.slash_query()) else {
            return vec![];
        };
        // Discord's built-in commands after the apps', as its "Built-In"
        // section.
        let built_in = self
            .built_ins_fitting(room, query)
            .into_iter()
            .map(|command| CommandRow {
                app: String::new(),
                icon: None,
                name: command.name().to_owned(),
                description: command.description().to_owned(),
                built_in: true,
            });
        self.slash_commands(room, query)
            .into_iter()
            .map(|command| CommandRow {
                app: command.app_name,
                icon: command.app_icon,
                name: command.name,
                description: command.description,
                built_in: false,
            })
            .chain(built_in)
            .collect()
    }

    /// The built-in commands `room` offers, in Discord's order: `/nick` in
    /// a server's channel alone, `/tts` where this account may send
    /// text-to-speech messages; none outside Discord.
    fn built_ins_in(&self, room: &str) -> Vec<BuiltIn> {
        if Network::of(room) != Network::Discord {
            return vec![];
        }
        let in_server =
            discord::parse_room(room).is_some_and(|(guild, _)| guild != discord::DM_GUILD);
        crate::built_in::ALL
            .into_iter()
            .filter(|command| match command {
                BuiltIn::Nick => in_server,
                BuiltIn::Tts => !in_server || self.may_speak_aloud(room),
                _ => true,
            })
            .collect()
    }

    /// The built-in commands `room` offers whose name fits `query`, as an
    /// app's command's would, the closest first.
    fn built_ins_fitting(&self, room: &str, query: &str) -> Vec<BuiltIn> {
        #[cfg(feature = "discord")]
        {
            let query = query.trim().to_lowercase();
            let mut found: Vec<(u8, BuiltIn)> = self
                .built_ins_in(room)
                .into_iter()
                .filter_map(|command| {
                    Some((commands::command_fit(&query, command.name())?, command))
                })
                .collect();
            found.sort_by_key(|(fit, _)| *fit);
            found.into_iter().map(|(_, command)| command).collect()
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (room, query);
            vec![]
        }
    }

    /// Whether this account may send text-to-speech messages in a server's
    /// `room`, as its roles and the channel's overwrites say.
    fn may_speak_aloud(&self, room: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            use backcord_discord::ready::permission::SEND_TTS_MESSAGES;
            self.command_place(room)
                .is_some_and(|place| place.permissions & SEND_TTS_MESSAGES != 0)
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = room;
            false
        }
    }

    /// Enter on a built-in command written out in `room`'s composer, one it
    /// offers there: the message it makes, and whether it goes read aloud,
    /// or, for `/nick`, the nickname asked for, the draft let go. `None`
    /// for any other text, which goes as it is.
    pub(super) fn built_in_send(&self, room: &str, text: &str) -> Option<BuiltInSend> {
        let (command, rest) = crate::built_in::asked(text)?;
        if !self.built_ins_in(room).contains(&command) {
            return None;
        }
        if command.needs_text() && rest.is_empty() {
            return Some(BuiltInSend::Nothing);
        }
        Some(match command.message(rest) {
            Some(message) => BuiltInSend::Message {
                text: message,
                tts: command == BuiltIn::Tts,
            },
            None => BuiltInSend::Nick(rest.to_owned()),
        })
    }

    /// `/nick` in a server's `room`: this account's nickname there changes to
    /// `nick`, or with none goes back to its name, where it may change it,
    /// as Discord's client checks first; Discord's words say how it went.
    pub(super) fn built_in_nick(&mut self, room: &str, nick: String) -> Vec<Effect> {
        self.state.drafts.remove(room);
        let mut effects = vec![
            Effect::Backend(Command::Typing {
                room: room.to_owned(),
                typing: false,
            }),
            Effect::Backend(Command::SaveDraft {
                room: room.to_owned(),
                body: String::new(),
            }),
        ];
        let may = self.may(room, Permission::ChangeNickname)
            || self.may(room, Permission::ManageNicknames);
        let (Some((guild, _)), Some(user), true) = (
            discord::parse_room(room),
            self.state.discord_user.clone(),
            may,
        ) else {
            self.state.notice =
                Some("You do not have the Change Nickname permission on this server.".into());
            return effects;
        };
        self.state.notice = None;
        effects.push(Effect::Backend(Command::Discord(
            DiscordCommand::OwnNickname {
                server: discord::server_id(guild),
                user,
                nick,
            },
        )));
        effects
    }

    /// The selected room's draft changed: opens or follows the `/` picker,
    /// or, with a command being written, changes its focused option. Gives
    /// back `None` when the draft is the composer's ordinary text.
    pub(super) fn slash_draft(&mut self, room: &str, body: &str) -> Option<Vec<Effect>> {
        if self
            .state
            .slash
            .command
            .as_ref()
            .is_some_and(|command| command.room == room)
        {
            return Some(self.edit_option(room, body));
        }
        // A built-in command picked keeps its text, the picker closed,
        // while it starts with its name.
        match self.state.slash.built_in.take() {
            Some((at, command)) if at == room && crate::built_in::starts(body, command) => {
                self.state.slash.built_in = Some((at, command));
                self.state.slash.query = None;
                self.state.slash.dismissed = false;
                return None;
            }
            _ => {}
        }
        let writing = Network::of(room) == Network::Discord && !self.state.preview;
        let query = body.strip_prefix('/').filter(|_| writing);
        let Some(query) = query else {
            self.state.slash.query = None;
            self.state.slash.dismissed = false;
            return None;
        };
        if query.contains(char::is_whitespace) && !self.state.app_commands.loading(room) {
            // A command's whole name and a space picks it, as in Discord's
            // client, the rest going to its first option; a name a
            // subcommand's starts keeps the picker; anything else is text.
            if let Some((picked, rest)) = self.named_command(room, query) {
                let mut effects = self.write_command(room.to_owned(), picked);
                let takes_text = self
                    .state
                    .command_draft()
                    .is_some_and(|command| !command.options.is_empty());
                if takes_text && !rest.is_empty() {
                    effects.extend(self.set_draft(rest));
                }
                return Some(effects);
            }
            // A built-in command's whole name and a space, where no app's
            // has it, is text that Enter makes the built-in's message.
            if crate::built_in::asked(body)
                .is_some_and(|(command, _)| self.built_ins_in(room).contains(&command))
            {
                self.state.slash.query = None;
                self.state.slash.dismissed = false;
                return None;
            }
            // A word for each of a command's, as Discord's fuzzy search
            // takes `/r a` for `/role add`, keeps the picker too.
            if self.slash_commands(room, query).is_empty() {
                self.state.slash.query = None;
                self.state.slash.dismissed = false;
                return None;
            }
        }
        Some(self.follow_slash(room.to_owned(), query.to_owned()))
    }

    /// The command whose whole name `query` starts with, followed by a
    /// space, and what follows the space. The longest name wins, so
    /// `config set` over `config`.
    fn named_command(&self, room: &str, query: &str) -> Option<(SlashCommand, String)> {
        let picked = self
            .slash_commands(room, "")
            .into_iter()
            .filter(|command| {
                let len = command.name.len();
                query
                    .get(..len)
                    .is_some_and(|head| head.to_lowercase() == command.name.to_lowercase())
                    && query[len..].starts_with(char::is_whitespace)
            })
            // Of two apps' commands of one name, the one listed first, as the
            // picker lights it: `max_by_key` takes the last.
            .rev()
            .max_by_key(|command| command.name.len())?;
        let rest = query[picked.name.len()..].trim_start().to_owned();
        Some((picked, rest))
    }

    /// A command is being written in `room`: its draft is the focused
    /// option's text, not a message's.
    pub(super) fn writes_command_in(&self, room: &str) -> bool {
        self.state
            .slash
            .command
            .as_ref()
            .is_some_and(|command| command.room == room)
    }

    /// A message's text comes back to `room`'s composer: a command being
    /// written there goes, and the picker closes. As an option's text, the
    /// message was lost at the next Tab, or went to the app.
    pub(super) fn leave_command(&mut self, room: &str) {
        if self.writes_command_in(room) {
            self.state.slash.command = None;
            self.state.drafts.remove(room);
        }
        if self.slash_open_in(room) {
            self.state.slash.query = None;
        }
    }

    /// The `/` picker is open in `room`.
    pub(super) fn slash_open_in(&self, room: &str) -> bool {
        self.state
            .slash
            .query
            .as_ref()
            .is_some_and(|(at, _)| at == room)
    }

    /// The draft is `/` and `query` after it: the picker follows it, and
    /// the room's commands are asked for unless they're kept or on their
    /// way.
    fn follow_slash(&mut self, room: String, query: String) -> Vec<Effect> {
        self.state.slash.query = Some((room, query));
        let mut effects: Vec<Effect> = self.ask_command_index().into_iter().collect();
        // The commands used come first, as Discord's settings count them.
        if self.state.discord_linked && self.state.slash.used.ask() {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::CommandsUsed,
            )));
        }
        effects
    }

    /// [`Action::SlashQuery`]: as typing `/` and `query` would.
    pub(super) fn slash_query_action(&mut self, query: String) -> Vec<Effect> {
        self.set_draft(format!("/{query}"))
    }

    /// [`Event::AutocompleteChoices`]: the app's suggestions for the focused
    /// option, if they answer the newest keystroke.
    pub(super) fn slash_autocomplete(&mut self, nonce: &str, choices: &Value) -> Vec<Effect> {
        let Some(command) = self.state.slash.command.as_mut() else {
            return vec![];
        };
        let Some((_, option, typed)) = command.autocomplete.take_if(|(asked, ..)| asked == nonce)
        else {
            return vec![];
        };
        command.suggested = choices
            .as_array()
            .into_iter()
            .flatten()
            .map(|choice| Suggestion {
                name: choice_name(choice).to_owned(),
                detail: String::new(),
                picture: None,
                value: choice.get("value").cloned().unwrap_or(Value::Null),
            })
            .collect();
        if command.answered.len() >= ANSWERS_KEPT {
            command.answered.remove(0);
        }
        command
            .answered
            .push((option, typed, command.suggested.clone()));
        vec![]
    }

    /// [`Action::PickCommand`]: a command the picker offers, which the
    /// composer then writes, or a value for the focused option.
    pub(super) fn pick_command(&mut self, index: usize) -> Vec<Effect> {
        if self.state.command_draft().is_some() {
            let Some(suggestion) = self.state.option_suggestions().into_iter().nth(index) else {
                return vec![];
            };
            let Some(command) = self.state.slash.command.as_mut() else {
                return vec![];
            };
            let focused = command.focused;
            let Some(option) = command.options.get_mut(focused) else {
                return vec![];
            };
            option.text.clone_from(&suggestion.name);
            option.chosen = Some((suggestion.name, suggestion.value));
            command.forget_answers(focused);
            let next = (focused + 1).min(command.options.len() - 1);
            return self.focus_option(next);
        }
        let (Some(room), Some(query)) = (
            self.state.selected.clone(),
            self.state.slash_query().map(str::to_owned),
        ) else {
            return vec![];
        };
        let mut commands = self.slash_commands(&room, &query);
        if index >= commands.len() {
            // A built-in command, after the apps': its name and a space
            // go in the composer, its text from then on.
            let Some(command) = self
                .built_ins_fitting(&room, &query)
                .into_iter()
                .nth(index - commands.len())
            else {
                return vec![];
            };
            self.state.slash.built_in = Some((room.clone(), command));
            self.state.slash.query = None;
            self.state.slash.dismissed = false;
            self.state
                .drafts
                .insert(room, format!("/{} ", command.name()));
            return vec![];
        }
        self.write_command(room, commands.swap_remove(index))
    }

    /// [`Action::LaunchCommand`]: `picked`, one of the open room's
    /// commands, written in its composer as if picked after `/`.
    pub(super) fn launch_command(&mut self, picked: SlashCommand) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        // Only a command the room offers now.
        if !self
            .slash_commands(&room, "")
            .iter()
            .any(|offered| offered.command == picked.command && offered.path == picked.path)
        {
            return vec![];
        }
        self.state.slash.query = None;
        self.write_command(room, picked)
    }

    /// Starts writing `picked` in `room`'s composer, its options as pills.
    fn write_command(&mut self, room: String, picked: SlashCommand) -> Vec<Effect> {
        let Some((command, options)) = self.slash_command_spec(&room, &picked) else {
            return vec![];
        };
        self.state.slash.started += 1;
        let draft = CommandDraft {
            serial: self.state.slash.started,
            room: room.clone(),
            application: picked.app,
            app_name: picked.app_name,
            app_icon: picked.app_icon,
            command,
            name: picked.name,
            path: picked.path,
            options: options
                .into_iter()
                .map(|spec| OptionDraft {
                    name: text(&spec, "name").to_owned(),
                    description: text(&spec, "description").to_owned(),
                    kind: kind(&spec),
                    required: spec.get("required") == Some(&Value::Bool(true)),
                    text: String::new(),
                    chosen: None,
                    file: None,
                    channels: (kind(&spec) == CHANNEL)
                        .then(|| {
                            let types: Vec<u64> = list(&spec, "channel_types")
                                .iter()
                                .filter_map(Value::as_u64)
                                .collect();
                            self.select_channels(&room, &types).map(|ids| {
                                ids.into_iter().map(str::to_owned).collect::<HashSet<_>>()
                            })
                        })
                        .flatten(),
                    spec,
                })
                .collect(),
            focused: 0,
            tried: false,
            autocomplete: None,
            answered: Vec::new(),
            suggested: Vec::new(),
            choices_dismissed: false,
        };
        // One being written in another room goes with its text there, which
        // is an option's: left as that room's draft, Enter would post it.
        if let Some(old) = self.state.slash.command.replace(draft)
            && old.room != room
        {
            self.state.drafts.insert(old.room, String::new());
        }
        self.state.slash.query = None;
        self.state.slash.dismissed = false;
        self.state.drafts.insert(room.clone(), String::new());
        // The `/word` typed to find it is not a draft to keep.
        let mut effects = vec![
            Effect::Backend(Command::Typing {
                room: room.clone(),
                typing: false,
            }),
            Effect::Backend(Command::SaveDraft {
                room,
                body: String::new(),
            }),
        ];
        effects.extend(self.ask_autocomplete());
        effects
    }

    /// [`Action::FocusCommandOption`]: the composer writes that option.
    pub(super) fn focus_option(&mut self, index: usize) -> Vec<Effect> {
        let Some(command) = self.state.slash.command.as_mut() else {
            return vec![];
        };
        let Some(option) = command.options.get(index) else {
            return vec![];
        };
        let text = option.text.clone();
        command.focused = index;
        command.autocomplete = None;
        command.suggested.clear();
        command.choices_dismissed = false;
        let room = command.room.clone();
        self.state.drafts.insert(room, text);
        self.ask_autocomplete()
    }

    /// The composer's text changed with a command being written: it's the
    /// focused option's, and an option with autocomplete asks the app.
    fn edit_option(&mut self, room: &str, body: &str) -> Vec<Effect> {
        self.state.drafts.insert(room.to_owned(), body.to_owned());
        {
            let Some(command) = self.state.slash.command.as_mut() else {
                return vec![];
            };
            let Some(option) = command.options.get_mut(command.focused) else {
                return vec![];
            };
            if option.text == body {
                return vec![];
            }
            body.clone_into(&mut option.text);
            command.choices_dismissed = false;
            let people = matches!(option.kind, USER | MENTIONABLE);
            command.forget_answers(command.focused);
            if people {
                return self.search_option_members(room, body);
            }
        }
        self.ask_autocomplete()
    }

    /// Asks the app what the focused option may take, for what it holds, as
    /// the option takes the composer and at each change after: nothing for
    /// one the app doesn't suggest for, nor for a value already chosen.
    fn ask_autocomplete(&mut self) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        let Some(command) = self.state.slash.command.as_mut() else {
            return vec![];
        };
        let focused = command.focused;
        let Some(option) = command
            .options
            .get(focused)
            .filter(|option| autocompletes(option))
        else {
            return vec![];
        };
        if option
            .chosen
            .as_ref()
            .is_some_and(|(text, _)| *text == option.text)
        {
            return vec![];
        }
        let typed = option.text.clone();
        if let Some((.., answer)) = command
            .answered
            .iter()
            .find(|(option, text, _)| *option == focused && *text == typed)
        {
            command.suggested = answer.clone();
            command.autocomplete = None;
            return vec![];
        }
        let Some(command) = self.state.slash.command.as_ref() else {
            return vec![];
        };
        // Autocomplete always gets the focused option as a string; the
        // others go as they would be sent, attachments left out.
        let mut options = Vec::new();
        for (index, option) in command.options.iter().enumerate() {
            if index == command.focused {
                options.push(json!({
                    "type": option.kind, "name": option.name,
                    "value": option.text, "focused": true,
                }));
            } else if option.kind != ATTACHMENT
                && let Ok(Some(value)) = self.state.option_value(option)
            {
                options.push(json!({"type": option.kind, "name": option.name, "value": value}));
            }
        }
        let nonce = command_nonce();
        let run = CommandRun {
            nonce: nonce.clone(),
            room: command.room.clone(),
            application: command.application.clone(),
            command: command.command.clone(),
            options: nest(&command.path, options),
            target: None,
            files: Vec::new(),
        };
        if let Some(command) = self.state.slash.command.as_mut() {
            command.autocomplete = Some((nonce, focused, typed));
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Autocomplete(Box::new(run)),
        ))]
    }

    /// A server's members named as typed in a user or mentionable option,
    /// asked of Discord as a mention's are, since a server lists only some:
    /// unless the option already offers enough, or that was asked.
    fn search_option_members(&mut self, room: &str, typed: &str) -> Vec<Effect> {
        let query = typed.trim().trim_start_matches('@');
        let in_server =
            discord::parse_room(room).is_some_and(|(guild, _)| guild != discord::DM_GUILD);
        if self.state.preview
            || !in_server
            || query.is_empty()
            || mention_id(query).is_some()
            || self.state.option_suggestions().len() >= OPTION_SUGGESTIONS
            || !self.searched.insert(query.to_lowercase())
        {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SearchMembers {
                room: room.to_owned(),
                query: query.to_owned(),
            },
        ))]
    }

    /// [`Action::SetCommandOption`]: a file for an attachment option, or
    /// text for any other, as typed.
    pub(super) fn set_command_option(&mut self, index: usize, value: String) -> Vec<Effect> {
        let Some(command) = self.state.slash.command.as_mut() else {
            return vec![];
        };
        let Some(option) = command.options.get_mut(index) else {
            return vec![];
        };
        if option.kind == ATTACHMENT {
            option.file = (!value.is_empty()).then(|| PathBuf::from(value));
            return vec![];
        }
        option.text.clone_from(&value);
        option.chosen = None;
        command.forget_answers(index);
        if command.focused == index {
            let room = command.room.clone();
            self.state.drafts.insert(room, value);
        }
        vec![]
    }

    /// [`Action::CloseCommand`]: Escape closes the list above the composer,
    /// then stops writing the command; with `back`, as Backspace in an
    /// empty first option, the command's name goes back in the composer.
    pub(super) fn close_command(&mut self, back: bool) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        if self.state.command_draft().is_none() {
            if self.state.slash_query().is_some() {
                self.state.slash.dismissed = true;
            }
            return vec![];
        }
        let shows_choices =
            !self.state.option_suggestions().is_empty() || self.state.no_options_match();
        if !back
            && shows_choices
            && let Some(command) = self.state.slash.command.as_mut()
        {
            command.choices_dismissed = true;
            return vec![];
        }
        let Some(command) = self.state.slash.command.take() else {
            return vec![];
        };
        if back {
            let body = format!("/{}", command.name);
            self.state.drafts.insert(room.clone(), body);
            self.state.slash.query = Some((room, command.name));
        } else {
            self.state.drafts.insert(room, String::new());
        }
        vec![]
    }

    /// Enter with a command being written: it runs when every option can
    /// be sent and none required is missing; otherwise each pill says
    /// what's wrong, and the first wrong one takes the composer.
    pub(super) fn run_written_command(&mut self, room: &str) -> Vec<Effect> {
        let Some(command) = self.state.command_draft() else {
            return vec![];
        };
        let known = OnceCell::new();
        let wrong = command.options.iter().position(|option| {
            match self.state.option_value_among(option, &known) {
                Err(_) => true,
                Ok(value) => value.is_none() && option.required,
            }
        });
        if let Some(wrong) = wrong {
            if let Some(command) = self.state.slash.command.as_mut() {
                command.tried = true;
            }
            return self.focus_option(wrong);
        }
        let mut options = Vec::new();
        let mut files = Vec::new();
        for option in &command.options {
            let value = if option.kind == ATTACHMENT {
                match &option.file {
                    // Its index among the files, a number, as Discord's
                    // client names it.
                    Some(path) => {
                        files.push(path.clone());
                        json!(files.len() - 1)
                    }
                    None => continue,
                }
            } else {
                match self.state.option_sent(option, &known) {
                    Ok(Some(value)) => value,
                    _ => continue,
                }
            };
            options.push(json!({"type": option.kind, "name": option.name, "value": value}));
        }
        let run = CommandRun {
            // send_command gives it one.
            nonce: String::new(),
            room: room.to_owned(),
            application: command.application.clone(),
            command: command.command.clone(),
            options: nest(&command.path, options),
            target: None,
            files,
        };
        let Some(command) = self.state.slash.command.take() else {
            return vec![];
        };
        self.state.drafts.insert(room.to_owned(), String::new());
        self.start_command(run, command.app_name, command.app_icon)
    }

    /// Sends `run`, from `app_name`'s app, and shows it as sending until
    /// its answer comes: a command written in the composer, or one chosen
    /// from a menu's "Apps".
    pub(super) fn start_command(
        &mut self,
        run: CommandRun,
        app_name: String,
        app_icon: Option<String>,
    ) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        if let Some(id) = run.command["id"].as_str() {
            self.state.slash.used.used(id, crate::clock::now_ms());
        }
        self.state.slash.sent.push(SentCommand {
            run,
            app_name,
            app_icon,
            interaction: None,
            failed: None,
        });
        self.send_command(self.state.slash.sent.len() - 1)
    }

    /// Sends the sent command at `index`, again for a retry, with a new
    /// nonce, and shows it as sending.
    fn send_command(&mut self, index: usize) -> Vec<Effect> {
        let mut nonce = command_nonce();
        // A retry, or a control's click, within the same millisecond takes
        // the next one.
        while self.state.interactions.is_pending(&nonce)
            || self
                .state
                .slash
                .sent
                .iter()
                .any(|sent| sent.run.nonce == nonce)
        {
            nonce = match nonce.parse::<u64>() {
                Ok(number) => (number + 1).to_string(),
                Err(_) => command_nonce(),
            };
        }
        let sent = &mut self.state.slash.sent[index];
        sent.run.nonce.clone_from(&nonce);
        sent.interaction = None;
        sent.failed = None;
        let run = sent.run.clone();
        // A form it answers with opens as a control's does.
        let guild = discord::parse_room(&run.room)
            .map(|(guild, _)| guild)
            .filter(|guild| *guild != discord::DM_GUILD)
            .map(str::to_owned);
        self.state.interactions.command_sent(nonce, guild);
        self.show_sent_commands();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RunCommand(Box::new(run)),
        ))]
    }

    /// Retry on a command that failed, by its row's item.
    pub(super) fn retry_command(&mut self, item: &str) -> Vec<Effect> {
        let nonce = item.strip_prefix(SENT_COMMAND).unwrap_or_default();
        match self
            .state
            .slash
            .sent
            .iter()
            .position(|sent| sent.run.nonce == nonce && sent.failed.is_some())
        {
            Some(index) => self.send_command(index),
            None => vec![],
        }
    }

    /// Cancel on a command that failed: its row goes.
    pub(super) fn cancel_command(&mut self, item: &str) {
        let nonce = item.strip_prefix(SENT_COMMAND).unwrap_or_default();
        self.state
            .slash
            .sent
            .retain(|sent| sent.run.nonce != nonce || sent.failed.is_none());
        self.show_sent_commands();
    }

    /// [`Event::InteractionCreated`]: the id its answer will name.
    pub(super) fn command_created(&mut self, nonce: &str, id: String) {
        if let Some(sent) = self.sent_command(nonce) {
            sent.interaction = Some(id);
        }
    }

    /// Discord's word on the command `nonce`: answered, when its row goes,
    /// or failed with `failure`, or neither in time when `settled`.
    pub(super) fn command_answered(&mut self, nonce: &str, failure: Option<String>, settled: bool) {
        let Some(sent) = self.sent_command(nonce) else {
            return;
        };
        match failure {
            Some(reason) => sent.failed = Some(reason),
            None if settled => {
                sent.failed = Some(
                    "Discord didn't confirm this command was sent. Check for the app's answer before sending it again."
                        .into(),
                );
            }
            None => self.state.slash.sent.retain(|sent| sent.run.nonce != nonce),
        }
        self.show_sent_commands();
    }

    fn sent_command(&mut self, nonce: &str) -> Option<&mut SentCommand> {
        self.state
            .slash
            .sent
            .iter_mut()
            .find(|sent| sent.run.nonce == nonce)
    }

    /// Puts the open room's sent commands under its messages, and lets go
    /// of those whose answer is among them.
    pub(super) fn show_sent_commands(&mut self) {
        let Some(room) = self.state.selected.as_deref() else {
            return;
        };
        let messages = &self.state.messages;
        let answered = |id: &String| {
            messages
                .iter()
                .any(|message| message.interaction.as_ref() == Some(id))
        };
        self.state.slash.sent.retain(|sent| {
            sent.run.room != room || !sent.interaction.as_ref().is_some_and(answered)
        });
        let rows: Vec<Arc<ChatMessage>> = self
            .state
            .slash
            .sent
            .iter()
            .filter(|sent| sent.run.room == room)
            .map(|sent| {
                let item = format!("{SENT_COMMAND}{}", sent.run.nonce);
                Arc::new(ChatMessage {
                    id: item.clone(),
                    item,
                    application_id: Some(sent.run.application.clone()),
                    author: sent.app_name.clone(),
                    avatar: sent.app_icon.clone(),
                    bot: true,
                    body: sent
                        .failed
                        .clone()
                        .unwrap_or_else(|| "Sending command…".into()),
                    delivery: if sent.failed.is_some() {
                        chat::Delivery::Failed
                    } else {
                        chat::Delivery::Sent
                    },
                    ..Default::default()
                })
            })
            .collect();
        let shown = messages
            .iter()
            .any(|message| message.item.starts_with(SENT_COMMAND));
        if !shown && rows.is_empty() {
            return;
        }
        let old = self.state.messages.clone();
        let new = with_rows(&old, &rows);
        // With blocked messages hidden, the full list takes the rows too,
        // and stays the one HideBlocked brings back.
        if let Some((all, hidden)) = self.with_blocked.as_mut()
            && Arc::ptr_eq(hidden, &old)
        {
            *all = with_rows(all, &rows);
            *hidden = new.clone();
        }
        self.state.messages = new;
    }
}

/// `messages` with the command rows `rows` in place of those it had.
fn with_rows(messages: &[Arc<ChatMessage>], rows: &[Arc<ChatMessage>]) -> TimelineArc {
    Arc::new(
        messages
            .iter()
            .filter(|message| !message.item.starts_with(SENT_COMMAND))
            .chain(rows)
            .cloned()
            .collect(),
    )
}

/// Wraps a command's options in its subcommand and group, as
/// `/interactions` takes them: `[{type: 1, name: "set", options: [...]}]`.
fn nest(path: &[String], options: Vec<Value>) -> Value {
    let mut options = Value::Array(options);
    for (depth, name) in path.iter().enumerate().rev() {
        let kind = if depth + 1 == path.len() {
            SUB_COMMAND
        } else {
            SUB_COMMAND_GROUP
        };
        options = json!([{"type": kind, "name": name, "options": options}]);
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subcommands_nest_in_their_group() {
        assert_eq!(
            nest(
                &["a".into(), "b".into()],
                vec![json!({"type": 3, "name": "x", "value": "y"})]
            ),
            json!([{"type": 2, "name": "a", "options": [
                {"type": 1, "name": "b", "options": [{"type": 3, "name": "x", "value": "y"}]}
            ]}])
        );
        assert_eq!(nest(&[], vec![]), json!([]));
    }
}
