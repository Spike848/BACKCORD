//! Bulk Actions, in Plugins: close every DM, ignore every incoming friend
//! request, or leave the servers ticked, all at once. Discord gets them one
//! at a time, a little apart, so it doesn't refuse them for coming too
//! fast; [`Event::MassDone`] says how many it took.

use super::*;

/// Something done at once to many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MassStep {
    /// Close a one-to-one DM, by its room id.
    CloseDm(String),
    /// Ignore a friend request, by the user's id.
    IgnoreRequest(String),
    /// Leave a server, by its id.
    LeaveServer(String),
    /// Send a friend request, by the user's id.
    AddFriend(String),
    /// Delete every message this account wrote in a DM, by its channel id,
    /// open or not.
    WipeDm(String),
}

/// What Bulk Actions does: the whole of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MassKind {
    CloseDms,
    IgnoreRequests,
    LeaveServers,
    /// Wipe this account's messages in the closed DMs a data package listed.
    WipeDms,
    /// Send friend requests to those a file listed.
    AddFriends,
}

/// Bulk Actions' dialog, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MassActions {
    /// The one-to-one DMs that may be closed, by room id.
    pub dms: Vec<String>,
    /// The incoming friend requests, by user id.
    pub requests: Vec<String>,
    /// The servers this account may leave, those it owns aside: id and name.
    pub servers: Vec<(String, String)>,
    /// The servers ticked, by id.
    pub picked: Vec<String>,
    /// The kind pressed once, which a second press carries out.
    pub confirm: Option<MassKind>,
    /// How many steps are going on, while they do.
    pub running: Option<usize>,
    /// How the last went: done, then failed.
    pub ended: Option<(usize, usize)>,
    /// The closed DMs a data package listed, by channel id.
    pub package: Option<Vec<String>>,
    /// Those a file listed who aren't friends yet, by user id.
    pub to_add: Vec<String>,
    /// Searching those DMs: the words, whether it's going on, what it found.
    pub query: String,
    pub searching: bool,
    pub found: Vec<ClosedHit>,
    /// The search ended, and how many of the DMs it couldn't look in: one
    /// Discord hasn't indexed yet isn't one without such words.
    pub searched: bool,
    pub missed: usize,
}

/// A message found in a closed DM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedHit {
    pub channel: String,
    pub id: String,
    pub author: String,
    pub content: String,
    /// When it was sent, in Unix milliseconds.
    pub at: u64,
}

/// Something done in Bulk Actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MassInput {
    Open,
    Close,
    /// A server ticked or unticked, by its id.
    Pick(String),
    /// Every server ticked, or none.
    All(bool),
    /// A kind pressed: the first time asks, the second does it.
    Run(MassKind),
    /// The users a file listed, by id, to send friend requests to once
    /// [`MassKind::AddFriends`] is pressed.
    AddFriends(Vec<String>),
    /// Stop what is going on; what was done stays done.
    Stop,
    /// A data package's DMs and groups.
    Package(Vec<crate::data_package::PackageDm>),
    /// The words to look for in the closed DMs, as typed.
    Query(String),
    /// Look for them.
    Search,
}

/// The Discord user ids in `text`, as a friends list saved by Bulk
/// Actions or any list has them: runs of 17 to 20 digits, each once.
pub fn user_ids_in(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for run in text.split(|c: char| !c.is_ascii_digit()) {
        if (17..=20).contains(&run.len()) && !found.iter().any(|known| known == run) {
            found.push(run.to_owned());
        }
    }
    found
}

