//! Who loses what: before Roles saves a role's permissions, deletes it, or
//! takes roles from members, what that does to those who hold them, worked
//! out off the window's thread (`backcord_discord::role_check`) and shown
//! over the settings. Discord is asked only on the click that opens it.

use super::*;
use crate::chat::{RoleAction, RoleCheck, RoleCheckAsk};

/// The panel, while it's open.
#[derive(Clone, Debug)]
pub struct RoleCheckPanel {
    /// What would be done.
    pub ask: RoleCheckAsk,
    /// What it would do, once worked out, or why it couldn't be.
    pub result: Option<Result<Box<RoleCheck>, String>>,
}

impl RolesPage {
    /// What the open role's unsaved permissions ask, once they differ from
    /// Discord's.
    pub fn permissions_ask(&self) -> Option<RoleCheckAsk> {
        let draft = self.open.as_ref()?;
        let known = self.role(&draft.id)?;
        (draft.permissions != known.permissions).then(|| RoleCheckAsk::Permissions {
            role: draft.id.clone(),
            permissions: draft.permissions,
        })
    }
}

impl Application {
    /// Opens the panel for `ask`, or closes it.
    pub(super) fn check_roles(&mut self, ask: Option<RoleCheckAsk>) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let Some(ask) = ask else {
            settings.role_check = None;
            return vec![];
        };
        settings.role_check = Some(RoleCheckPanel {
            ask: ask.clone(),
            result: None,
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RoleAction {
                server: settings.server.clone(),
                action: RoleAction::Check(ask),
            },
        ))]
    }

    /// The panel's answer, unless it was closed or asks something else now.
    pub(in crate::application) fn roles_checked(
        &mut self,
        server: &str,
        ask: &RoleCheckAsk,
        result: Result<Box<RoleCheck>, String>,
    ) {
        if let Some(panel) = self
            .state
            .server_settings
            .as_mut()
            .filter(|settings| settings.server == server)
            .and_then(|settings| settings.role_check.as_mut())
            .filter(|panel| panel.ask == *ask)
        {
            panel.result = Some(result);
        }
    }
}
