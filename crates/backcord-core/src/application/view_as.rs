//! View Server As Role, from a role's menu on Roles: the server shows, on
//! this computer alone, as someone holding only that role would see it,
//! until the bar over the conversation goes back to Roles. Discord's client
//! does it locally too; nothing is sent. See "View Server As Role" in
//! docs/discord/server-settings.md.

use super::*;

/// The server viewed as some of its roles, by their ids: none for
/// @everyone alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewAs {
    /// The server, by server id.
    pub server: String,
    pub roles: Vec<String>,
}

impl Application {
    /// The snapshot as the server viewed as roles shows: this account holds
    /// those roles and nothing else there, and isn't its owner. A member's
    /// own overwrites still apply, as `ready::Server::overwritten` has them.
    #[cfg(feature = "discord")]
    pub(super) fn viewed_as(
        &self,
        snapshot: Arc<backcord_discord::service::Snapshot>,
    ) -> Arc<backcord_discord::service::Snapshot> {
        let Some(view) = &self.state.view_as else {
            return snapshot;
        };
        let Some(guild) = discord::parse_server(&view.server) else {
            return snapshot;
        };
        let Some(at) = snapshot
            .servers
            .iter()
            .position(|server| server.id == guild)
        else {
            return snapshot;
        };
        let mut viewed = backcord_discord::service::Snapshot::clone(&snapshot);
        let server = &mut viewed.servers[at];
        Arc::make_mut(&mut server.marks)
            .roles
            .clone_from(&view.roles);
        Arc::make_mut(&mut server.server).owner_id = None;
        Arc::new(viewed)
    }

    /// Views the server whose settings are open as `role` holds it, closing
    /// them; not with changes unsaved, which the bar asks about first, nor
    /// without Manage Roles.
    pub(super) fn view_as_role(&mut self, role: String) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        if settings.changed() || settings.saving {
            settings.nudge = settings.nudge.wrapping_add(1);
            return vec![];
        }
        let server = settings.server.clone();
        if !self.may(&server, chat::Permission::ManageRoles) {
            return vec![];
        }
        let everyone = discord::parse_server(&server) == Some(role.as_str());
        let mut effects = self.close_server_settings();
        self.state.view_as = Some(ViewAs {
            server,
            roles: if everyone { vec![] } else { vec![role] },
        });
        effects.extend(self.show_viewed());
        effects
    }

    /// Stops viewing the server as roles and goes back to Roles in its
    /// settings, as the bar's Back to Roles Settings does.
    pub(super) fn stop_viewing_as(&mut self) -> Vec<Effect> {
        let Some(view) = self.state.view_as.take() else {
            return vec![];
        };
        let mut effects = self.show_viewed();
        effects.extend(self.open_server_settings(view.server));
        effects.extend(self.server_settings_section(chat::SettingsSection::Roles));
        effects
    }

    /// Shows Discord's latest snapshot again, as the server is viewed now.
    fn show_viewed(&mut self) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        if let Some(real) = self.discord_real.clone() {
            // The channels that come and go with the view aren't news.
            self.known_channels = None;
            let viewed = self.viewed_as(real);
            return self.show_snapshot(viewed);
        }
        vec![]
    }
}
