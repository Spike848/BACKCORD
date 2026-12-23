//! Command Permissions, on an app of Integrations' Bots and Apps: which
//! roles, members and channels may use the app's commands, as Discord's
//! client sets them (`PUT /applications/{app}/guilds/{guild}/commands/
//! {command}/permissions`). The app's own entry, under its id, holds the
//! overrides for all of its commands; each command may hold its own. See
//! "Command Permissions" in docs/discord/server-settings.md.

use std::collections::HashMap;

use crate::chat::{AppCommand, AppCommands, CommandOverwrite, RoleMember, WebhooksAction};

use super::roles::RoleRules;

/// The most overrides one entry holds, as Discord's limit goes.
pub const COMMAND_OVERRIDE_LIMIT: usize = 100;

/// An overwrite's `type`.
pub const OVERWRITE_ROLE: u8 = 1;
pub const OVERWRITE_USER: u8 = 2;
pub const OVERWRITE_CHANNEL: u8 = 3;

/// What this account is, as far as Command Permissions goes.
#[derive(Clone, Debug, Default)]
pub struct CommandContext {
    pub server: String,
    pub rules: RoleRules,
    /// This account's id.
    pub me: String,
    /// The server's text and voice channels, by Discord id, with their
    /// names.
    pub channels: Vec<(String, String)>,
}

/// Why an entry can't be changed by this account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandLock {
    /// It can't use the app's commands itself.
    Application,
    /// It can't use this command.
    Command,
}

/// Why one override can't be denied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenyLock {
    /// A role at or above this account's highest.
    Role,
    /// This account itself.
    Yourself,
}

/// Why a save would lock this account out, in Discord's three messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelfDeny {
    /// This account's own permission was removed.
    RemoveSelf,
    /// A role's, or @everyone's, permission was removed.
    RemoveRole(String),
    /// A role, or @everyone, was denied.
    Deny(String),
}

/// Something done on Command Permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandInput {
    /// Asks Discord again for the commands it didn't send.
    Reload,
    Search(String),
    /// Opens an entry, by command id, or the app's own by its id.
    Open(String),
    /// Lets or refuses one override of the open entry, by id.
    Allow(String, bool),
    Remove(String),
    /// Add Roles or Members (false) or Add Channels (true).
    Add(bool),
    AddQuery(String),
    /// Ticks or unticks an id in the picker.
    Pick(String),
    AddDone,
    AddCancel,
    Save,
    /// Closes the open entry without saving.
    Close,
    /// Closes the warning that a save would lock this account out.
    Dismiss,
}

/// An id the picker offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerRow {
    pub id: String,
    pub name: String,
    pub kind: u8,
}

/// The picker: what was typed, who it found, and who's ticked.
#[derive(Clone, Debug, Default)]
pub struct Picker {
    pub channels: bool,
    pub query: String,
    /// Members found for the query, apart from roles.
    pub found: Vec<RoleMember>,
    pub chosen: Vec<PickerRow>,
}

/// The open entry, as its draft stands.
#[derive(Clone, Debug)]
pub struct CommandEdit {
    /// The command's id, or the application's.
    pub command: String,
    pub title: String,
    pub required: Option<u64>,
    pub draft: Vec<CommandOverwrite>,
    pub picker: Option<Picker>,
    pub refusal: Option<SelfDeny>,
}

/// An app's commands and permissions as the page shows them.
#[derive(Clone, Debug, Default)]
pub struct CommandPerms {
    /// The application's id.
    pub app: String,
    pub data: Option<AppCommands>,
    pub error: Option<String>,
    pub search: String,
    pub edit: Option<CommandEdit>,
    /// Discord is taking a save.
    pub busy: bool,
    /// Names of members picked or listed, by id.
    names: HashMap<String, RoleMember>,
}

impl CommandPerms {
    pub fn new(app: String) -> Self {
        Self {
            app,
            ..Self::default()
        }
    }

    /// The entry's overrides as Discord has them.
    pub fn saved(&self, entry: &str) -> &[CommandOverwrite] {
        self.data
            .iter()
            .flat_map(|data| &data.overwrites)
            .find(|(id, _)| id == entry)
            .map_or(&[], |(_, list)| list.as_slice())
    }

