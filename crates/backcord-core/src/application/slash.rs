//! The `/` picker in the composer and the app command being written there:
//! which commands fit the channel, the options as the person fills them, and
//! the checks Discord leaves to the client before a command goes. See
//! docs/discord/messages.md, "Apps' commands".
//!
//! A command is written one option at a time, each channel keeping its own;
//! the optional ones wait behind "+N more". The composer's text is the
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

/// How many channels keep a command half written: past it, the one started
/// longest ago goes.
const WRITTEN_KEPT: usize = 16;

/// How many uses made here are kept, the newest.
const USES_KEPT: usize = 200;

/// How many messages' commands keep what they were used with.
const USED_KEPT: usize = 30;

/// What a command was used with, each option's name and value, or why it
/// didn't come; none while it's on its way.
type UsedOptions = Option<Result<Vec<(String, String)>, String>>;

/// How many people, roles or channels an option offers at once.
const OPTION_SUGGESTIONS: usize = 10;

/// The picker and the command being written in a channel's composer.
#[derive(Default)]
pub struct Slash {
    /// What each room's composer has after its `/`: the open one's and the
    /// one beside have a picker of their own.
    pickers: HashMap<String, Picker>,
    /// The commands being written, one a channel, the newest last: each waits
    /// in its own as another is opened.
    commands: Vec<CommandDraft>,
    /// How many commands were started, which numbers each.
    started: u64,
    /// Commands sent, until their answers come.
    sent: Vec<SentCommand>,
    /// The commands this account used, which come first in the picker.
    pub(super) used: CommandsUsed,
    /// What messages' commands were used with, by item, the newest last.
    used_with: Vec<(String, UsedOptions)>,
    /// Messages that waited behind a command, by room, while another is
    /// written in the draft: each comes back once that's empty.
    behind: HashMap<String, String>,
}

/// A room's draft starts with `/`.
enum Picker {
    /// The picker follows what's after the `/`. Closed with Escape, it stays
    /// so until the draft no longer starts with one.
    Open { query: String, dismissed: bool },
    /// A built-in command was picked: the composer's text stays its while it
    /// starts with the command's name, an app's of the same name
    /// notwithstanding.
    BuiltIn(BuiltIn),
}

impl Slash {
    fn written(&self, room: &str) -> Option<&CommandDraft> {
        self.commands.iter().find(|command| command.room == room)
    }

    fn written_mut(&mut self, room: &str) -> Option<&mut CommandDraft> {
        self.commands
            .iter_mut()
            .find(|command| command.room == room)
    }

    fn take_written(&mut self, room: &str) -> Option<CommandDraft> {
        let at = self.commands.iter().position(|one| one.room == room)?;
        Some(self.commands.remove(at))
    }
}

/// The list's sections that aren't an app's, which is its id.
pub const FREQUENT_SECTION: &str = "frequent";
pub const BUILT_IN_SECTION: &str = "built-in";
pub const SAVED_SECTION: &str = "saved";

/// The most characters of a saved reply its row reads.
const SAVED_SHOWN: usize = 120;

/// A command the picker offers.
enum Offered {
    App(SlashCommand),
    BuiltIn(BuiltIn),
    /// A saved reply, by its name and its text (`crate::saved_replies`).
    Saved(String, String),
}

/// The app commands this account used, as Discord's `FrecencyUserSettings`
/// counts them, with those used here added: the picker lists the most used
/// lately first, as Discord's "Frequently Used".
#[derive(Default)]
pub(super) struct CommandsUsed {
    /// By command id, as Discord's clients counted them (each command's
    /// keys, for its subcommands and servers, together), with the uses made
    /// here added.
    uses: std::collections::HashMap<String, crate::chat::PlaceUses>,
    /// The uses made here, at most [`USES_KEPT`], added again to each count
    /// that comes: Discord isn't told them. The window keeps them by account.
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
        let over = self.pending.len().saturating_sub(USES_KEPT);
        self.pending.drain(..over);
        super::place_search::track(&mut self.uses, id, now);
    }

    /// The uses made here, the oldest first, for the window to keep.
    pub(super) fn here(&self) -> &[(String, u64)] {
        &self.pending
    }

    /// Takes Discord's counts in place of the old, with the uses made here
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
    /// The option the composer writes, or, past the last, the "+N more"
    /// where the ones it may still take are looked for.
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
    /// The list over the composer, the focused option's suggestions or the
    /// options to add, was closed with Escape.
    choices_dismissed: bool,
    /// What the composer holds while this is written: the focused option's
    /// text, or what's typed to find one to add. It's never the room's
    /// draft, which is a message's: shown beside, or taken by a thread's
    /// form, an option's text went out for all to read.
    typed: String,
}

impl CommandDraft {
    /// What the composer holds.
    pub(super) fn typed(&self) -> &str {
        &self.typed
    }

    /// Its app's name, and its icon's address.
    pub fn app(&self) -> (&str, Option<&str>) {
        (&self.app_name, self.app_icon.as_deref())
    }

    /// The room it's written in.
    pub fn room(&self) -> &str {
        &self.room
    }

    /// Which command it is and where it's written: its room, its app and its
    /// name, so a file dialog's answer finds the command it was opened for.
    pub fn id(&self) -> String {
        format!("{} {} {}", self.room, self.application, self.name)
    }

