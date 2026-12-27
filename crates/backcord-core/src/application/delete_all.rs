//! Cancella tutto, from a Discord DM's or server's menu: it asks first,
//! then deletes every message this account sent there, one at a time,
//! with how many went so far in the notice and in the menu, which stops
//! it. See "Cancella tutto" in docs/discord/messages.md.
//!
//! Backy Scanner's selective purge goes the same way, through the same
//! deletion and its handling of Discord's limits, for the messages Send
//! Trail lists and the window picked.

use super::*;

/// Asks before deleting every message this account sent in a DM or server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteAllDialog {
    /// The DM's room id or the server's id, and its name.
    pub place: String,
    pub name: String,
    pub server: bool,
}

/// Cancella tutto going on in a DM or server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletingAll {
    pub place: String,
    pub name: String,
    /// How many of this account's messages it deleted so far.
    pub deleted: u32,
    /// Asked to stop, which it does after the deletion going on.
    pub stopping: bool,
}

/// Backy Scanner's selective purge: going on, or how the last one ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SentPurge {
    /// How many messages it was given.
    pub total: u32,
    pub deleted: u32,
    /// Those Discord refused or no longer had.
    pub skipped: u32,
    pub ended: bool,
    /// Asked to stop, which it does after the deletion going on.
    pub stopping: bool,
    /// Why it stopped early, if it did.
    pub error: Option<String>,
}

impl SentPurge {
    /// Whether it's still going.
    pub fn running(&self) -> bool {
        !self.ended
    }

    /// How many it has been through.
    pub fn done(&self) -> u32 {
        (self.deleted + self.skipped).min(self.total)
    }
}

impl AppState {
    /// Whether a DM's or server's menu offers Cancella tutto: a listed
    /// Discord DM (not a message request) or server, while Discord is
    /// connected.
    pub fn may_delete_all(&self, id: &str) -> bool {
        if self.preview || self.discord_user.is_none() || !self.discord_online {
            return false;
        }
        self.servers
            .iter()
            .any(|server| server.discord && server.id == id)
            || self.rooms.iter().any(|room| {
                room.id == id && room.direct && !room.request && room.network == Network::Discord
            })
    }

    /// Cancella tutto going on in a DM or server, if it is.
    pub fn deleting_all(&self, id: &str) -> Option<&DeletingAll> {
        self.deleting_all.iter().find(|going| going.place == id)
    }

    /// A DM's or server's name, as its menu has it.
    pub(super) fn place_name(&self, id: &str) -> String {
        self.servers
            .iter()
            .find(|server| server.id == id)
            .map(|server| server.name.clone())
            .or_else(|| {
                self.rooms
                    .iter()
                    .find(|room| room.id == id)
                    .map(|room| room.name.clone())
            })
            .unwrap_or_default()
    }
}

impl Application {
    pub(super) fn ask_delete_all(&mut self, place: String) -> Vec<Effect> {
        if !self.state.may_delete_all(&place) || self.state.deleting_all(&place).is_some() {
            return vec![];
        }
        self.state.delete_all = Some(DeleteAllDialog {
            name: self.state.place_name(&place),
            server: self.state.servers.iter().any(|server| server.id == place),
            place,
        });
        vec![]
    }

