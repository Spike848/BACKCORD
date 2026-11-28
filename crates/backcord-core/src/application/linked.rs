//! Connections and Authorized Apps, Discord's settings pages BACKCORD
//! keeps under Activities & Authorizations: the accounts on other services
//! linked to the Discord account, each one's choices changed at once (put
//! back if Discord refuses), unlinked after asking; a new one linked on its
//! service's page in the browser, after which the list is read again as the
//! window comes back into focus; and the applications authorized, each
//! deauthorized after asking. Each list is read as its page shows. See
//! "Connections and authorized apps" in docs/discord/README.md.

use super::*;
use crate::chat::{AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedAnswer, LinkedAsk};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";

/// What removing removes, asked about before it's done: a connection by
/// its service and id, or an authorization by its id; with the name the
/// question says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unlink {
    Connection {
        kind: String,
        id: String,
        name: String,
    },
    App {
        id: String,
        name: String,
    },
}

/// Connections and Authorized Apps, as their pages show them.
#[derive(Clone, Debug, Default)]
pub struct Linked {
    pub connections: Loaded<Vec<LinkedAccount>>,
    pub apps: Loaded<Vec<AuthorizedApp>>,
    /// The removal being asked about, before it's confirmed.
    pub asking: Option<Unlink>,
    /// Waiting for Discord to remove it.
    pub busy: bool,
    /// Why the removal asked about failed, in its dialog.
    pub error: Option<String>,
    /// Why a change or linking failed, on the page.
    pub notice: Option<String>,
    /// The service whose page opened in the browser to link an account:
    /// the list is read again once the window has the focus back.
    pub connecting: Option<String>,
}

/// Something done on Connections or Authorized Apps.
#[derive(Clone, Debug)]
pub enum LinkedInput {
    /// The page showed, or Refresh or Retry was pressed: the list is read
    /// again.
    LoadConnections,
    LoadApps,
    /// Turns one of a connection's choices on or off.
    Set {
        kind: String,
        id: String,
        setting: ConnectionSetting,
        on: bool,
    },
    /// Opens the page of a service that links an account of it, or links
    /// a revoked one again.
    Connect(String),
    /// Asks before removing, or with none stops asking.
    Ask(Option<Unlink>),
    Confirm,
}

/// The preview's connections: a Steam account with details, and a GitHub
/// one whose access was revoked.
fn preview_connections() -> Vec<LinkedAccount> {
    vec![
        LinkedAccount {
            kind: "steam".into(),
            id: "76561198000000000".into(),
            name: "alice".into(),
            verified: true,
            revoked: false,
            visible: true,
            metadata_visible: Some(true),
            show_activity: Some(true),
            friend_sync: Some(false),
        },
        LinkedAccount {
            kind: "github".into(),
            id: "1".into(),
            name: "alice-gh".into(),
            verified: true,
            revoked: true,
            visible: false,
            metadata_visible: None,
            show_activity: None,
            friend_sync: None,
        },
    ]
}

/// The preview's authorized app.
fn preview_apps() -> Vec<AuthorizedApp> {
    vec![AuthorizedApp {
        id: "1300000000000000000".into(),
        name: "Statbot".into(),
        description: Some("Server statistics and leaderboards.".into()),
        icon: None,
        scopes: vec!["identify".into(), "guilds".into()],
        // 2024-10-25.
        authorized: Some(1_729_820_000_000),
    }]
}

fn ask(ask: LinkedAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Linked(
        ask,
    )))]
}