    /// Whether option `index` shows: a required one always, another once it
    /// was added or holds something.
    pub fn shows(&self, index: usize) -> bool {
        self.options
            .get(index)
            .is_some_and(|option| option.required || option.added || !option.is_empty())
    }

    /// How many options wait behind "+N more".
    pub fn more(&self) -> usize {
        (0..self.options.len())
            .filter(|index| !self.shows(*index))
            .count()
    }

    /// The composer looks for an option to add, rather than write one.
    pub fn on_more(&self) -> bool {
        self.focused >= self.options.len() && self.more() > 0
    }

    /// Where Tab stops, in order: the options shown, then "+N more".
    pub fn stops(&self) -> Vec<usize> {
        let more = (self.more() > 0).then_some(self.options.len());
        (0..self.options.len())
            .filter(|index| self.shows(*index))
            .chain(more)
            .collect()
    }

    /// Where the composer goes on: the first required option still empty,
    /// else "+N more", else where it is.
    fn next_stop(&self) -> usize {
        self.options
            .iter()
            .position(|option| option.required && option.is_empty())
            .or_else(|| (self.more() > 0).then_some(self.options.len()))
            .unwrap_or(self.focused)
    }

    /// The options behind "+N more" whose name has `typed` in it.
    fn to_add(&self, typed: &str) -> Vec<usize> {
        let typed = typed.trim().to_lowercase();
        (0..self.options.len())
            .filter(|index| !self.shows(*index))
            .filter(|index| self.options[*index].name.to_lowercase().contains(&typed))
            .collect()
    }

    /// `body` as a command written out, `option: value other: value`: each
    /// option named with its value. None when it doesn't start with one.
    fn written_out(&self, body: &str) -> Option<Vec<(usize, String)>> {
        let body = body.trim();
        let mut starts: Vec<(usize, usize)> = Vec::new();
        let mut word = true;
        for (at, letter) in body.char_indices() {
            let named = self.options.iter().position(|option| {
                word && body[at..]
                    .strip_prefix(option.name.as_str())
                    .is_some_and(|rest| rest.starts_with(':'))
            });
            if let Some(index) = named
                && !starts.iter().any(|(_, known)| *known == index)
            {
                starts.push((at, index));
            }
            word = letter.is_whitespace();
        }
        if starts.first().is_none_or(|(at, _)| *at != 0) {
            return None;
        }
        let parts = starts.iter().enumerate().map(|(place, (at, index))| {
            let end = starts.get(place + 1).map_or(body.len(), |(next, _)| *next);
            let from = at + self.options[*index].name.len() + 1;
            (*index, body[from..end].trim().to_owned())
        });
        Some(parts.collect())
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
    /// An optional one the person added.
    added: bool,
    /// For a channel option with `channel_types`, the channels of those
    /// types, by id, as the command was picked; none for any channel.
    channels: Option<HashSet<String>>,
}

impl OptionDraft {
    /// Nothing was entered for it.
    fn is_empty(&self) -> bool {
        self.file.is_none() && self.text.trim().is_empty()
    }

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
    /// One of the person's saved replies, listed last.
    pub saved: bool,
    /// The section it's under, with nothing typed: [`FREQUENT_SECTION`], its app's
    /// id, [`BUILT_IN_SECTION`] or [`SAVED_SECTION`]; empty where the list
    /// has none.
    pub section: String,
    /// Its required options' names, and how many more it takes.
    pub required: Vec<String>,
    pub optional: usize,
}

impl CommandRow {
    /// A value of an option, or an option to add.
    fn value(name: String, description: String, icon: Option<String>) -> Self {
        Self {
            app: String::new(),
            icon,
            name,
            description,
            built_in: false,
            saved: false,
            section: String::new(),
            required: Vec::new(),
            optional: 0,
        }
    }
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
        self.command_draft_in(self.selected.as_deref()?)
    }

    /// The command being written in the composer of `room`, the open one or
    /// the one beside.
    pub fn command_draft_in(&self, room: &str) -> Option<&CommandDraft> {
        self.slash.written(room)
    }

    /// The command being written, in whichever room, shown or not, whose
    /// [`CommandDraft::id`] is `id`.
    pub fn command_with_id(&self, id: &str) -> Option<&CommandDraft> {
        let mut commands = self.slash.commands.iter();
        commands.find(|command| command.id() == id)
    }

    /// What the command the message `item` answers was used with, once asked
    /// ([`Action::AskUsedOptions`]): each option's name and value, or why
    /// they didn't come; the inner one is none while they're on their way.
    pub fn used_options(&self, item: &str) -> Option<&UsedOptions> {
        let mut used = self.slash.used_with.iter();
        used.find(|(at, _)| at == item).map(|(_, options)| options)
    }

    /// The command being written, in whichever room, if it's still the one
    /// numbered `serial`.
    pub fn command_started(&self, serial: u64) -> Option<&CommandDraft> {
        let mut commands = self.slash.commands.iter();
        commands.find(|command| command.serial == serial)
    }

    /// The `/` picker is open over the selected room's composer, with what
    /// follows the `/`.
    pub fn slash_query(&self) -> Option<&str> {
        self.slash_query_in(self.selected.as_deref()?)
    }

