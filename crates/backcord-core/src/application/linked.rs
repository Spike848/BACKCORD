//! Connections and Authorized Apps, Discord's settings pages BACKCORD
//! keeps under Activities & Authorizations: the accounts on other services
//! linked to the Discord account, each one's choices changed at once (put
//! back if Discord refuses), unlinked after asking; a new one linked on its
//! service's page in the browser, after which the list is read again as the
//! window comes back into focus, or as Discord tells of a change; the
//! servers a connection opens, joined; and the applications authorized, each
//! deauthorized after asking. Each list is read as its page shows. See
//! "Connections and authorized apps" in docs/discord/README.md.

use super::*;
use crate::chat::{
    AuthorizedApp, ConnectionSetting, LinkedAccount, LinkedAnswer, LinkedAsk, LinkedServer,
};
use backcord_discord::connections::{domain_of, handle_example};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";

/// What's typed can't be a domain.
const NOT_A_DOMAIN: &str = "Write a domain, such as example.org.";
/// Discord looked for a domain's proof and didn't find it.
const NOT_PROVED: &str =
    "Discord didn't find it yet. A new DNS record can take a few minutes: try again later.";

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

/// A connection being added, in its dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Adding {
    /// Every service, to pick one.
    Services,
    /// The handle of an account on a service with many servers.
    Handle { kind: String, typed: String },
    /// A domain, then the proof to put on it: in a DNS record or, with
    /// `by_file`, in a file on its website.
    Domain {
        typed: String,
        proof: Option<String>,
        by_file: bool,
    },
}

/// Connections and Authorized Apps, as their page shows them.
#[derive(Clone, Debug, Default)]
pub struct Linked {
    pub connections: Loaded<Vec<LinkedAccount>>,
    pub apps: Loaded<Vec<AuthorizedApp>>,
    /// The removal being asked about, before it's confirmed.
    pub asking: Option<Unlink>,
    /// The connection being added, in a dialog.
    pub adding: Option<Adding>,
    /// The connection's server being joined.
    pub joining: Option<String>,
    /// Waiting for Discord's answer to the dialog.
    pub busy: bool,
    /// Why what the dialog asked for failed.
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
    /// a revoked one again; its dialog first, for one that has one.
    Connect(String),
    /// Shows a dialog that adds a connection, or with none closes it.
    Add(Option<Adding>),
    /// Writes the dialog's handle or domain.
    Type(String),
    /// Goes on with what's written, or looks for the domain's proof.
    Next,
    /// From a domain's proof back to writing it.
    Back,
    /// Shows the proof as a file instead of a DNS record, or back.
    OtherWay,
    /// Joins a connection's server, by its [`LinkedServer::id`].
    Join(String),
    /// Asks before removing, or with none stops asking.
    Ask(Option<Unlink>),
    Confirm,
}

/// The preview's connections: a Steam account with details and a server to
/// join, and a GitHub one whose access was revoked.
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
            servers: vec![LinkedServer {
                id: "1".into(),
                server: "discord:1290000000000000001".into(),
                name: "Steam Players".into(),
                icon: None,
                account: "alice".into(),
            }],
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
            servers: vec![],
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
                linked.notice = None;
                linked.error = None;
                let typed = String::new();
                linked.adding = if kind == "domain" {
                    Some(Adding::Domain {
                        typed,
                        proof: None,
                        by_file: false,
                    })
                } else if handle_example(&kind).is_some() {
                    Some(Adding::Handle {
                        kind: kind.clone(),
                        typed,
                    })
                } else {
                    None
                };
                if linked.adding.is_some() {
                    return vec![];
                }
                if preview {
                    linked.notice = Some(PREVIEW.into());
                    return vec![];
                }
                ask(LinkedAsk::Connect { kind, handle: None })
            }
            LinkedInput::Add(adding) => {
                if !linked.busy {
                    linked.adding = adding;
                    linked.error = None;
                }
                vec![]
            }
            LinkedInput::Type(words) => {
                if let Some(
                    Adding::Handle { typed, .. }
                    | Adding::Domain {
                        typed, proof: None, ..
                    },
                ) = &mut linked.adding
                    && !linked.busy
                {
                    *typed = words;
                    linked.error = None;
                }
                vec![]
            }
            LinkedInput::Next => {
                if linked.busy {
                    return vec![];
                }
                let asking = match &mut linked.adding {
                    Some(Adding::Handle { kind, typed }) => {
                        let handle = typed.trim();
                        if handle.is_empty() {
                            return vec![];
                        }
                        LinkedAsk::Connect {
                            kind: kind.clone(),
                            handle: Some(handle.to_owned()),
                        }
                    }
                    Some(Adding::Domain { typed, .. }) => {
                        let Some(domain) = domain_of(typed) else {
                            if !typed.trim().is_empty() {
                                linked.error = Some(NOT_A_DOMAIN.into());
                            }
                            return vec![];
                        };
                        typed.clone_from(&domain);
                        LinkedAsk::Domain(domain)
                    }
                    Some(Adding::Services) | None => return vec![],
                };
                if preview {
                    linked.error = Some(PREVIEW.into());
                    return vec![];
                }
                linked.busy = true;
                linked.error = None;
                ask(asking)
            }
            LinkedInput::Back => {
                if let Some(Adding::Domain { proof, .. }) = &mut linked.adding
                    && !linked.busy
                {
                    *proof = None;
                    linked.error = None;
                }
                vec![]
            }
            LinkedInput::OtherWay => {
                if let Some(Adding::Domain { by_file, .. }) = &mut linked.adding {
                    *by_file = !*by_file;
                    linked.error = None;
                }
                vec![]
            }
            LinkedInput::Join(id) => {
                if preview {
                    linked.notice = Some(PREVIEW.into());
                    return vec![];
                }
                if linked.joining.is_some() {
                    return vec![];
                }
                linked.notice = None;
                linked.joining = Some(id.clone());
                ask(LinkedAsk::Join(id))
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
            // Only a list the page read is kept up to date.
            LinkedAnswer::Listed(found) => {
                if let Some(list) = linked.connections.value.as_mut() {
                    *list = found;
                }
            }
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
            LinkedAnswer::Connect { kind, result } => {
                // Its handle's dialog waits for it, or the page's button.
                let dialog = linked.busy
                    && matches!(&linked.adding, Some(Adding::Handle { kind: asked, .. }) if *asked == kind);
                if dialog {
                    linked.busy = false;
                }
                match result {
                    Ok(page) => {
                        if dialog {
                            linked.adding = None;
                        }
                        linked.connecting = Some(kind);
                        return vec![Effect::OpenPage(page)];
                    }
                    Err(error) if dialog => linked.error = Some(error),
                    Err(error) => linked.notice = Some(error),
                }
            }
            LinkedAnswer::Domain(result) => {
                linked.busy = false;
                match result {
                    Ok(None) => {
                        linked.adding = None;
                        return self.linked_input(LinkedInput::LoadConnections);
                    }
                    Ok(Some(found)) => {
                        if let Some(Adding::Domain { proof, .. }) = &mut linked.adding
                            && proof.replace(found).is_some()
                        {
                            linked.error = Some(NOT_PROVED.into());
                        }
                    }
                    Err(error) => linked.error = Some(error),
                }
            }
            LinkedAnswer::Joined { id, result } => {
                if linked.joining.as_ref() == Some(&id) {
                    linked.joining = None;
                }
                if let Err(error) = result {
                    linked.notice = Some(error);
                }
            }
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