    /// Whether the open entry's draft differs from what's saved, in whatever
    /// order Discord lists the overrides.
    pub fn changed(&self, edit: &CommandEdit) -> bool {
        let saved = self.saved(&edit.command);
        saved.len() != edit.draft.len()
            || edit
                .draft
                .iter()
                .any(|overwrite| !saved.contains(overwrite))
    }

    /// The commands whose names hold the search.
    pub fn listed(&self) -> Vec<&AppCommand> {
        let query = self.search.trim().to_lowercase();
        self.data
            .iter()
            .flat_map(|data| &data.commands)
            .filter(|command| query.is_empty() || command.name.to_lowercase().contains(&query))
            .collect()
    }

    /// The command (or the app, by its id) a name goes with.
    fn title(&self, entry: &str, app_name: &str) -> Option<String> {
        if entry == self.app {
            return Some(app_name.to_owned());
        }
        let command = self
            .data
            .as_ref()?
            .commands
            .iter()
            .find(|c| c.id == entry)?;
        Some(command.name.clone())
    }

    /// Whether the entry has overrides to show as "Has Overrides".
    pub fn has_overrides(&self, entry: &str) -> bool {
        !self.saved(entry).is_empty()
    }

    /// A role's name, or @everyone's.
    pub fn role_name(&self, ctx: &CommandContext, id: &str) -> String {
        if id == ctx.server {
            return "@everyone".to_owned();
        }
        self.data
            .iter()
            .flat_map(|data| &data.roles)
            .find(|(known, ..)| known == id)
            .map_or_else(|| id.to_owned(), |(_, name, _)| name.clone())
    }

    /// A member as the page knows them.
    pub fn member(&self, id: &str) -> Option<&RoleMember> {
        self.names.get(id)
    }