    /// [`Self::slash_query`] over the composer of `room`.
    pub fn slash_query_in(&self, room: &str) -> Option<&str> {
        match self.slash.pickers.get(room) {
            Some(Picker::Open {
                query,
                dismissed: false,
            }) if self.draft_in(room).starts_with('/') => Some(query),
            _ => None,
        }
    }

    /// The app answered that nothing fits what the focused option holds,
    /// where the app suggests its values: the list says so.
    pub fn no_options_match(&self) -> bool {
        let room = self.selected.as_deref();
        room.is_some_and(|room| self.no_options_match_in(room))
    }

    /// [`Self::no_options_match`] for the command written in `room`.
    pub fn no_options_match_in(&self, room: &str) -> bool {
        let Some(command) = self.command_draft_in(room) else {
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

    /// The values the focused option of the command written in `room` may
    /// take, matching what was typed.
    fn option_suggestions(&self, room: &str) -> Vec<Suggestion> {
        let Some(command) = self.command_draft_in(room) else {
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
                let known = self.mention_candidates_in(room);
                let candidates: Vec<&Candidate> = known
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

    /// [`Self::option_value`], as it goes to the app: text written in
    /// an option names people, roles, channels and emoji in Discord's form,
    /// as a message's does. A choice goes as the app gave it.
    fn option_sent(
        &self,
        room: &str,
        option: &OptionDraft,
        known: &OnceCell<Vec<Candidate>>,
    ) -> Result<Option<Value>, String> {
        let value = self.option_value(room, option, known)?;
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
                    let known = known.get_or_init(|| self.mention_candidates_in(room));
                    mention::wire(&typed, known)
                } else {
                    typed
                };
                Value::String(crate::emoji::unicode(&named))
            }
            value => value,
        }))
    }

    /// The option's value as `/interactions` takes it, none when it's
    /// empty, or why it can't be sent. The wording is BACKCORD's: Discord's
    /// own is not documented. The people, roles and channels a mention in
    /// `room` would offer are worked out at most once into `known`.
    fn option_value(
        &self,
        room: &str,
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
                    .get_or_init(|| self.mention_candidates_in(room))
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
            .map(
                |option| match self.option_value(&command.room, option, &known) {
                    Err(error) => Some(error),
                    Ok(None) if option.required && command.tried => Some("Required".into()),
                    Ok(_) => None,
                },
            )
            .collect()
    }
}