impl Application {
    pub(super) fn mass_actions(&mut self, input: MassInput) -> Vec<Effect> {
        if input == MassInput::Open {
            let running = self
                .state
                .mass_actions
                .as_ref()
                .and_then(|dialog| dialog.running);
            let ended = self
                .state
                .mass_actions
                .as_ref()
                .and_then(|dialog| dialog.ended);
            let mut dialog = self.mass_targets();
            dialog.running = running;
            dialog.ended = ended;
            self.state.mass_actions = Some(dialog);
            return vec![];
        }
        let Some(dialog) = self.state.mass_actions.as_mut() else {
            return vec![];
        };
        match input {
            MassInput::Open => {}
            MassInput::Package(channels) => {
                let open: Vec<&str> = self
                    .state
                    .rooms
                    .iter()
                    .filter(|room| room.direct && room.network == Network::Discord)
                    .filter_map(|room| {
                        crate::discord::parse_room(&room.id).map(|(_, channel)| channel)
                    })
                    .collect();
                let closed: Vec<String> = channels
                    .iter()
                    .map(|dm| dm.channel.clone())
                    .filter(|channel| !open.contains(&channel.as_str()))
                    .collect();
                self.state.dm_package = channels;
                if let Some(dialog) = self.state.mass_actions.as_mut() {
                    dialog.package = Some(closed);
                    dialog.confirm = None;
                }
            }
            MassInput::Query(query) => {
                dialog.query = query;
                dialog.searched = false;
            }
            MassInput::Search => {
                let query = dialog.query.trim().to_owned();
                let channels = dialog.package.clone().unwrap_or_default();
                if dialog.searching || query.is_empty() || channels.is_empty() {
                    return vec![];
                }
                dialog.searching = true;
                dialog.found.clear();
                dialog.searched = false;
                dialog.missed = 0;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SearchClosed { channels, query },
                ))];
            }
            MassInput::AddFriends(users) => {
                if dialog.running.is_some() {
                    return vec![];
                }
                let known: Vec<String> = self
                    .state
                    .friends
                    .iter()
                    .map(|friend| friend.id.clone())
                    .collect();
                dialog.to_add = users
                    .into_iter()
                    .filter(|user| !known.contains(user))
                    .collect();
                dialog.confirm = None;
                if dialog.to_add.is_empty() {
                    dialog.ended = Some((0, 0));
                }
            }
            MassInput::Stop => {
                if dialog.running.take().is_some() {
                    return vec![Effect::Backend(Command::Discord(DiscordCommand::StopMass))];
                }
            }
            MassInput::Close => {
                if dialog.running.is_none() {
                    // A search still going stops: what it finds would go in
                    // the next one's list.
                    let searching = dialog.searching;
                    self.state.mass_actions = None;
                    if searching {
                        return vec![Effect::Backend(Command::Discord(DiscordCommand::StopMass))];
                    }
                }
            }
            MassInput::Pick(server) => {
                if let Some(at) = dialog.picked.iter().position(|picked| *picked == server) {
                    dialog.picked.remove(at);
                } else if dialog.servers.iter().any(|(id, _)| *id == server) {
                    dialog.picked.push(server);
                }
                dialog.confirm = None;
            }
            MassInput::All(all) => {
                dialog.picked = if all {
                    dialog.servers.iter().map(|(id, _)| id.clone()).collect()
                } else {
                    Vec::new()
                };
                dialog.confirm = None;
            }
            MassInput::Run(kind) => {
                if dialog.running.is_some() {
                    return vec![];
                }
                if dialog.confirm != Some(kind) {
                    dialog.confirm = Some(kind);
                    return vec![];
                }
                dialog.confirm = None;
                let steps: Vec<MassStep> = match kind {
                    MassKind::CloseDms => {
                        dialog.dms.iter().cloned().map(MassStep::CloseDm).collect()
                    }
                    MassKind::IgnoreRequests => dialog
                        .requests
                        .iter()
                        .cloned()
                        .map(MassStep::IgnoreRequest)
                        .collect(),
                    MassKind::LeaveServers => dialog
                        .picked
                        .iter()
                        .cloned()
                        .map(MassStep::LeaveServer)
                        .collect(),
                    MassKind::WipeDms => dialog
                        .package
                        .take()
                        .unwrap_or_default()
                        .into_iter()
                        .map(MassStep::WipeDm)
                        .collect(),
                    MassKind::AddFriends => std::mem::take(&mut dialog.to_add)
                        .into_iter()
                        .map(MassStep::AddFriend)
                        .collect(),
                };
                if steps.is_empty() {
                    return vec![];
                }
                dialog.running = Some(steps.len());
                dialog.ended = None;
                if kind == MassKind::LeaveServers {
                    dialog.picked.clear();
                }
                if self.state.preview {
                    let done = steps.len();
                    self.mass_done(done, 0);
                    return vec![];
                }
                return vec![Effect::Backend(Command::Discord(DiscordCommand::Mass {
                    steps,
                }))];
            }
        }
        vec![]
    }

    /// Some of what searching the closed DMs found, how many more of them it
    /// couldn't look in, and whether it ended.
    pub(super) fn closed_found(&mut self, hits: Vec<ClosedHit>, missed: usize, ended: bool) {
        if let Some(dialog) = self.state.mass_actions.as_mut() {
            dialog.found.extend(hits);
            dialog.missed += missed;
            if ended {
                dialog.searching = false;
                dialog.searched = true;
            }
        }
    }

    /// The steps went: the dialog says how many, and lists what's left.
    pub(super) fn mass_done(&mut self, done: usize, failed: usize) {
        let open = self.state.mass_actions.is_some();
        self.state.notice = Some(if failed == 0 {
            format!("Bulk Actions: {done} done")
        } else {
            format!("Bulk Actions: {done} done, {failed} failed")
        });
        if open {
            let mut dialog = self.mass_targets();
            if let Some(was) = self.state.mass_actions.take() {
                dialog.package = was.package;
                dialog.query = was.query;
                dialog.searching = was.searching;
                dialog.found = was.found;
                dialog.searched = was.searched;
                dialog.missed = was.missed;
            }
            dialog.ended = Some((done, failed));
            self.state.mass_actions = Some(dialog);
        }
    }

    /// No word of the steps going on can come: the backend refused them
    /// or stopped. The dialog lets go of them, counting them failed, as
    /// nothing says how many went, and lists what's left; it used to stay
    /// running, with its buttons off and Close refused, for good.
    pub(super) fn mass_stopped(&mut self) {
        let Some(running) = self
            .state
            .mass_actions
            .as_ref()
            .and_then(|dialog| dialog.running)
        else {
            return;
        };
        self.mass_done(0, running);
    }

    /// What Bulk Actions may act on now.
    fn mass_targets(&self) -> MassActions {
        let dms = self
            .state
            .rooms
            .iter()
            .filter(|room| room.network == Network::Discord)
            .filter(|room| {
                self.state
                    .menu_choices(&room.id)
                    .contains(&MenuChoice::CloseDm)
            })
            .map(|room| room.id.clone())
            .collect();
        let requests = self
            .state
            .friend_requests
            .iter()
            .filter(|request| request.incoming)
            .map(|request| request.id.clone())
            .collect();
        let servers = self
            .state
            .servers
            .iter()
            .filter(|server| {
                self.menu_choices(&server.id)
                    .contains(&MenuChoice::LeaveServer)
            })
            .map(|server| (server.id.clone(), server.name.clone()))
            .collect();
        MassActions {
            dms,
            requests,
            servers,
            ..MassActions::default()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_user_ids_once() {
        let text =
            "id,name\n123456789012345678,\"Ann\"\n123456789012345678\n42,x 98765432109876543210";
        assert_eq!(
            super::user_ids_in(text),
            ["123456789012345678", "98765432109876543210"]
        );
    }
}
