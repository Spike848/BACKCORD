//! What's done on Members, Invites and Webhooks, and what Discord answers.

use super::applications::{ApplicationInput, ApplicationsPage};
use super::command_permissions::{CommandContext, CommandInput, CommandPerms};
use super::insights::InsightsInput;
use super::members::{
    BULK_ROLES_LIMIT, BulkDialog, BulkKind, ListDialog, PRUNE_DAYS, PruneDialog, bulk_notice,
    list_entries,
};
use super::soundboard::{SoundInput, SoundsPage};
use super::webhooks::{WebhookInput, WebhooksPage};
use super::*;
use crate::chat::{
    AppCommands, ApplicationStatus, BulkAction, InvitesAction, JoinRequest, ListedMember, Made,
    MemberLookup, MembersQuery, RoleAction, RoleMember, ServerApp, ServerInvite, ServerSound,
    Webhook, WebhooksAction,
};

impl Application {
    /// Something done on Members.
    pub(in crate::application) fn member_input(&mut self, input: MemberInput) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(None) else {
            return vec![];
        };
        let query = match input {
            MemberInput::Search(text) => page.search(text),
            MemberInput::Sort(sort) => page.sort_by(sort),
            MemberInput::Page(to) => page.go(to),
            MemberInput::PageSize(size) => page.resize(size),
            MemberInput::Retry => page.retry(),
            MemberInput::Joined(_)
            | MemberInput::AccountAge(_)
            | MemberInput::FilterRole(_)
            | MemberInput::FilterJoin(_)
            | MemberInput::FilterSignal(_)
            | MemberInput::ClearFilters => page.filter(input),
            MemberInput::Select(user) => {
                page.notice = None;
                page.select(&user);
                None
            }
            MemberInput::SelectPage => {
                page.notice = None;
                page.select_page();
                None
            }
            MemberInput::ClearSelection => {
                page.selected.clear();
                None
            }
            other => return self.member_dialog_input(other),
        };
        query
            .map(|query| members(server, query))
            .into_iter()
            .collect()
    }

    /// Something done in the selection's dialogs, or Select by List's.
    fn member_dialog_input(&mut self, input: MemberInput) -> Vec<Effect> {
        let grantable: Vec<String> = match self.state.server_settings.as_ref() {
            Some(settings) => self
                .server_roles(&settings.server)
                .into_iter()
                .filter(|role| self.may_grant(&settings.server, &role.id))
                .map(|role| role.id)
                .collect(),
            None => vec![],
        };
        // A role ticked but no longer shown goes before anything else counts
        // or prunes with it.
        let pruning = matches!(
            input,
            MemberInput::PruneDays(_) | MemberInput::PruneRole(_) | MemberInput::PruneConfirm
        );
        let recount = if pruning { self.follow_prune() } else { vec![] };
        if !recount.is_empty() && matches!(input, MemberInput::PruneConfirm) {
            return recount;
        }
        let Some((server, page)) = self.members_page(None) else {
            return vec![];
        };
        let sending = page.bulk.as_ref().is_some_and(|dialog| dialog.sending)
            || page.list.as_ref().is_some_and(|dialog| dialog.finding)
            || page.prune.as_ref().is_some_and(|dialog| dialog.pruning);
        // Select by List's Cancel stops waiting for what it finds.
        if sending && !matches!(input, MemberInput::BulkCancel | MemberInput::ListCancel) {
            return vec![];
        }
        match input {
            MemberInput::Bulk(kind) if !page.selected.is_empty() => {
                page.notice = None;
                page.bulk = Some(BulkDialog::new(kind));
            }
            MemberInput::BulkChoice(choice) => {
                if let Some(dialog) = page.bulk.as_mut() {
                    dialog.choice = choice;
                }
            }
            MemberInput::BulkPreset(preset) if preset < BAN_REASONS.len() => {
                if let Some(dialog) = page.bulk.as_mut() {
                    dialog.preset = Some(preset);
                    dialog.error = None;
                }
            }
            MemberInput::BulkReason(reason) => {
                if let Some(dialog) = page.bulk.as_mut() {
                    dialog.reason = reason;
                    dialog.error = None;
                }
            }
            MemberInput::BulkRole { role, add } if grantable.contains(&role) => {
                if let Some(dialog) = page.bulk.as_mut() {
                    let list = if add {
                        &mut dialog.add
                    } else {
                        &mut dialog.remove
                    };
                    match list.iter().position(|known| *known == role) {
                        Some(at) => {
                            list.remove(at);
                            dialog.error = None;
                        }
                        None if list.len() >= BULK_ROLES_LIMIT => {
                            dialog.error = Some(format!(
                                "You can pick up to {BULK_ROLES_LIMIT} roles at a time"
                            ));
                        }
                        None => list.push(role),
                    }
                }
            }
            MemberInput::BulkConfirm => return self.bulk_confirm(),
            MemberInput::BulkCancel => {
                if !page.bulk.as_ref().is_some_and(|dialog| dialog.sending) {
                    page.bulk = None;
                }
            }
            MemberInput::ListOpen => {
                page.notice = None;
                page.list = Some(ListDialog::default());
            }
            MemberInput::ListText(text) => {
                if let Some(dialog) = page.list.as_mut() {
                    dialog.text = text;
                    dialog.found = None;
                    dialog.error = None;
                }
            }
            MemberInput::ListFind => {
                let Some(dialog) = page.list.as_mut() else {
                    return vec![];
                };
                let entries = list_entries(&dialog.text);
                dialog.found = None;
                if entries.is_empty() {
                    dialog.error = Some("Enter at least one user ID or username".to_owned());
                    return vec![];
                }
                if entries.len() > SELECT_LIMIT {
                    dialog.error = Some(format!("Enter {SELECT_LIMIT} entries or fewer"));
                    return vec![];
                }
                dialog.error = None;
                dialog.finding = true;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::MembersByList { server, entries },
                ))];
            }
            MemberInput::ListSelect => {
                if let Some(found) = page.list.take().and_then(|dialog| dialog.found) {
                    page.select_found(found.found);
                }
            }
            MemberInput::ListCancel => page.list = None,
            MemberInput::PruneOpen => {
                page.notice = None;
                let dialog = PruneDialog {
                    days: PRUNE_DAYS[1],
                    roles: Vec::new(),
                    count: None,
                    pruning: false,
                    error: None,
                };
                let effect = prune(server, &dialog, false);
                page.prune = Some(dialog);
                return vec![effect];
            }
            MemberInput::PruneDays(_) | MemberInput::PruneRole(_) => {
                let Some(dialog) = page.prune.as_mut().filter(|dialog| !dialog.pruning) else {
                    return vec![];
                };
                match input {
                    MemberInput::PruneDays(days) if PRUNE_DAYS.contains(&days) => {
                        dialog.days = days;
                    }
                    MemberInput::PruneRole(role) if grantable.contains(&role) => {
                        match dialog.roles.iter().position(|known| *known == role) {
                            Some(at) => {
                                dialog.roles.remove(at);
                            }
                            None => dialog.roles.push(role),
                        }
                    }
                    _ => return recount,
                }
                dialog.count = None;
                dialog.error = None;
                return vec![prune(server, dialog, false)];
            }
            MemberInput::PruneConfirm => {
                // Only as many as it says it will kick.
                let Some(dialog) = page.prune.as_mut().filter(|dialog| {
                    !dialog.pruning && dialog.count.is_some_and(|count| count > 0)
                }) else {
                    return vec![];
                };
                dialog.pruning = true;
                dialog.error = None;
                return vec![prune(server, dialog, true)];
            }
            MemberInput::PruneCancel
                if !page.prune.as_ref().is_some_and(|dialog| dialog.pruning) =>
            {
                page.prune = None;
            }
            _ => {}
        }
        vec![]
    }

    /// Unticks Prune's roles this account may no longer give, which its
    /// dialog doesn't list any more, and counts again without them. One
    /// already sent stays as it went.
    pub(in crate::application) fn follow_prune(&mut self) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(None) else {
            return vec![];
        };
        let ticked = match &page.prune {
            Some(dialog) if !dialog.pruning => dialog.roles.clone(),
            _ => return vec![],
        };
        let shown: Vec<String> = ticked
            .iter()
            .filter(|role| self.may_grant(&server, role))
            .cloned()
            .collect();
        if shown.len() == ticked.len() {
            return vec![];
        }
        let Some((server, page)) = self.members_page(None) else {
            return vec![];
        };
        let Some(dialog) = page.prune.as_mut() else {
            return vec![];
        };
        dialog.roles = shown;
        dialog.count = None;
        dialog.error = None;
        vec![prune(server, dialog, false)]
    }

    /// Discord counted a prune, or did it: the count shows if it's still
    /// for what the dialog has; once done, the dialog closes, the page says
    /// how many went, and the search runs again.
    pub(in crate::application) fn pruned(
        &mut self,
        server: String,
        days: u8,
        roles: Vec<String>,
        done: bool,
        result: Result<Option<u64>, String>,
    ) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(Some(&server)) else {
            return vec![];
        };
        let Some(dialog) = page
            .prune
            .as_mut()
            .filter(|dialog| dialog.days == days && dialog.roles == roles)
            .filter(|dialog| dialog.pruning == done)
        else {
            return vec![];
        };
        match result {
            Ok(count) if done => {
                page.prune = None;
                let words = match count {
                    Some(1) => "Pruned 1 member".to_owned(),
                    Some(count) => format!("Pruned {count} members"),
                    None => "Pruned".to_owned(),
                };
                page.say(words, None);
                return vec![members(server, page.again())];
            }
            Ok(count) => dialog.count = count,
            Err(error) => {
                dialog.pruning = false;
                dialog.error = Some(error);
            }
        }
        vec![]
    }

    /// Sends the selection's dialog's action for the members this account
    /// may do it to; those it may not are skipped, as in Discord's client.
    fn bulk_confirm(&mut self) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_ref() else {
            return vec![];
        };
        let server = settings.server.clone();
        let Some(Page::Members(page)) = settings.page.as_ref() else {
            return vec![];
        };
        let Some(dialog) = page.bulk.as_ref() else {
            return vec![];
        };
        let kind = dialog.kind;
        let action = dialog.action();
        let users: Vec<String> = page
            .selected
            .iter()
            .map(|member| member.person.id.clone())
            .filter(|user| self.bulk_allowed(&server, user, kind))
            .collect();
        let Some((_, page)) = self.members_page(None) else {
            return vec![];
        };
        let Some(dialog) = page.bulk.as_mut() else {
            return vec![];
        };
        let action = match action {
            Ok(action) => action,
            Err(why) => {
                dialog.error = (!why.is_empty()).then(|| why.to_owned());
                return vec![];
            }
        };
        if users.is_empty() {
            dialog.error = Some("There are no actionable members".to_owned());
            return vec![];
        }
        dialog.sending = true;
        dialog.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::MembersBulk {
                server,
                users,
                action,
            },
        ))]
    }

    /// Whether this account may do `kind` to a member of `server`, as each
    /// one's own menu allows it.
    fn bulk_allowed(&self, server: &str, user: &str, kind: BulkKind) -> bool {
        #[cfg(feature = "discord")]
        {
            match kind {
                BulkKind::Ban => self.member_ask_allowed(server, user, PersonAsk::Ban),
                BulkKind::Kick => self.member_ask_allowed(server, user, PersonAsk::Kick),
                BulkKind::Timeout | BulkKind::RemoveTimeout => self
                    .member_choices(server, user)
                    .contains(&MenuChoice::RemoveTimeout),
                BulkKind::Roles => self.may(server, Permission::ManageRoles),
            }
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (server, user, kind);
            false
        }
    }

    /// Discord did the selection's action for some, or all, of them: the
    /// dialog closes, the page says how it went, and why not for the rest,
    /// who stay selected to try again, and the search runs again. Done for
    /// none of them, the dialog stays, saying why.
    pub(in crate::application) fn members_bulk_done(
        &mut self,
        server: String,
        action: BulkAction,
        succeeded: usize,
        failed: &[String],
        why: Option<String>,
    ) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(Some(&server)) else {
            return vec![];
        };
        let words = bulk_notice(&action, succeeded, failed.len());
        if succeeded == 0 {
            match page.bulk.as_mut().filter(|dialog| dialog.sending) {
                Some(dialog) => {
                    dialog.sending = false;
                    dialog.error = Some(why.unwrap_or(words));
                }
                None => page.say(words, why),
            }
            return vec![];
        }
        page.bulk = None;
        page.say(words, why);
        page.selected
            .retain(|member| failed.contains(&member.person.id));
        vec![members(server, page.again())]
    }

    /// What Select by List found.
    pub(in crate::application) fn members_listed(
        &mut self,
        server: String,
        entries: &[String],
        result: Result<MemberLookup, String>,
    ) {
        let Some(dialog) = self
            .members_page(Some(&server))
            .and_then(|(_, page)| page.list.as_mut())
            .filter(|dialog| dialog.finding && list_entries(&dialog.text) == entries)
        else {
            return;
        };
        dialog.finding = false;
        match result {
            Ok(found) => dialog.found = Some(found),
            Err(_) => dialog.error = Some("Couldn't look up members. Try again.".to_owned()),
        }
    }

    /// Members searches again, as after one of them changed.
    pub(in crate::application) fn members_again(&mut self) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(None) else {
            return vec![];
        };
        vec![members(server, page.again())]
    }

    /// The open Members, and its server's id, if it's `server`'s.
    fn members_page(&mut self, server: Option<&str>) -> Option<(String, &mut MembersPage)> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| server.is_none_or(|server| settings.server == server))?;
        match settings.page.as_mut()? {
            Page::Members(page) => Some((settings.server.clone(), page)),
            _ => None,
        }
    }

    /// The members Members asked for, unless it asked for others since.
    pub(in crate::application) fn members_found(
        &mut self,
        server: String,
        query: MembersQuery,
        result: Result<(Vec<ListedMember>, Option<u64>), String>,
    ) -> Vec<Effect> {
        let Some((server, page)) = self.members_page(Some(&server)) else {
            return vec![];
        };
        if !page.answered(&query) {
            return vec![];
        }
        match result {
            Ok((found, total)) => {
                page.take(&query, found, total);
                // Searching again after a change starts over, and a page
                // past the first chunk needs those after it once more.
                return page
                    .fetch_for_page()
                    .map(|query| members(server, query))
                    .into_iter()
                    .collect();
            }
            Err(error) => page.refused(error),
        }
        vec![]
    }

    pub(in crate::application) fn members_indexing(&mut self, server: String, query: MembersQuery) {
        if let Some((_, page)) = self
            .members_page(Some(&server))
            .filter(|(_, page)| page.asking.as_ref() == Some(&query))
        {
            page.indexing = true;
        }
    }

    /// Something done on Invites.
    pub(in crate::application) fn invite_input(&mut self, input: InviteInput) -> Vec<Effect> {
        let now = crate::clock::now_ms() / 1000;
        if self.settings_stale() {
            return vec![];
        }
        let Some((server, page)) = self.invites_page(None) else {
            return vec![];
        };
        let action = match input {
            InviteInput::Revoke(code) => page
                .invites
                .iter()
                .any(|invite| invite.code == code)
                .then_some(InvitesAction::Revoke(code)),
            InviteInput::Create => return self.open_invite(server),
            InviteInput::Security => {
                page.open_security(now);
                None
            }
            InviteInput::Hours(hours) => {
                if let Some(draft) = page.security.as_mut().filter(|draft| {
                    (PAUSE_HOURS.contains(&hours) || (hours == 0 && crate::extras::pause_forever()))
                        && !draft.saving
                }) {
                    draft.hours = hours;
                    draft.timed = true;
                }
                None
            }
            InviteInput::PauseInvites | InviteInput::PauseDms => {
                if let Some(draft) = page.security.as_mut().filter(|draft| !draft.saving) {
                    if input == InviteInput::PauseInvites {
                        draft.invites = !draft.invites;
                    } else {
                        draft.dms = !draft.dms;
                    }
                }
                None
            }
            InviteInput::SaveSecurity => page.save_security(),
            InviteInput::CloseSecurity => {
                if page.security.as_ref().is_some_and(|draft| !draft.saving) {
                    page.security = None;
                }
                None
            }
        };
        // Another revoke puts away why the last was refused.
        if matches!(action, Some(InvitesAction::Revoke(_)))
            && let Some(settings) = self.state.server_settings.as_mut()
        {
            settings.error = None;
        }
        action
            .map(|action| invites(server, action))
            .into_iter()
            .collect()
    }

    /// Whether the page shown is one kept from before, still on its way from
    /// Discord: nothing on it can be changed yet.
    fn settings_stale(&self) -> bool {
        let settings = self.state.server_settings.as_ref();
        settings.is_some_and(|settings| settings.stale)
    }

    /// The open Invites, and its server's id, if it's `server`'s.
    fn invites_page(&mut self, server: Option<&str>) -> Option<(String, &mut InvitesPage)> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| server.is_none_or(|server| settings.server == server))?;
        match settings.page.as_mut()? {
            Page::Invites(page) => Some((settings.server.clone(), page)),
            _ => None,
        }
    }

    /// Discord made an invite to `room`: an open Invites of its server
    /// lists it.
    pub(in crate::application) fn invites_after(&mut self, room: &str) -> Vec<Effect> {
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.channels.iter().any(|channel| channel == room))
            .map(|server| server.id.clone());
        let Some((server, _)) = server.and_then(|server| self.invites_page(Some(&server))) else {
            return vec![];
        };
        vec![invites(server, InvitesAction::Reload)]
    }

    pub(in crate::application) fn invites_loaded(
        &mut self,
        server: String,
        result: Result<Vec<ServerInvite>, String>,
    ) {
        let Some((_, page)) = self.invites_page(Some(&server)) else {
            return;
        };
        let error = match result {
            Ok(invites) => {
                page.take(invites);
                None
            }
            Err(error) => Some(error),
        };
        if let Some(settings) = self.state.server_settings.as_mut() {
            settings.error = error;
        }
    }

    pub(in crate::application) fn invite_revoked(
        &mut self,
        server: String,
        code: String,
        result: Result<(), String>,
    ) {
        // Gone from its channel's Invites too, whose list anew may not come.
        if result.is_ok()
            && let Some(screen) = self.state.channel_settings.as_mut()
            && let Some(invites) = &mut screen.invites
        {
            invites.retain(|invite| invite.code != code);
        }
        let Some((_, page)) = self.invites_page(Some(&server)) else {
            return;
        };
        match result {
            // One that went through leaves another's refusal shown.
            Ok(()) => page.invites.retain(|invite| invite.code != code),
            Err(error) => {
                if let Some(settings) = self.state.server_settings.as_mut() {
                    settings.error = Some(error);
                }
            }
        }
    }

    pub(in crate::application) fn server_paused(
        &mut self,
        server: String,
        result: Result<(Option<u64>, Option<u64>), String>,
    ) {
        if let Some((_, page)) = self.invites_page(Some(&server)) {
            page.paused_now(result);
        }
    }
}