/// How close a command's name is to what's typed, the closest lowest: one
/// listed for its app's name is last.
fn closeness(query: &str, name: &str) -> u8 {
    #[cfg(feature = "discord")]
    {
        commands::command_fit(&query.trim().to_lowercase(), name).unwrap_or(u8::MAX)
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = (query, name);
        0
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
        let room = self.state.selected.as_deref();
        room.map_or_else(String::new, |room| self.command_heading_in(room, rows))
    }

    /// [`Self::command_heading`] over the composer of `room`.
    pub fn command_heading_in(&self, room: &str, rows: &[CommandRow]) -> String {
        let state = &self.state;
        if let Some(command) = state.command_draft_in(room) {
            if command.on_more() {
                return "OPTIONS".into();
            }
            return command
                .options
                .get(command.focused)
                .map(|option| option.name.to_uppercase())
                .unwrap_or_default();
        }
        if state.slash_query_in(room).is_none() {
            return String::new();
        }
        if state.app_commands.loading(room) {
            return "Loading commands…".into();
        }
        if let Some(error) = state.app_commands.error(room) {
            return error.to_owned();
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
        let room = self.state.selected.as_deref();
        room.map_or_else(Vec::new, |room| self.command_rows_in(room))
    }

    /// [`Self::command_rows`] over the composer of `room`.
    pub fn command_rows_in(&self, room: &str) -> Vec<CommandRow> {
        let state = &self.state;
        if let Some(command) = state.command_draft_in(room) {
            if command.on_more() {
                if command.choices_dismissed {
                    return vec![];
                }
                return command
                    .to_add(command.typed())
                    .into_iter()
                    .map(|index| &command.options[index])
                    .map(|option| {
                        CommandRow::value(option.name.clone(), option.description.clone(), None)
                    })
                    .collect();
            }
            return state
                .option_suggestions(room)
                .into_iter()
                .map(|found| CommandRow::value(found.name, found.detail, found.picture))
                .collect();
        }
        let Some(query) = state.slash_query_in(room) else {
            return vec![];
        };
        self.offered(room, query)
            .into_iter()
            .map(|(section, offered)| match offered {
                Offered::App(command) => CommandRow {
                    app: command.app_name,
                    icon: command.app_icon,
                    name: command.name,
                    description: command.description,
                    built_in: false,
                    saved: false,
                    section,
                    required: command.required,
                    optional: command.optional,
                },
                Offered::BuiltIn(command) => CommandRow {
                    built_in: true,
                    section,
                    ..CommandRow::value(
                        command.name().to_owned(),
                        command.description().to_owned(),
                        None,
                    )
                },
                Offered::Saved(name, text) => CommandRow {
                    saved: true,
                    section,
                    ..CommandRow::value(name, text.chars().take(SAVED_SHOWN).collect(), None)
                },
            })
            .collect()
    }

    /// What the picker lists for `query`, each with its section: with
    /// nothing typed, those used most lately, then each app's and Discord's
    /// built-in ones, the used ones in their app's section too; otherwise
    /// all in one, the closest first, a built-in one after an app's as close.
    /// Saved replies come last, with their blanks on.
    fn offered(&self, room: &str, query: &str) -> Vec<(String, Offered)> {
        let commands = self.slash_commands_in_order(room, query);
        let built_in = self.built_ins_fitting(room, query);
        let saved = self.saved_fitting(room, query);
        if !query.trim().is_empty() {
            let mut found: Vec<(u8, Offered)> = commands
                .into_iter()
                .map(|command| (closeness(query, &command.name), Offered::App(command)))
                .chain(
                    built_in
                        .into_iter()
                        .map(|one| (closeness(query, one.name()), Offered::BuiltIn(one))),
                )
                .chain(
                    saved
                        .into_iter()
                        .map(|(name, text)| (closeness(query, &name), Offered::Saved(name, text))),
                )
                .collect();
            found.sort_by_key(|(fit, _)| *fit);
            return found
                .into_iter()
                .map(|(_, offered)| (String::new(), offered))
                .collect();
        }
        let mut list: Vec<(String, Offered)> = Vec::new();
        for id in self.state.slash.used.frequent(crate::clock::now_ms()) {
            for command in commands.iter().filter(|command| command.command == id) {
                if list.len() < FREQUENT_COMMANDS {
                    list.push((FREQUENT_SECTION.into(), Offered::App(command.clone())));
                }
            }
        }
        // An app's together, in the order the index first names each.
        let mut apps: Vec<(String, Vec<SlashCommand>)> = Vec::new();
        for command in commands {
            match apps.iter_mut().find(|(app, _)| *app == command.app) {
                Some((_, of_app)) => of_app.push(command),
                None => apps.push((command.app.clone(), vec![command])),
            }
        }
        for (app, of_app) in apps {
            list.extend(
                of_app
                    .into_iter()
                    .map(|command| (app.clone(), Offered::App(command))),
            );
        }
        list.extend(
            built_in
                .into_iter()
                .map(|command| (BUILT_IN_SECTION.into(), Offered::BuiltIn(command))),
        );
        list.extend(
            saved
                .into_iter()
                .map(|(name, text)| (SAVED_SECTION.into(), Offered::Saved(name, text))),
        );
        list
    }

    /// The saved replies whose name fits `query`, in the person's order,
    /// while their blanks are on; not one called as a built-in command
    /// `room` offers, which goes first.
    fn saved_fitting(&self, room: &str, query: &str) -> Vec<(String, String)> {
        let mut saved = crate::compose_plus::with(|config| {
            if config.blanks {
                config.commands.clone()
            } else {
                Vec::new()
            }
        });
        if !saved.is_empty() {
            let built_in = self.built_ins_in(room);
            saved.retain(|(name, _)| {
                closeness(query, name) < u8::MAX
                    && built_in.iter().all(|command| command.name() != name)
            });
        }
        saved
    }

    /// The uses of commands made here, by command id and time, the oldest
    /// first: the window keeps them by account.
    pub fn commands_used_here(&self) -> &[(String, u64)] {
        self.state.slash.used.here()
    }

    /// Takes back the uses [`Self::commands_used_here`] gave earlier.
    pub fn restore_commands_used(&mut self, uses: &[(String, u64)]) {
        for (id, at) in uses {
            self.state.slash.used.used(id, *at);
        }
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

    /// The draft of `room`, the open one or the one beside, changed: opens or
    /// follows its `/` picker, or, with a command being written there,
    /// changes its focused option. Gives back `None` when the draft is the
    /// composer's ordinary text.
    pub(super) fn slash_draft(&mut self, room: &str, body: &str) -> Option<Vec<Effect>> {
        if self.writes_command_in(room) {
            return Some(self.edit_option(room, body));
        }
        // A built-in command picked keeps its text, the picker closed,
        // while it starts with its name.
        if let Some(Picker::BuiltIn(command)) = self.state.slash.pickers.get(room)
            && crate::built_in::starts(body, *command)
        {
            return None;
        }
        let writing = Network::of(room) == Network::Discord && !self.state.preview;
        let query = body.strip_prefix('/').filter(|_| writing);
        let Some(query) = query else {
            self.state.slash.pickers.remove(room);
            return None;
        };
        if query.contains(char::is_whitespace) && !self.state.app_commands.loading(room) {
            // A command's whole name and a space picks it, as in Discord's
            // client, the rest going to its first option; a name a
            // subcommand's starts keeps the picker; anything else is text.
            if let Some((picked, rest)) = self.named_command(room, query) {
                let mut effects = self.write_command(room, picked);
                // A whole command pasted fills each option it names; other
                // text goes to the first.
                let command = self.state.command_draft_in(room);
                let takes_text = command.is_some_and(|command| !command.options.is_empty());
                if let Some(parts) = command.and_then(|command| command.written_out(&rest)) {
                    effects.extend(self.fill_options(room, parts));
                } else if takes_text && !rest.is_empty() {
                    if command.is_some_and(|command| command.focused != 0) {
                        effects.extend(self.focus_option(room, 0));
                    }
                    effects.extend(self.write_in(room, rest));
                }
                return Some(effects);
            }
            // A built-in command's whole name and a space, where no app's
            // has it, is text that Enter makes the built-in's message.
            if crate::built_in::asked(body)
                .is_some_and(|(command, _)| self.built_ins_in(room).contains(&command))
            {
                self.state.slash.pickers.remove(room);
                return None;
            }
            // A word for each of a command's, as Discord's fuzzy search
            // takes `/r a` for `/role add`, keeps the picker too; and so
            // does text put whole in a composer, until its commands come to
            // tell whether it's one. A Custom Command's is the person's own.
            let unknown =
                self.may_be_command(room, query) && crate::compose_plus::command(body).is_none();
            if !unknown && self.slash_commands(room, query).is_empty() {
                self.state.slash.pickers.remove(room);
                return None;
            }
        }
        Some(self.follow_slash(room, query))
    }

    /// Whether `query`, after its `/`, may start with a command's name, the
    /// commands of `room` not being here to tell and still to be asked for.
    /// No command's name is empty or has a `/`, as a path does.
    fn may_be_command(&self, room: &str, query: &str) -> bool {
        let word = query.split(char::is_whitespace).next().unwrap_or_default();
        !word.is_empty()
            && !word.contains('/')
            && self.state.discord_online
            && self.state.app_commands.unknown(room)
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

    /// A command is being written in `room`: opened as itself, its composer
    /// holds the focused option's text, the draft waiting behind it.
    pub(super) fn writes_command_in(&self, room: &str) -> bool {
        self.state.slash.written(room).is_some()
    }

    /// A message's text comes back to `room`'s composer: a command being
    /// written there goes, and the picker closes. As an option's text, the
    /// message was lost at the next Tab, or went to the app.
    pub(super) fn leave_command(&mut self, room: &str) {
        self.state.slash.take_written(room);
        self.state.slash.pickers.remove(room);
    }

    /// The draft of `room`, the open one or the one beside, came back with
    /// it, or from the disk: one starting with `/` is read as if typed now,
    /// its commands asked for. Left as text, Enter posted a command written
    /// while they loaded. A picker closed there with Escape stays so.
    pub(super) fn slash_again(&mut self, room: &str) -> Vec<Effect> {
        let draft = self.state.draft_in(room).to_owned();
        if self.state.preview
            || !draft.starts_with('/')
            || self.slash_dismissed_in(room)
            || self.writes_command_in(room)
        {
            return vec![];
        }
        let mut effects: Vec<Effect> = self.ask_commands_in(room).into_iter().collect();
        effects.extend(self.slash_draft(room, &draft).unwrap_or_default());
        effects
    }

    /// The `/` picker is open in `room`.
    pub(super) fn slash_open_in(&self, room: &str) -> bool {
        let picker = self.state.slash.pickers.get(room);
        matches!(picker, Some(Picker::Open { .. }))
    }

    /// The `/` picker of `room` was closed with Escape.
    fn slash_dismissed_in(&self, room: &str) -> bool {
        let picker = self.state.slash.pickers.get(room);
        matches!(
            picker,
            Some(Picker::Open {
                dismissed: true,
                ..
            })
        )
    }

    /// The draft of `room` is `/` and `query` after it: its picker follows
    /// it, and the room's commands are asked for unless they're kept or on
    /// their way.
    fn follow_slash(&mut self, room: &str, query: &str) -> Vec<Effect> {
        let picker = Picker::Open {
            query: query.to_owned(),
            dismissed: self.slash_dismissed_in(room),
        };
        // One whose draft went, sent or deleted, is no use any more.
        let state = &mut self.state;
        let drafts = &state.drafts;
        let pickers = &mut state.slash.pickers;
        pickers.retain(|at, _| drafts.get(at).is_some_and(|draft| draft.starts_with('/')));
        pickers.insert(room.to_owned(), picker);
        let mut effects: Vec<Effect> = self.ask_commands_in(room).into_iter().collect();
        // The commands used come first, as Discord's settings count them.
        if self.state.discord_linked && self.state.slash.used.ask() {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::CommandsUsed,
            )));
        }
        effects
    }

    /// [`Action::AskUsedOptions`]: asked of Discord once, and again after it
    /// failed.
    pub(super) fn ask_used_options(&mut self, item: String) -> Vec<Effect> {
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        if self.state.preview || matches!(self.state.used_options(&item), Some(None | Some(Ok(_))))
        {
            return vec![];
        }
        let used = &mut self.state.slash.used_with;
        used.retain(|(at, _)| *at != item);
        if used.len() >= USED_KEPT {
            used.remove(0);
        }
        used.push((item.clone(), None));
        vec![Effect::Backend(Command::UsedOptions { room, item })]
    }

    /// [`Event::UsedOptions`]: roles and channels show by name, as a message
    /// shows them.
    pub(super) fn used_options_came(
        &mut self,
        item: String,
        result: Result<Vec<(String, String)>, String>,
    ) {
        let result = result.map(|mut options| {
            if options.iter().any(|(_, value)| value.starts_with('<')) {
                let known = self.state.mention_candidates();
                for (_, value) in &mut options {
                    if let Some(one) = known.iter().find(|one| one.mention == *value) {
                        *value = format!("{}{}", one.sigil(), one.name);
                    }
                }
            }
            options
        });
        let mut used = self.state.slash.used_with.iter_mut();
        if let Some((_, options)) = used.find(|(at, _)| *at == item) {
            *options = Some(result);
        }
    }

    /// [`Action::SlashQuery`]: as typing `/` and `query` in an empty
    /// composer would. A command being written goes first, or they'd be its
    /// option's text.
    pub(super) fn slash_query_action(&mut self, query: String) -> Vec<Effect> {
        self.make_way();
        self.set_draft(format!("/{query}"))
    }

    /// A bot's text command, as "!warn", in place of the command being
    /// written.
    pub(super) fn write_bot_command(&mut self, command: String) -> Vec<Effect> {
        self.make_way();
        self.set_draft(command)
    }

    /// The command being written in the open room goes for another. A
    /// message waiting behind it goes on waiting ([`Self::settle_behind`]).
    fn make_way(&mut self) {
        let Some(room) = self.state.selected.clone() else {
            return;
        };
        let written = self.writes_command_in(&room);
        self.leave_command(&room);
        if !written {
            return;
        }
        let message = self.state.drafts.remove(&room).unwrap_or_default();
        if message.trim().is_empty() {
            return;
        }
        let behind = self.state.slash.behind.entry(room).or_default();
        if !behind.is_empty() {
            behind.push('\n');
        }
        behind.push_str(&message);
    }

    /// The messages waiting behind another command's draft: each is its
    /// room's draft again once that one was sent, picked or deleted, and is
    /// kept on disk before it meanwhile. Runs after every action and event:
    /// with none, it's one look.
    pub(super) fn settle_behind(&mut self, effects: &mut Vec<Effect>) {
        if self.state.slash.behind.is_empty() {
            return;
        }
        for effect in effects.iter_mut() {
            if let Effect::Backend(Command::SaveDraft { room, body }) = effect
                && let Some(message) = self.state.slash.behind.get(room.as_str())
                && !body.is_empty()
                && !body.starts_with(message.as_str())
            {
                *body = format!("{message}\n{body}");
            }
        }
        let state = &mut self.state;
        let drafts = &mut state.drafts;
        state.slash.behind.retain(|room, message| {
            if drafts.get(room).is_some_and(|draft| !draft.is_empty()) {
                return true;
            }
            let body = std::mem::take(message);
            drafts.insert(room.clone(), body.clone());
            effects.push(Effect::Backend(Command::SaveDraft {
                room: room.clone(),
                body,
            }));
            false
        });
    }

    /// [`Event::AutocompleteChoices`]: the app's suggestions for the focused
    /// option, if they answer the newest keystroke.
    pub(super) fn slash_autocomplete(&mut self, nonce: &str, choices: &Value) -> Vec<Effect> {
        let asked = |command: &&mut CommandDraft| {
            let nonce_of = command.autocomplete.as_ref();
            nonce_of.is_some_and(|(asked, ..)| asked == nonce)
        };
        let Some(command) = self.state.slash.commands.iter_mut().find(asked) else {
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
    pub(super) fn pick_command(&mut self, room: &str, index: usize) -> Vec<Effect> {
        if let Some(command) = self.state.command_draft_in(room) {
            if command.on_more() {
                let add = command.to_add(command.typed());
                return match add.get(index) {
                    Some(option) => self.focus_option(room, *option),
                    None => vec![],
                };
            }
            let mut suggestions = self.state.option_suggestions(room).into_iter();
            let Some(suggestion) = suggestions.nth(index) else {
                return vec![];
            };
            let Some(command) = self.state.slash.written_mut(room) else {
                return vec![];
            };
            let focused = command.focused;
            let Some(option) = command.options.get_mut(focused) else {
                return vec![];
            };
            option.text.clone_from(&suggestion.name);
            option.chosen = Some((suggestion.name, suggestion.value));
            command.forget_answers(focused);
            let next = command.next_stop();
            return self.focus_option(room, next);
        }
        let Some(query) = self.state.slash_query_in(room).map(str::to_owned) else {
            return vec![];
        };
        match self.offered(room, &query).into_iter().nth(index) {
            Some((_, Offered::App(command))) => self.write_command(room, command),
            // A built-in command: its name and a space go in the composer,
            // its text from then on.
            Some((_, Offered::BuiltIn(command))) => {
                let pickers = &mut self.state.slash.pickers;
                pickers.insert(room.to_owned(), Picker::BuiltIn(command));
                self.state
                    .drafts
                    .insert(room.to_owned(), format!("/{} ", command.name()));
                vec![]
            }
            // A saved reply: its text goes in the composer, or its name,
            // for what goes in `{text}` to be written after it.
            Some((_, Offered::Saved(name, text))) => {
                let filled = self.saved_reply(room, &format!("/{name}"));
                let written = match filled {
                    Some(filled) => filled.text,
                    None if text.contains("{text}") => format!("/{name} "),
                    None => text,
                };
                self.state.slash.pickers.remove(room);
                self.state.drafts.insert(room.to_owned(), written);
                vec![]
            }
            None => vec![],
        }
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
        self.write_command(&room, picked)
    }

    /// Starts writing `picked` in `room`'s composer, its options as pills.
    fn write_command(&mut self, room: &str, picked: SlashCommand) -> Vec<Effect> {
        let Some((command, options)) = self.slash_command_spec(room, &picked) else {
            return vec![];
        };
        self.state.slash.started += 1;
        let mut draft = CommandDraft {
            serial: self.state.slash.started,
            room: room.to_owned(),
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
                    added: false,
                    channels: (kind(&spec) == CHANNEL)
                        .then(|| {
                            let types: Vec<u64> = list(&spec, "channel_types")
                                .iter()
                                .filter_map(Value::as_u64)
                                .collect();
                            self.select_channels(room, &types).map(|ids| {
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
            typed: String::new(),
        };
        draft.focused = draft.next_stop();
        // It takes the place of one written here; another room's waits
        // there. Past the most kept, the oldest goes.
        let replaces = self.writes_command_in(room);
        let commands = &mut self.state.slash.commands;
        commands.retain(|command| command.room != room);
        commands.push(draft);
        if commands.len() > WRITTEN_KEPT {
            commands.remove(0);
        }
        self.state.slash.pickers.remove(room);
        // The `/word` typed to find it is not a draft to keep; what waits
        // behind a command it replaces is, as what the App Launcher's was
        // chosen over.
        let query = self.state.draft_in(room).starts_with('/');
        if !replaces && query {
            self.state.drafts.insert(room.to_owned(), String::new());
        }
        let body = self.state.draft_in(room).to_owned();
        let mut effects = vec![
            Effect::Backend(Command::Typing {
                room: room.to_owned(),
                typing: false,
            }),
            Effect::Backend(Command::SaveDraft {
                room: room.to_owned(),
                body,
            }),
        ];
        effects.extend(self.ask_autocomplete(room));
        effects
    }

    /// [`Action::FocusCommandOption`]: the composer writes that option.
    pub(super) fn focus_option(&mut self, room: &str, index: usize) -> Vec<Effect> {
        let Some(command) = self.state.slash.written_mut(room) else {
            return vec![];
        };
        let count = command.options.len();
        if index >= count && command.more() == 0 {
            return vec![];
        }
        let text = command.options.get_mut(index).map(|option| {
            option.added = true;
            option.text.clone()
        });
        let text = text.unwrap_or_default();
        command.focused = index.min(count);
        command.autocomplete = None;
        command.suggested.clear();
        command.choices_dismissed = false;
        command.typed = text;
        self.ask_autocomplete(room)
    }

    /// Puts each value in its option, as a command pasted whole says them;
    /// the composer goes to a required one left out, else the last named. A
    /// file is still to be chosen.
    fn fill_options(&mut self, room: &str, parts: Vec<(usize, String)>) -> Vec<Effect> {
        let Some(command) = self.state.slash.written_mut(room) else {
            return vec![];
        };
        let mut last = 0;
        for (index, value) in parts {
            let Some(option) = command.options.get_mut(index) else {
                continue;
            };
            option.added = true;
            if option.kind != ATTACHMENT {
                option.text = value;
                option.chosen = None;
            }
            last = index;
        }
        command.answered.clear();
        let missing = command
            .options
            .iter()
            .position(|option| option.required && option.is_empty());
        self.focus_option(room, missing.unwrap_or(last))
    }

    /// Backspace in an empty option: a file chosen goes first, then an
    /// optional option, and the composer goes to the one before. None in the
    /// first, where the command's name comes back.
    fn step_back(&mut self, room: &str) -> Option<Vec<Effect>> {
        let command = self.state.slash.written_mut(room)?;
        let focused = command.focused;
        let mut removed = false;
        if let Some(option) = command.options.get_mut(focused) {
            if option.file.take().is_some() {
                return Some(vec![]);
            }
            if !option.required {
                option.added = false;
                option.text.clear();
                option.chosen = None;
                removed = true;
            }
        }
        if removed {
            command.forget_answers(focused);
        }
        let count = command.options.len();
        let before = (0..focused.min(count))
            .rev()
            .find(|index| command.shows(*index));
        let to = before.or_else(|| removed.then_some(count))?;
        Some(self.focus_option(room, to))
    }

    /// The composer's text changed with a command being written: it's the
    /// focused option's, and an option with autocomplete asks the app.
    fn edit_option(&mut self, room: &str, body: &str) -> Vec<Effect> {
        {
            let Some(command) = self.state.slash.written_mut(room) else {
                return vec![];
            };
            body.clone_into(&mut command.typed);
            let Some(option) = command.options.get_mut(command.focused) else {
                command.choices_dismissed = false;
                // An option's name and a colon adds it.
                return match command.written_out(body) {
                    Some(parts) => self.fill_options(room, parts),
                    None => vec![],
                };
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
        self.ask_autocomplete(room)
    }

    /// Asks the app what the focused option may take, for what it holds, as
    /// the option takes the composer and at each change after: nothing for
    /// one the app doesn't suggest for, nor for a value already chosen.
    fn ask_autocomplete(&mut self, room: &str) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        let Some(command) = self.state.slash.written_mut(room) else {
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
        let Some(command) = self.state.command_draft_in(room) else {
            return vec![];
        };
        // Autocomplete always gets the focused option as a string; the
        // others go as they would be sent, attachments left out.
        let known = OnceCell::new();
        let mut options = Vec::new();
        for (index, option) in command.options.iter().enumerate() {
            if index == command.focused {
                options.push(json!({
                    "type": option.kind, "name": option.name,
                    "value": option.text, "focused": true,
                }));
            } else if option.kind != ATTACHMENT
                && let Ok(Some(value)) = self.state.option_sent(room, option, &known)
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
        if let Some(command) = self.state.slash.written_mut(room) {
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
            || self.state.option_suggestions(room).len() >= OPTION_SUGGESTIONS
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
    pub(super) fn set_command_option(
        &mut self,
        room: &str,
        index: usize,
        value: String,
    ) -> Vec<Effect> {
        let Some(command) = self.state.slash.written_mut(room) else {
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
            command.typed = value;
        }
        vec![]
    }

    /// A file that took a while to be ready goes to option `index` of the
    /// command numbered `serial`, though another channel may be open by now.
    pub fn set_command_file(&mut self, serial: u64, index: usize, path: PathBuf) {
        let mut commands = self.state.slash.commands.iter_mut();
        if let Some(command) = commands.find(|command| command.serial == serial)
            && let Some(option) = command.options.get_mut(index)
            && option.kind == ATTACHMENT
        {
            option.file = Some(path);
        }
    }

    /// [`Action::CloseCommand`]: Escape closes the list above the composer,
    /// then stops writing the command, the room's draft showing again. The
    /// options to add list on their own, so closing them, and what was typed
    /// to find one, leaves the command to run. With `back`, as Backspace in an
    /// empty option, the option before takes the composer, and from the
    /// first the command's name goes back in it.
    pub(super) fn close_command(&mut self, room: &str, back: bool) -> Vec<Effect> {
        if !self.writes_command_in(room) {
            if self.state.slash_query_in(room).is_some()
                && let Some(Picker::Open { dismissed, .. }) = self.state.slash.pickers.get_mut(room)
            {
                *dismissed = true;
            }
            return vec![];
        }
        if back && let Some(effects) = self.step_back(room) {
            return effects;
        }
        let shows_choices =
            !self.state.option_suggestions(room).is_empty() || self.state.no_options_match_in(room);
        if !back
            && let Some(command) = self.state.slash.written_mut(room)
            && (shows_choices || (command.on_more() && !command.choices_dismissed))
        {
            command.choices_dismissed = true;
            if command.on_more() {
                command.typed.clear();
            }
            return vec![];
        }
        let Some(command) = self.state.slash.take_written(room) else {
            return vec![];
        };
        // A message put there meanwhile comes back instead.
        if back && self.state.draft_in(room).trim().is_empty() {
            let body = format!("/{}", command.name);
            self.state.drafts.insert(room.to_owned(), body);
            let picker = Picker::Open {
                query: command.name,
                dismissed: false,
            };
            self.state.slash.pickers.insert(room.to_owned(), picker);
        }
        vec![]
    }

    /// Enter with a command being written: it runs when every option can
    /// be sent and none required is missing; otherwise each pill says
    /// what's wrong, and the first wrong one takes the composer.
    pub(super) fn run_written_command(&mut self, room: &str) -> Vec<Effect> {
        let Some(command) = self.state.command_draft_in(room) else {
            return vec![];
        };
        // What's typed to find an option to add is none's value.
        if command.on_more() && !command.typed().trim().is_empty() {
            return vec![];
        }
        let known = OnceCell::new();
        let wrong = command.options.iter().position(|option| {
            match self.state.option_value(room, option, &known) {
                Err(_) => true,
                Ok(value) => value.is_none() && option.required,
            }
        });
        if let Some(wrong) = wrong {
            if let Some(command) = self.state.slash.written_mut(room) {
                command.tried = true;
            }
            return self.focus_option(room, wrong);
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
                match self.state.option_sent(room, option, &known) {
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
        let Some(command) = self.state.slash.take_written(room) else {
            return vec![];
        };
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

    /// Puts the sent commands of the open room, and of the one beside, under
    /// its messages, and lets go of those whose answer is among them.
    pub(super) fn show_sent_commands(&mut self) {
        for beside in [false, true] {
            if let Some(room) = self.state.composer_room(beside) {
                self.show_sent_in(&room, beside);
            }
        }
    }

    fn show_sent_in(&mut self, room: &str, beside: bool) {
        let old = match self.state.aside.as_ref().filter(|_| beside) {
            Some(aside) => aside.messages.clone(),
            None => self.state.messages.clone(),
        };
        let messages = &old;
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
        let new = with_rows(&old, &rows);
        // With blocked messages hidden, the full list takes the rows too,
        // and stays the one HideBlocked brings back.
        let whole = if beside {
            &mut self.aside_with_hidden
        } else {
            &mut self.with_blocked
        };
        if let Some((all, hidden)) = whole.as_mut()
            && Arc::ptr_eq(hidden, &old)
        {
            *all = with_rows(all, &rows);
            *hidden = new.clone();
        }
        match self.state.aside.as_mut().filter(|_| beside) {
            Some(aside) => aside.messages = new,
            None => self.state.messages = new,
        }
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