    /// A channel's name, or "All Channels" for the one standing for all.
    pub fn channel_name(&self, ctx: &CommandContext, id: &str) -> Option<String> {
        if id == all_channels(&ctx.server) {
            return Some("All Channels".to_owned());
        }
        ctx.channels
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, name)| format!("#{name}"))
    }

    /// Takes in what Discord sent, keeping the open entry's draft.
    pub(in crate::application) fn loaded(&mut self, result: Result<AppCommands, String>) {
        self.busy = false;
        match result {
            Ok(data) => {
                for member in &data.members {
                    self.names.insert(member.id.clone(), member.clone());
                }
                self.data = Some(data);
                self.error = None;
                // A save went through: its entry closes.
                if self
                    .edit
                    .as_ref()
                    .is_some_and(|edit| edit.refusal.is_none() && !self.changed(edit))
                {
                    self.edit = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Takes in the members the picker found.
    pub(in crate::application) fn found(&mut self, query: &str, members: &[RoleMember]) -> bool {
        let Some(picker) = self
            .edit
            .as_mut()
            .and_then(|edit| edit.picker.as_mut())
            .filter(|picker| !picker.channels && picker.query == query)
        else {
            return false;
        };
        picker.found = members.to_vec();
        for member in members {
            self.names.insert(member.id.clone(), member.clone());
        }
        true
    }

    /// Why this account can't change an entry, if it can't.
    pub fn lock(&self, ctx: &CommandContext, entry: &str) -> Option<CommandLock> {
        if is_admin(ctx) {
            return None;
        }
        let app = self.saved(&self.app);
        let (command, required) = if entry == self.app {
            (&[][..], None)
        } else {
            let required = self
                .data
                .iter()
                .flat_map(|data| &data.commands)
                .find(|command| command.id == entry)
                .and_then(|command| command.required);
            (self.saved(entry), required)
        };
        let may = |own: &[CommandOverwrite], app: &[CommandOverwrite], required| {
            may_use(ctx, own, app, required)
        };
        if !may(&[], app, None) {
            return Some(CommandLock::Application);
        }
        (!may(command, app, required)).then_some(CommandLock::Command)
    }

    /// Why one override of the open entry can't be denied by this account.
    pub fn deny_lock(
        &self,
        ctx: &CommandContext,
        overwrite: &CommandOverwrite,
    ) -> Option<DenyLock> {
        if ctx.rules.owner {
            return None;
        }
        match overwrite.kind {
            OVERWRITE_USER if overwrite.id == ctx.me => Some(DenyLock::Yourself),
            OVERWRITE_ROLE => {
                let position = self
                    .data
                    .iter()
                    .flat_map(|data| &data.roles)
                    .find(|(id, ..)| *id == overwrite.id)
                    .map_or(0, |(.., position)| *position);
                (ctx.rules.top <= position).then_some(DenyLock::Role)
            }
            _ => None,
        }
    }

    /// What an input asks of Discord.
    pub(in crate::application) fn input(
        &mut self,
        input: CommandInput,
        ctx: &CommandContext,
        app_name: &str,
    ) -> Option<WebhooksAction> {
        if self.busy {
            return None;
        }
        match input {
            // Asked for by `Application::webhook_input`.
            CommandInput::Reload => {}
            CommandInput::Search(text) => self.search = text,
            CommandInput::Open(entry) => {
                if self.lock(ctx, &entry).is_some() {
                    return None;
                }
                let title = self.title(&entry, app_name)?;
                let required = self
                    .data
                    .iter()
                    .flat_map(|data| &data.commands)
                    .find(|command| command.id == entry)
                    .and_then(|command| command.required);
                self.error = None;
                self.edit = Some(CommandEdit {
                    draft: self.saved(&entry).to_vec(),
                    command: entry,
                    title,
                    required,
                    picker: None,
                    refusal: None,
                });
            }
            CommandInput::Allow(id, allowed) => {
                let denying = !allowed;
                let locked = self
                    .edit
                    .as_ref()
                    .and_then(|edit| edit.draft.iter().find(|overwrite| overwrite.id == id))
                    .is_some_and(|overwrite| denying && self.deny_lock(ctx, overwrite).is_some());
                if locked {
                    return None;
                }
                let edit = self.edit.as_mut()?;
                if let Some(overwrite) = edit.draft.iter_mut().find(|overwrite| overwrite.id == id)
                {
                    overwrite.allowed = allowed;
                }
            }
            CommandInput::Remove(id) => {
                let edit = self.edit.as_mut()?;
                edit.draft.retain(|overwrite| overwrite.id != id);
            }
            CommandInput::Add(channels) => {
                let edit = self.edit.as_mut()?;
                if edit.draft.len() >= COMMAND_OVERRIDE_LIMIT {
                    return None;
                }
                edit.picker = Some(Picker {
                    channels,
                    ..Picker::default()
                });
            }
            CommandInput::AddQuery(query) => {
                let picker = self.edit.as_mut()?.picker.as_mut()?;
                picker.query = query;
                if !picker.channels {
                    picker.found.clear();
                }
            }
            CommandInput::Pick(id) => {
                let candidates = self.candidates(ctx);
                let edit = self.edit.as_mut()?;
                let picker = edit.picker.as_mut()?;
                if let Some(at) = picker.chosen.iter().position(|known| known.id == id) {
                    picker.chosen.remove(at);
                } else if let Some(found) = candidates.into_iter().find(|known| known.id == id)
                    && edit.draft.len() + picker.chosen.len() < COMMAND_OVERRIDE_LIMIT
                {
                    picker.chosen.push(found);
                }
            }
            CommandInput::AddDone => {
                let edit = self.edit.as_mut()?;
                let picker = edit.picker.take()?;
                for chosen in picker.chosen {
                    if !edit.draft.iter().any(|overwrite| overwrite.id == chosen.id) {
                        edit.draft.push(CommandOverwrite {
                            id: chosen.id,
                            kind: chosen.kind,
                            allowed: true,
                        });
                    }
                }
            }
            CommandInput::AddCancel => {
                self.edit.as_mut()?.picker = None;
            }
            CommandInput::Save => {
                let edit = self.edit.as_ref()?;
                if !self.changed(edit) {
                    self.edit = None;
                    return None;
                }
                if let Some(why) = self.locks_out(ctx) {
                    self.edit.as_mut()?.refusal = Some(why);
                    return None;
                }
                let edit = self.edit.as_ref()?;
                self.busy = true;
                return Some(WebhooksAction::SaveCommandPermissions {
                    app: self.app.clone(),
                    command: edit.command.clone(),
                    overwrites: edit.draft.clone(),
                });
            }
            CommandInput::Close => self.edit = None,
            CommandInput::Dismiss => {
                if let Some(edit) = &mut self.edit {
                    edit.refusal = None;
                }
            }
        }
        None
    }

    /// The roles and members the open picker offers, those without an
    /// override yet, for what's typed; or the channels.
    pub fn candidates(&self, ctx: &CommandContext) -> Vec<PickerRow> {
        let Some((edit, picker)) = self
            .edit
            .as_ref()
            .and_then(|edit| Some((edit, edit.picker.as_ref()?)))
        else {
            return vec![];
        };
        let free = |id: &str| !edit.draft.iter().any(|overwrite| overwrite.id == id);
        let query = picker
            .query
            .trim()
            .trim_start_matches(['@', '#'])
            .to_lowercase();
        let matches = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        if picker.channels {
            let all = all_channels(&ctx.server);
            let mut list: Vec<PickerRow> = vec![PickerRow {
                id: all,
                name: "All Channels".to_owned(),
                kind: OVERWRITE_CHANNEL,
            }];
            list.extend(ctx.channels.iter().map(|(id, name)| PickerRow {
                id: id.clone(),
                name: format!("#{name}"),
                kind: OVERWRITE_CHANNEL,
            }));
            return list
                .into_iter()
                .filter(|candidate| {
                    free(&candidate.id) && matches(candidate.name.trim_start_matches('#'))
                })
                .collect();
        }
        let everyone = PickerRow {
            id: ctx.server.clone(),
            name: "@everyone".to_owned(),
            kind: OVERWRITE_ROLE,
        };
        let roles = self
            .data
            .iter()
            .flat_map(|data| &data.roles)
            .map(|(id, name, _)| PickerRow {
                id: id.clone(),
                name: name.clone(),
                kind: OVERWRITE_ROLE,
            });
        let members = picker.found.iter().map(|member| PickerRow {
            id: member.id.clone(),
            name: member.name.clone(),
            kind: OVERWRITE_USER,
        });
        std::iter::once(everyone)
            .chain(roles)
            .chain(members)
            .filter(|candidate| {
                free(&candidate.id) && matches(candidate.name.trim_start_matches('@'))
            })
            .collect()
    }

    /// Whether saving the draft would take this account's own access to
    /// the entry away, and what Discord's client says of it.
    fn locks_out(&self, ctx: &CommandContext) -> Option<SelfDeny> {
        if is_admin(ctx) {
            return None;
        }
        let edit = self.edit.as_ref()?;
        let saved = self.saved(&edit.command);
        let (app, command, required) = if edit.command == self.app {
            (edit.draft.as_slice(), &[][..], None)
        } else {
            (self.saved(&self.app), edit.draft.as_slice(), edit.required)
        };
        let (before_app, before_command) = if edit.command == self.app {
            (saved, &[][..])
        } else {
            (self.saved(&self.app), saved)
        };
        let had = may_use(ctx, before_command, before_app, required);
        let has = may_use(ctx, command, app, required);
        if !had || has {
            return None;
        }
        let gone = |overwrite: &&CommandOverwrite| {
            overwrite.allowed
                && overwrite.kind != OVERWRITE_CHANNEL
                && !edit.draft.iter().any(|draft| draft.id == overwrite.id)
        };
        if saved
            .iter()
            .filter(gone)
            .any(|overwrite| overwrite.kind == OVERWRITE_USER && overwrite.id == ctx.me)
        {
            return Some(SelfDeny::RemoveSelf);
        }
        if let Some(removed) = saved
            .iter()
            .filter(gone)
            .find(|overwrite| overwrite.kind == OVERWRITE_ROLE)
        {
            return Some(SelfDeny::RemoveRole(self.role_name(ctx, &removed.id)));
        }
        if let Some(denied) = edit.draft.iter().find(|overwrite| {
            !overwrite.allowed
                && overwrite.kind == OVERWRITE_ROLE
                && saved
                    .iter()
                    .all(|old| old.id != overwrite.id || old.allowed)
        }) {
            return Some(SelfDeny::Deny(self.role_name(ctx, &denied.id)));
        }
        Some(SelfDeny::RemoveSelf)
    }
}

impl CommandContext {
    /// Whether this account may set who uses apps' commands, which takes
    /// Manage Roles on top of Manage Server.
    pub fn can_set_command_permissions(&self) -> bool {
        is_admin(self) || self.rules.held & (1 << 28) != 0
    }
}

/// The id standing for all channels of a server: the server's less one.
pub fn all_channels(server: &str) -> String {
    server
        .parse::<u64>()
        .ok()
        .and_then(|id| id.checked_sub(1))
        .map_or_else(|| server.to_owned(), |id| id.to_string())
}

/// An owner or administrator: Discord never locks them out.
fn is_admin(ctx: &CommandContext) -> bool {
    ctx.rules.owner || ctx.rules.held & (1 << 3) != 0
}

/// Whether this account may use a command with these overrides, those of
/// its app and the permissions it needs, as Discord's client decides.
#[cfg(feature = "discord")]
fn may_use(
    ctx: &CommandContext,
    own: &[CommandOverwrite],
    app: &[CommandOverwrite],
    required: Option<u64>,
) -> bool {
    use backcord_discord::commands::{Permissions, member_may_use};
    let of = |list: &[CommandOverwrite]| {
        (!list.is_empty()).then(|| Permissions {
            user: list
                .iter()
                .find(|overwrite| overwrite.kind == OVERWRITE_USER && overwrite.id == ctx.me)
                .map(|overwrite| overwrite.allowed),
            roles: list
                .iter()
                .filter(|overwrite| overwrite.kind == OVERWRITE_ROLE)
                .map(|overwrite| (overwrite.id.clone(), overwrite.allowed))
                .collect(),
            channels: HashMap::new(),
        })
    };
    let required = required.map(|bits| bits.to_string());
    member_may_use(
        of(own).as_ref(),
        of(app).as_ref(),
        required.as_deref(),
        &ctx.server,
        &ctx.rules.roles,
        ctx.rules.held,
    )
}

/// Without Discord nothing is this account's to use.
#[cfg(not(feature = "discord"))]
fn may_use(
    _: &CommandContext,
    _: &[CommandOverwrite],
    _: &[CommandOverwrite],
    _: Option<u64>,
) -> bool {
    false
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;

    fn rule(id: &str, kind: u8, allowed: bool) -> CommandOverwrite {
        CommandOverwrite {
            id: id.into(),
            kind,
            allowed,
        }
    }

    /// A member holding role 10 (position 2) and Manage Roles, in server 100.
    fn context() -> CommandContext {
        CommandContext {
            server: "100".into(),
            rules: RoleRules {
                top: 2,
                roles: vec!["10".into()],
                held: 1 << 28,
                ..Default::default()
            },
            me: "7".into(),
            channels: vec![("50".into(), "general".into())],
        }
    }

    fn perms(overwrites: Vec<(String, Vec<CommandOverwrite>)>) -> CommandPerms {
        let mut perms = CommandPerms::new("900".into());
        perms.loaded(Ok(AppCommands {
            commands: vec![AppCommand {
                id: "901".into(),
                name: "ping".into(),
                ..Default::default()
            }],
            overwrites,
            roles: vec![
                ("11".into(), "Admins".into(), 3),
                ("10".into(), "Mods".into(), 2),
                ("12".into(), "Guests".into(), 1),
            ],
            members: vec![],
        }));
        perms
    }

    #[test]
    fn an_entry_opens_with_its_overrides_and_saves_what_changed() {
        let mut perms = perms(vec![("901".into(), vec![rule("10", 1, true)])]);
        let ctx = context();
        assert!(perms.has_overrides("901") && !perms.has_overrides("900"));
        assert_eq!(
            perms.input(CommandInput::Open("901".into()), &ctx, "Bot"),
            None
        );
        assert_eq!(perms.edit.as_ref().unwrap().title, "ping");
        // Add Roles or Members: Guests, then @everyone, are ticked.
        perms.input(CommandInput::Add(false), &ctx, "Bot");
        let offered: Vec<String> = perms
            .candidates(&ctx)
            .into_iter()
            .map(|row| row.name)
            .collect();
        assert_eq!(offered, ["@everyone", "Admins", "Guests"], "Mods has one");
        perms.input(CommandInput::AddQuery("@gue".into()), &ctx, "Bot");
        perms.input(CommandInput::Pick("12".into()), &ctx, "Bot");
        perms.input(CommandInput::AddDone, &ctx, "Bot");
        perms.input(CommandInput::Allow("12".into(), false), &ctx, "Bot");
        assert_eq!(
            perms.input(CommandInput::Save, &ctx, "Bot"),
            Some(WebhooksAction::SaveCommandPermissions {
                app: "900".into(),
                command: "901".into(),
                overwrites: vec![rule("10", 1, true), rule("12", 1, false)],
            })
        );
        assert!(perms.busy);
        perms.loaded(Ok(AppCommands {
            commands: vec![],
            overwrites: vec![(
                "901".into(),
                vec![rule("10", 1, true), rule("12", 1, false)],
            )],
            ..Default::default()
        }));
        assert!(
            perms.edit.is_none() && !perms.busy,
            "a save closes the entry"
        );
    }

    #[test]
    fn overrides_in_another_order_are_the_same_ones() {
        let mut perms = perms(vec![(
            "901".into(),
            vec![rule("10", 1, true), rule("12", 1, false)],
        )]);
        perms.input(CommandInput::Open("901".into()), &context(), "Bot");
        let mut edit = perms.edit.clone().unwrap();
        edit.draft.reverse();
        assert!(!perms.changed(&edit));
        edit.draft[0].allowed = true;
        assert!(perms.changed(&edit));
    }

    #[test]
    fn channels_are_offered_with_all_channels_first() {
        let mut perms = perms(vec![]);
        let ctx = context();
        perms.input(CommandInput::Open("900".into()), &ctx, "Bot");
        perms.input(CommandInput::Add(true), &ctx, "Bot");
        let rows = perms.candidates(&ctx);
        assert_eq!(rows[0].id, "99", "the server's id less one");
        assert_eq!(rows[1].name, "#general");
        perms.input(CommandInput::Pick("99".into()), &ctx, "Bot");
        perms.input(CommandInput::AddDone, &ctx, "Bot");
        assert_eq!(perms.edit.as_ref().unwrap().draft, [rule("99", 3, true)]);
    }

    #[test]
    fn a_save_that_locks_this_account_out_is_refused_in_discords_words() {
        let ctx = context();
        // Mods may use it, @everyone may not.
        let saved = vec![rule("10", 1, true), rule("100", 1, false)];
        let mut perms = perms(vec![("901".into(), saved)]);
        perms.input(CommandInput::Open("901".into()), &ctx, "Bot");
        perms.input(CommandInput::Remove("10".into()), &ctx, "Bot");
        assert_eq!(perms.input(CommandInput::Save, &ctx, "Bot"), None);
        assert_eq!(
            perms.edit.as_ref().unwrap().refusal,
            Some(SelfDeny::RemoveRole("Mods".into()))
        );
        perms.input(CommandInput::Dismiss, &ctx, "Bot");
        assert!(perms.edit.as_ref().unwrap().refusal.is_none());
        // Denying a role this account holds is refused when it is
        // allowed to be denied: Guests is below its highest role.
        let mut perms = self::perms(vec![("901".into(), vec![rule("10", 1, true)])]);
        perms.input(CommandInput::Open("901".into()), &ctx, "Bot");
        assert_eq!(
            perms.deny_lock(&ctx, &rule("10", 1, true)),
            Some(DenyLock::Role),
            "a role at or above this account's highest can't be denied"
        );
        assert_eq!(
            perms.deny_lock(&ctx, &rule("7", 2, true)),
            Some(DenyLock::Yourself)
        );
        assert_eq!(perms.deny_lock(&ctx, &rule("12", 1, true)), None);
    }

    #[test]
    fn no_access_to_an_app_or_command_locks_its_configuration() {
        let ctx = context();
        // The app lets only Admins in; this account doesn't hold that role.
        let app = vec![rule("11", 1, true), rule("100", 1, false)];
        let mut perms = perms(vec![("900".into(), app)]);
        assert_eq!(perms.lock(&ctx, "901"), Some(CommandLock::Application));
        assert_eq!(
            perms.input(CommandInput::Open("901".into()), &ctx, "Bot"),
            None
        );
        assert!(perms.edit.is_none());
        // An administrator is never locked out.
        let mut admin = context();
        admin.rules.held = 1 << 3;
        assert_eq!(perms.lock(&admin, "901"), None);
        // Without the app's overrides, a command needing Administrator locks.
        let mut perms = self::perms(vec![]);
        perms.data.as_mut().unwrap().commands[0].required = Some(1 << 3);
        assert_eq!(perms.lock(&ctx, "901"), Some(CommandLock::Command));
        assert_eq!(perms.lock(&ctx, "900"), None);
    }
}