impl Application {
    pub(super) fn linked_input(&mut self, input: LinkedInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let linked = &mut self.state.linked;
        match input {
            LinkedInput::LoadConnections => {
                if preview {
                    linked
                        .connections
                        .value
                        .get_or_insert_with(preview_connections);
                    return vec![];
                }
                if !linked.connections.start() {
                    return vec![];
                }
                ask(LinkedAsk::Connections)
            }
            LinkedInput::LoadApps => {
                if preview {
                    linked.apps.value.get_or_insert_with(preview_apps);
                    return vec![];
                }
                if !linked.apps.start() {
                    return vec![];
                }
                ask(LinkedAsk::Apps)
            }
            LinkedInput::Set {
                kind,
                id,
                setting,
                on,
            } => {
                let Some(found) = linked
                    .connections
                    .value
                    .iter_mut()
                    .flatten()
                    .find(|found| found.kind == kind && found.id == id)
                else {
                    return vec![];
                };
                // It shows changed at once, as Discord's client does.
                found.set(setting, on);
                linked.notice = None;
                if preview {
                    return vec![];
                }
                ask(LinkedAsk::Set {
                    kind,
                    id,
                    setting,
                    on,
                })
            }
            LinkedInput::Connect(kind) => {
                if preview {
                    linked.notice = Some(PREVIEW.into());
                    return vec![];
                }
                linked.notice = None;
                ask(LinkedAsk::Connect(kind))
            }
            LinkedInput::Ask(asking) => {
                if !linked.busy {
                    linked.asking = asking;
                    linked.error = None;
                }
                vec![]
            }
            LinkedInput::Confirm => {
                let Some(asking) = linked.asking.clone().filter(|_| !linked.busy) else {
                    return vec![];
                };
                if preview {
                    linked.error = Some(PREVIEW.into());
                    return vec![];
                }
                linked.busy = true;
                linked.error = None;
                ask(match asking {
                    Unlink::Connection { kind, id, .. } => LinkedAsk::Disconnect { kind, id },
                    Unlink::App { id, .. } => LinkedAsk::Deauthorize(id),
                })
            }
        }
    }

    /// The window has the focus back: after a service's page opened to
    /// link an account, the connections are read again.
    pub(super) fn linked_refocused(&mut self, focused: bool) -> Vec<Effect> {
        if !focused || self.state.linked.connecting.take().is_none() {
            return vec![];
        }
        self.linked_input(LinkedInput::LoadConnections)
    }

    pub(super) fn linked_answered(&mut self, answer: LinkedAnswer) -> Vec<Effect> {
        let linked = &mut self.state.linked;
        match answer {
            LinkedAnswer::Connections(result) => linked.connections.finish(result),
            LinkedAnswer::Set {
                kind,
                id,
                setting,
                on,
                result,
            } => {
                let Some(found) = linked
                    .connections
                    .value
                    .iter_mut()
                    .flatten()
                    .find(|found| found.kind == kind && found.id == id)
                else {
                    return vec![];
                };
                match result {
                    Ok(changed) => *found = changed,
                    Err(error) => {
                        // Put back as it was, unless changed again since.
                        if found.on(setting) == on {
                            found.set(setting, !on);
                        }
                        linked.notice = Some(error);
                    }
                }
            }
            LinkedAnswer::Disconnected { kind, id, result } => {
                linked.busy = false;
                match result {
                    Ok(()) => {
                        linked.asking = None;
                        if let Some(list) = linked.connections.value.as_mut() {
                            list.retain(|found| !(found.kind == kind && found.id == id));
                        }
                    }
                    Err(error) => linked.error = Some(error),
                }
            }
            LinkedAnswer::Connect { kind, result } => match result {
                Ok(page) => {
                    linked.connecting = Some(kind);
                    return vec![Effect::OpenPage(page)];
                }
                Err(error) => linked.notice = Some(error),
            },
            LinkedAnswer::Apps(result) => linked.apps.finish(result),
            LinkedAnswer::Deauthorized { id, result } => {
                linked.busy = false;
                match result {
                    Ok(()) => {
                        linked.asking = None;
                        if let Some(list) = linked.apps.value.as_mut() {
                            list.retain(|app| app.id != id);
                        }
                    }
                    Err(error) => linked.error = Some(error),
                }
            }
        }
        vec![]
    }
}