fn prune(server: String, dialog: &PruneDialog, prune: bool) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::Prune {
        server,
        days: dialog.days,
        roles: dialog.roles.clone(),
        prune,
    }))
}

fn members(server: String, query: MembersQuery) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::Members { server, query }))
}

impl Application {
    /// The text and voice channels of a server a webhook may post in, by
    /// Discord id, with their names, in the channel list's order.
    pub fn webhook_channels(&self, server: &str) -> Vec<(String, String)> {
        let Some(listed) = self.state.servers.iter().find(|known| known.id == server) else {
            return vec![];
        };
        listed
            .channels
            .iter()
            .filter(|room| self.channel_kind(room) != crate::chat::ChannelKind::Category)
            .filter_map(|room| {
                let (_, id) = discord::parse_room(room)?;
                Some((id.to_owned(), self.channel_title(room)))
            })
            .collect()
    }

    /// Something done on Webhooks.
    pub(in crate::application) fn webhook_input(&mut self, input: WebhookInput) -> Vec<Effect> {
        if self.settings_stale() {
            return vec![];
        }
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|s| s.server.clone())
        else {
            return vec![];
        };
        if let Some(settings) = &mut self.state.server_settings
            && !matches!(&settings.page, Some(Page::Webhooks(page)) if page.busy)
        {
            // These drop the open webhook's draft, and the picture being
            // read for it.
            if matches!(
                input,
                WebhookInput::Open(_) | WebhookInput::Tab(_) | WebhookInput::Create
            ) {
                if settings.held() {
                    return vec![];
                }
                settings.reading = None;
            }
            settings.edited();
        }
        // A new webhook posts in the first text channel, or in a voice
        // channel where there's no other.
        let first = {
            let ids = || {
                let listed = self.state.servers.iter().find(|known| known.id == server);
                listed.into_iter().flat_map(|listed| &listed.channels)
            };
            let of = |kind| ids().find(|room| self.channel_kind(room) == kind);
            of(crate::chat::ChannelKind::Text)
                .or_else(|| of(crate::chat::ChannelKind::Voice))
                .and_then(|room| discord::parse_room(room))
                .map(|(_, id)| id.to_owned())
        };
        let context = self.command_context(&server);
        let Some(page) = self.webhooks_page(&server) else {
            return vec![];
        };
        let effect = |action| {
            Effect::Backend(Command::Discord(DiscordCommand::Webhooks {
                server: server.clone(),
                action,
            }))
        };
        if let WebhookInput::Command(input) = input {
            let Some(commands) = page.commands.as_mut() else {
                return vec![];
            };
            if input == CommandInput::Reload {
                // Once: the error is what says none is on its way.
                if commands.data.is_some() || commands.error.take().is_none() {
                    return vec![];
                }
                return vec![effect(WebhooksAction::LoadCommands(commands.app.clone()))];
            }
            let name = page
                .apps
                .iter()
                .flatten()
                .find(|app| app.application == commands.app)
                .map(|app| app.name.clone())
                .unwrap_or_default();
            let search = match &input {
                CommandInput::Add(false) => Some(String::new()),
                CommandInput::AddQuery(query) => Some(query.clone()),
                _ => None,
            };
            let action = commands.input(input, &context, &name);
            // Members are found by the server's own search, as Add Members'.
            let finding = search
                .filter(|_| {
                    commands
                        .edit
                        .as_ref()
                        .and_then(|edit| edit.picker.as_ref())
                        .is_some_and(|picker| !picker.channels)
                })
                .map(|query| {
                    Effect::Backend(Command::Discord(DiscordCommand::RoleAction {
                        server: server.clone(),
                        action: RoleAction::FindMembers(query),
                    }))
                });
            return action.map(effect).into_iter().chain(finding).collect();
        }
        let opening = !page.busy && matches!(input, WebhookInput::OpenApp(_));
        let action = page.input(input, first).map(effect);
        // An app that opens shows its commands, to an account that may
        // set who uses them.
        if opening
            && context.can_set_command_permissions()
            && let Some(app) = page.opened_app().filter(|app| !app.application.is_empty())
        {
            let application = app.application.clone();
            page.commands = Some(Box::new(CommandPerms::new(application.clone())));
            return vec![effect(WebhooksAction::LoadCommands(application))];
        }
        action.into_iter().collect()
    }

    pub(in crate::application) fn app_commands_loaded(
        &mut self,
        server: String,
        app: String,
        result: Result<AppCommands, String>,
    ) {
        if let Some(commands) = self
            .webhooks_page(&server)
            .and_then(|page| page.commands.as_mut())
            .filter(|commands| commands.app == app)
        {
            commands.loaded(result);
        }
    }

    /// Members Command Permissions' picker found, if it was asking.
    pub(in crate::application) fn command_candidates(
        &mut self,
        server: &str,
        query: &str,
        members: &[RoleMember],
    ) -> bool {
        self.webhooks_page(server)
            .and_then(|page| page.commands.as_mut())
            .is_some_and(|commands| commands.found(query, members))
    }

    /// What this account is to Command Permissions of a server.
    pub fn command_context(&self, server: &str) -> CommandContext {
        #[cfg(feature = "discord")]
        let me = self
            .discord_place(server)
            .map(|(_, _, me)| me.to_owned())
            .unwrap_or_default();
        #[cfg(not(feature = "discord"))]
        let me = String::new();
        CommandContext {
            server: discord::parse_server(server).unwrap_or(server).to_owned(),
            rules: self.role_rules(server),
            me,
            channels: self.webhook_channels(server),
        }
    }

    pub(in crate::application) fn webhooks_loaded(
        &mut self,
        server: String,
        result: Result<Vec<Webhook>, String>,
    ) {
        if let Some(page) = self.webhooks_page(&server) {
            page.loaded(result);
        }
    }

    pub(in crate::application) fn server_apps_loaded(
        &mut self,
        server: String,
        result: Result<Vec<ServerApp>, String>,
    ) {
        if let Some(page) = self.webhooks_page(&server) {
            page.apps_loaded(result);
        }
    }

    /// Something done on Review Applications.
    pub(in crate::application) fn application_input(
        &mut self,
        input: ApplicationInput,
    ) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|s| s.server.clone())
        else {
            return vec![];
        };
        let Some(page) = self.applications_page(&server) else {
            return vec![];
        };
        page.input(input)
            .map(|action| {
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::Applications { server, action },
                ))]
            })
            .unwrap_or_default()
    }

    /// Something done on Server Insights: a tab not read yet is asked for.
    pub(in crate::application) fn insights_input(&mut self, input: InsightsInput) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let server = settings.server.clone();
        let Some(Page::Insights(page)) = settings.page.as_mut() else {
            return vec![];
        };
        page.input(input)
            .map(|tab| {
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::Insights { server, tab },
                ))]
            })
            .unwrap_or_default()
    }

    pub(in crate::application) fn insights_loaded(
        &mut self,
        server: &str,
        tab: crate::chat::InsightsTab,
        result: Result<Box<crate::chat::Insights>, String>,
    ) {
        if let Some(settings) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            && let Some(Page::Insights(page)) = settings.page.as_mut()
        {
            page.loaded(tab, result);
        }
    }

    pub(in crate::application) fn applications_loaded(
        &mut self,
        server: String,
        status: ApplicationStatus,
        result: Result<(Vec<JoinRequest>, u64), String>,
    ) {
        if let Some(page) = self.applications_page(&server) {
            page.loaded(status, result);
        }
    }

    /// Member Applications follows one changed anywhere, while it's open.
    pub(in crate::application) fn application_changed(
        &mut self,
        server: &str,
        id: &str,
        status: Option<ApplicationStatus>,
        request: Option<JoinRequest>,
        created: bool,
    ) {
        if let Some(page) = self.applications_page(server) {
            page.changed(id, status, request, created);
        }
    }

    fn applications_page(&mut self, server: &str) -> Option<&mut ApplicationsPage> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)?;
        match settings.page.as_mut()? {
            Page::Applications(page) => Some(page),
            _ => None,
        }
    }

    /// Something done on Soundboard.
    pub(in crate::application) fn sound_input(&mut self, input: SoundInput) -> Vec<Effect> {
        let Some(server) = self
            .state
            .server_settings
            .as_ref()
            .map(|s| s.server.clone())
        else {
            return vec![];
        };
        if let Some(settings) = &mut self.state.server_settings {
            settings.edited();
        }
        let rules = self.expression_rules(&server);
        let (manage, create) = (rules.manage, rules.create);
        let me = self.state.discord_user.clone();
        let Some(page) = self.sounds_page(&server) else {
            return vec![];
        };
        let may_change = |uploader: Option<&str>| {
            super::ExpressionRules {
                manage,
                create,
                me: me.as_deref(),
            }
            .may_change(uploader)
        };
        page.input(input, manage || create, may_change)
            .map(|action| {
                vec![Effect::Backend(Command::Discord(DiscordCommand::Sounds {
                    server,
                    action: Box::new(action),
                }))]
            })
            .unwrap_or_default()
    }

    pub(in crate::application) fn sounds_loaded(
        &mut self,
        server: String,
        result: Result<Vec<ServerSound>, String>,
    ) {
        if let Some(page) = self.sounds_page(&server) {
            page.loaded(result);
        }
    }

    /// An open Soundboard follows a sound added or changed anywhere.
    pub(in crate::application) fn server_sound_changed(
        &mut self,
        server: &str,
        sound: ServerSound,
    ) {
        if let Some(page) = self.sounds_page(server) {
            page.follow(sound);
        }
    }

    /// An open Soundboard follows several sounds changed at once.
    pub(in crate::application) fn server_sounds_listed(
        &mut self,
        server: &str,
        sounds: Vec<ServerSound>,
    ) {
        if let Some(page) = self.sounds_page(server) {
            page.follow_all(sounds);
        }
    }

    pub(in crate::application) fn server_sound_deleted(&mut self, server: &str, sound: &str) {
        if let Some(page) = self.sounds_page(server) {
            page.forget(sound);
        }
    }

    /// Takes in what Discord made at `place`, a server or a channel's room,
    /// when it didn't list the rest after: the page is as after a success.
    pub(in crate::application) fn made(&mut self, place: &str, made: Made) {
        match made {
            Made::Sound(sound) => {
                self.call_sound_loaded(place, &Ok(vec![]));
                if let Some(page) = self.sounds_page(place) {
                    page.made(sound);
                }
            }
            Made::Webhook(hook) => {
                if let Some(screen) = self.state.channel_settings.as_mut()
                    && screen.room == place
                    && let Some(page) = screen.webhooks.as_mut()
                {
                    page.made(hook);
                } else if let Some(page) = self.webhooks_page(place) {
                    page.made(hook);
                }
            }
            Made::RoleFirst(role) => self.role_made(place, role, true),
            Made::RoleUnlisted(role) => self.role_unlisted(place, &role),
            Made::Role(role) => self.role_made(place, role, false),
        }
    }

    fn sounds_page(&mut self, server: &str) -> Option<&mut SoundsPage> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)?;
        match settings.page.as_mut()? {
            Page::Soundboard(page) => Some(page),
            _ => None,
        }
    }

    fn webhooks_page(&mut self, server: &str) -> Option<&mut WebhooksPage> {
        let settings = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)?;
        match settings.page.as_mut()? {
            Page::Webhooks(page) => Some(page),
            _ => None,
        }
    }
}

fn invites(server: String, action: InvitesAction) -> Effect {
    Effect::Backend(Command::Discord(DiscordCommand::Invites { server, action }))
}