    /// Starts deleting where the dialog asked about.
    pub(super) fn delete_all(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.state.delete_all.take() else {
            return vec![];
        };
        if !self.state.may_delete_all(&dialog.place)
            || self.state.deleting_all(&dialog.place).is_some()
        {
            return vec![];
        }
        self.state.notice = Some(format!("Delete all in {}: starting…", dialog.name));
        self.state.deleting_all.push(DeletingAll {
            place: dialog.place.clone(),
            name: dialog.name,
            deleted: 0,
            stopping: false,
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::DeleteAll {
                place: dialog.place,
            },
        ))]
    }

    pub(super) fn stop_delete_all(&mut self, place: String) -> Vec<Effect> {
        let Some(going) = self
            .state
            .deleting_all
            .iter_mut()
            .find(|going| going.place == place && !going.stopping)
        else {
            return vec![];
        };
        going.stopping = true;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::StopDeleteAll { place },
        ))]
    }

    /// Stops every deletion going on, Cancella tutto's, Backy Scanner's
    /// purge and Solo media's and Solo testo's runs, as the account they
    /// delete for goes: switched, signed out or unlinked. They used to go
    /// on deleting with the old account's login, with nothing on screen to
    /// stop them. The window lets go of them at once, as no word of them
    /// is for the account that follows.
    pub(super) fn stop_every_deletion(&mut self) -> Vec<Effect> {
        let mut effects: Vec<Effect> = self
            .state
            .deleting_all
            .iter()
            .map(|going| {
                Effect::Backend(Command::Discord(DiscordCommand::StopDeleteAll {
                    place: going.place.clone(),
                }))
            })
            .collect();
        if self
            .state
            .sent_purge
            .as_ref()
            .is_some_and(SentPurge::running)
        {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::StopPurgeSent,
            )));
        }
        effects.extend(
            self.state
                .auto_purge
                .chats
                .iter()
                .filter(|chat| chat.running)
                .map(|chat| {
                    Effect::Backend(Command::Discord(DiscordCommand::StopAutoPurge {
                        room: chat.room.clone(),
                    }))
                }),
        );
        // One the window has as ended may still be ending.
        if let Some(wipe) = &self.state.wipe_dms {
            wipe_dms::stop_now(&wipe.user, true);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::StopWipeDms {
                    user: wipe.user.clone(),
                    keep: true,
                },
            )));
        }
        effects.extend(self.forget_server_count());
        if let Some(run) = &self.state.wipe_servers.run {
            wipe_servers::stop_now(&run.user, true);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::StopWipeServers {
                    user: run.user.clone(),
                    keep: true,
                },
            )));
        }
        // Bulk Actions and the paced jobs would go on with that login too.
        if self
            .state
            .mass_actions
            .as_ref()
            .is_some_and(|dialog| dialog.running.is_some() || dialog.searching)
        {
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::StopMass)));
        }
        self.state.mass_actions = None;
        // Export Chat would go on reading with it, with no Stop on screen.
        if let Some(room) = self
            .state
            .exporting
            .as_ref()
            .map(|going| going.room.clone())
        {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::StopExport { room: room.clone() },
            )));
            self.chat_exported(room, 0, Some(crate::chat_export::ExportEnd::Stopped));
        }
        effects.extend(self.stop_all_paced());
        // A step waiting to be confirmed would wait for good.
        effects.extend(self.cancel_every_mfa());
        self.stop_deleting();
        // Until the account goes its snapshots still come, and would start
        // again the run just stopped.
        self.wipe_asked.clone_from(&self.state.discord_user);
        self.servers_asked.clone_from(&self.state.discord_user);
        // What it did, and the data package read, are the account's that goes.
        self.state.wipe_dms = None;
        self.state.wipe_servers = ServersWipe::default();
        self.state.dm_package.clear();
        effects
    }

    /// Ends every deletion going on, as no word of them can come: the
    /// backend stopped.
    pub(super) fn stop_deleting(&mut self) {
        let places: Vec<String> = self
            .state
            .deleting_all
            .iter()
            .map(|going| going.place.clone())
            .collect();
        for place in places {
            self.deleted_all(place, 0, true, Some(STOPPED.into()));
        }
        self.purged_sent(0, 0, true, Some(STOPPED.into()));
        self.auto_purge_stopped();
        self.wipe_stopped();
        self.servers_stopped();
    }

    pub(super) fn deleted_all(
        &mut self,
        place: String,
        deleted: u32,
        ended: bool,
        error: Option<String>,
    ) {
        let Some(at) = self
            .state
            .deleting_all
            .iter()
            .position(|going| going.place == place)
        else {
            return;
        };
        let going = &mut self.state.deleting_all[at];
        going.deleted = going.deleted.max(deleted);
        let (name, count, stopping) = (going.name.clone(), going.deleted, going.stopping);
        let messages = if count == 1 { "message" } else { "messages" };
        if !ended {
            self.state.notice = Some(format!("Delete all in {name}: {count} {messages} deleted…"));
            return;
        }
        self.state.deleting_all.remove(at);
        self.state.notice = Some(match error {
            Some(error) => {
                format!("Delete all in {name} stopped after {count} {messages}: {error}")
            }
            None if stopping => {
                format!("Delete all in {name} stopped: {count} {messages} deleted.")
            }
            None => format!("Delete all in {name} finished: {count} {messages} deleted."),
        });
    }
}

impl Application {
    /// Starts Backy Scanner's selective purge of `messages`, by channel
    /// and id, unless one is going on.
    pub(super) fn purge_sent(&mut self, messages: Vec<(String, String)>) -> Vec<Effect> {
        if messages.is_empty()
            || self
                .state
                .sent_purge
                .as_ref()
                .is_some_and(SentPurge::running)
        {
            return vec![];
        }
        self.state.sent_purge = Some(SentPurge {
            total: u32::try_from(messages.len()).unwrap_or(u32::MAX),
            ..SentPurge::default()
        });
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::PurgeSent { messages },
        ))]
    }

    pub(super) fn stop_purge_sent(&mut self) -> Vec<Effect> {
        let Some(purge) = self
            .state
            .sent_purge
            .as_mut()
            .filter(|purge| purge.running() && !purge.stopping)
        else {
            return vec![];
        };
        purge.stopping = true;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::StopPurgeSent,
        ))]
    }

    pub(super) fn purged_sent(
        &mut self,
        deleted: u32,
        skipped: u32,
        ended: bool,
        error: Option<String>,
    ) {
        let Some(purge) = self
            .state
            .sent_purge
            .as_mut()
            .filter(|purge| purge.running())
        else {
            return;
        };
        purge.deleted = purge.deleted.max(deleted);
        purge.skipped = purge.skipped.max(skipped);
        if ended {
            purge.ended = true;
            purge.error = error;
        }
    }
}
