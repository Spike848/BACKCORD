//! Integrations' Webhooks, as Discord's server settings list them: each
//! webhook with who made it and when, and New Webhook; opening one shows
//! its avatar, name and channel, Copy Webhook URL and Delete Webhook, and
//! Save Changes once one changed. In a server's settings, Channels Followed
//! lists the announcement channels followed, each with Unfollow, and Bots
//! and Apps the apps added, each with its permissions and Remove App. See
//! "Webhooks" in docs/discord/server-settings.md.

use crate::{
    application::profile_editor::PictureEdit,
    chat::{ServerApp, Webhook, WebhooksAction},
};

use super::command_permissions::{CommandInput, CommandPerms};

/// The names Discord's client gives new webhooks, one after the other.
pub const WEBHOOK_NAMES: [&str; 2] = ["Captain Hook", "Spidey Bot"];

/// Discord's limit on a webhook's name.
pub const WEBHOOK_NAME_LIMIT: usize = 80;

/// A part of a server's Integrations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntegrationsTab {
    Webhooks,
    /// Channels Followed: the webhooks announcement channels post with.
    Followed,
    /// The first page: the other two's rows over Bots and Apps.
    #[default]
    Apps,
}

/// Something done on Webhooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebhookInput {
    Tab(IntegrationsTab),
    /// Filters the apps by name.
    SearchApps(String),
    /// Opens an app, by its integration's id, or closes it when it's open.
    OpenApp(String),
    /// Remove App on the open app, which asks first.
    RemoveApp,
    /// Something done on the open app's Command Permissions.
    Command(CommandInput),
    /// New Webhook.
    Create,
    /// Opens a webhook, by id, or closes it when it's open.
    Open(String),
    Name(String),
    /// The channel it posts in, by Discord id.
    Channel(String),
    Save,
    /// Delete Webhook asks first; Confirm deletes, Cancel doesn't.
    Delete,
    Confirm,
    Cancel,
}

/// The open webhook's draft.
#[derive(Clone, Debug)]
pub struct WebhookDraft {
    pub id: String,
    pub name: String,
    pub channel: String,
    pub avatar: PictureEdit,
}

impl WebhookDraft {
    /// A webhook as Discord has it.
    fn new(hook: &Webhook) -> Self {
        Self {
            id: hook.id.clone(),
            name: hook.name.clone(),
            channel: hook.channel.clone(),
            avatar: PictureEdit::Keep,
        }
    }
}

/// Webhooks, as fetched.
#[derive(Clone, Debug, Default)]
pub struct WebhooksPage {
    pub webhooks: Vec<Webhook>,
    pub open: Option<WebhookDraft>,
    /// Delete Webhook's (or Unfollow's) question is showing.
    pub deleting: bool,
    pub tab: IntegrationsTab,
    /// The apps added to the server, once Discord has listed them, which
    /// takes Manage Server.
    pub apps: Option<Vec<ServerApp>>,
    /// What the apps are filtered by.
    pub app_search: String,
    /// The open app, by its integration's id.
    pub open_app: Option<String>,
    /// Remove App's question is showing.
    pub removing: bool,
    /// The open app's commands and who may use them, for an account that
    /// may set that.
    pub commands: Option<Box<CommandPerms>>,
    /// Discord is taking a change.
    pub busy: bool,
    /// The change is New Webhook, which opens once it's listed.
    pub creating: bool,
    pub error: Option<String>,
}

impl WebhooksPage {
    pub fn new(webhooks: Vec<Webhook>) -> Self {
        Self {
            webhooks,
            ..Self::default()
        }
    }

    /// The open webhook as Discord has it.
    pub fn opened(&self) -> Option<&Webhook> {
        let open = self.open.as_ref()?;
        self.webhooks.iter().find(|hook| hook.id == open.id)
    }

    /// The open app, as Discord has it.
    pub fn opened_app(&self) -> Option<&ServerApp> {
        let id = self.open_app.as_ref()?;
        self.apps.iter().flatten().find(|app| app.id == *id)
    }

    /// The apps whose names hold what's searched.
    pub fn listed_apps(&self) -> impl Iterator<Item = &ServerApp> {
        let query = self.app_search.trim().to_lowercase();
        self.apps
            .iter()
            .flatten()
            .filter(move |app| query.is_empty() || app.name.to_lowercase().contains(&query))
    }

    /// Takes in the apps Discord listed; the open one stays open while
    /// it's still there. The list comes unasked as the page opens, so it
    /// ends only the wait for Remove App.
    pub(in crate::application) fn apps_loaded(&mut self, result: Result<Vec<ServerApp>, String>) {
        if self.removing {
            self.busy = false;
        }
        self.removing = false;
        match result {
            Ok(apps) => {
                if !apps
                    .iter()
                    .any(|app| self.open_app.as_ref() == Some(&app.id))
                {
                    self.open_app = None;
                }
                self.apps = Some(apps);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Whether the open webhook's draft differs from what Discord has.
    pub(in crate::application) fn edited(&self) -> bool {
        self.open
            .as_ref()
            .zip(self.opened())
            .is_some_and(|(draft, hook)| {
                // Spaces Discord keeps around a name are no change.
                draft.name.trim() != hook.name.trim()
                    || draft.channel != hook.channel
                    || !matches!(draft.avatar, PictureEdit::Keep)
            })
    }

    /// The open webhook's change, once it differs and may be saved: only
    /// what differs, so what was changed elsewhere meanwhile stays.
    pub fn change(&self) -> Option<WebhooksAction> {
        let draft = self.open.as_ref()?;
        let hook = self.opened()?;
        let name = draft.name.trim();
        let valid = !name.is_empty() && name.chars().count() <= WEBHOOK_NAME_LIMIT;
        let avatar = match &draft.avatar {
            PictureEdit::Keep => None,
            PictureEdit::Reset => Some(None),
            PictureEdit::New(picked) => Some(Some((picked.mime, picked.data.clone()))),
        };
        (valid && self.edited()).then(|| WebhooksAction::Edit {
            id: draft.id.clone(),
            name: (name != hook.name.trim()).then(|| name.to_owned()),
            channel: (draft.channel != hook.channel).then(|| draft.channel.clone()),
            avatar,
        })
    }

    /// What Discord's client would call a new one.
    pub fn next_name(&self) -> &'static str {
        WEBHOOK_NAMES[self.webhooks.len() % WEBHOOK_NAMES.len()]
    }

    /// Takes in what does with the list; the open one stays open while it's
    /// still there, with its draft as Discord now has it.
    pub(in crate::application) fn loaded(&mut self, result: Result<Vec<Webhook>, String>) {
        self.busy = false;
        self.deleting = false;
        let creating = std::mem::take(&mut self.creating);
        match result {
            Ok(webhooks) => {
                let before: Vec<String> =
                    self.webhooks.iter().map(|hook| hook.id.clone()).collect();
                self.webhooks = webhooks;
                self.error = None;
                // A new one opens, as Discord's does; one somebody else
                // made meanwhile doesn't.
                let made = self
                    .webhooks
                    .iter()
                    .rev()
                    .find(|hook| creating && !before.contains(&hook.id))
                    .map(|hook| hook.id.clone());
                let id = made.or_else(|| self.open.as_ref().map(|open| open.id.clone()));
                self.open = id.and_then(|id| {
                    self.webhooks
                        .iter()
                        .find(|hook| hook.id == id)
                        .map(WebhookDraft::new)
                });
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Takes in the list as it now stands, changed elsewhere: nothing opens
    /// or closes, but a webhook deleted. The draft keeps what was written
    /// in it, and takes the rest anew.
    pub(in crate::application) fn follow(&mut self, webhooks: Vec<Webhook>) {
        let was = self.opened().cloned();
        self.webhooks = webhooks;
        let now = self.opened().cloned();
        let Some(now) = now else {
            self.open = None;
            self.deleting = false;
            return;
        };
        if let Some((draft, was)) = self.open.as_mut().zip(was) {
            if draft.name == was.name {
                draft.name = now.name;
            }
            if draft.channel == was.channel {
                draft.channel = now.channel;
            }
        }
    }

    /// Takes in a webhook just made, without the list Discord didn't send.
    pub(in crate::application) fn made(&mut self, hook: Webhook) {
        let mut webhooks = self.webhooks.clone();
        if !webhooks.iter().any(|known| known.id == hook.id) {
            webhooks.push(hook);
        }
        self.creating = true;
        self.loaded(Ok(webhooks));
    }

    /// What an input asks of Discord, given the channel a new one posts in.
    pub(in crate::application) fn input(
        &mut self,
        input: WebhookInput,
        first_channel: Option<String>,
    ) -> Option<WebhooksAction> {
        if self.busy {
            return None;
        }
        match input {
            WebhookInput::Tab(tab) => {
                self.tab = tab;
                self.open = None;
                self.open_app = None;
                self.commands = None;
                self.error = None;
            }
            WebhookInput::SearchApps(text) => self.app_search = text,
            WebhookInput::OpenApp(id) => {
                self.open_app = (self.open_app.as_ref() != Some(&id)).then_some(id);
                self.commands = None;
                self.removing = false;
                self.error = None;
            }
            WebhookInput::RemoveApp => self.removing = self.opened_app().is_some(),
            // Command Permissions has its own state and context; see
            // `Application::webhook_input`.
            WebhookInput::Command(_) => {}
            WebhookInput::Create => {
                let channel = first_channel?;
                self.busy = true;
                self.creating = true;
                // It opens on Webhooks' own page.
                self.tab = IntegrationsTab::Webhooks;
                return Some(WebhooksAction::Create {
                    channel,
                    name: self.next_name().to_owned(),
                });
            }
            WebhookInput::Open(id) => {
                if self.open.as_ref().is_some_and(|open| open.id == id) {
                    self.open = None;
                } else if let Some(hook) = self.webhooks.iter().find(|hook| hook.id == id) {
                    self.open = Some(WebhookDraft::new(hook));
                }
                self.deleting = false;
                self.error = None;
            }
            WebhookInput::Name(name) => {
                if let Some(open) = &mut self.open {
                    open.name = name;
                }
            }
            WebhookInput::Channel(channel) => {
                if let Some(open) = &mut self.open {
                    open.channel = channel;
                }
            }
            WebhookInput::Save => {
                let change = self.change()?;
                self.busy = true;
                return Some(change);
            }
            WebhookInput::Delete => self.deleting = self.open.is_some(),
            WebhookInput::Confirm if self.removing => {
                let id = self.opened_app()?.id.clone();
                self.busy = true;
                return Some(WebhooksAction::RemoveApp(id));
            }
            WebhookInput::Confirm => {
                let id = self.open.as_ref().filter(|_| self.deleting)?.id.clone();
                self.busy = true;
                return Some(WebhooksAction::Delete(id));
            }
            WebhookInput::Cancel => {
                self.deleting = false;
                self.removing = false;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(id: &str, name: &str) -> Webhook {
        Webhook {
            id: id.into(),
            name: name.into(),
            channel: "12".into(),
            kind: 1,
            ..Default::default()
        }
    }

    #[test]
    fn a_webhook_opens_changes_and_is_deleted() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook")]);
        assert_eq!(
            page.input(WebhookInput::Create, Some("12".into())),
            Some(WebhooksAction::Create {
                channel: "12".into(),
                name: "Spidey Bot".into()
            })
        );
        assert_eq!(
            page.input(WebhookInput::Create, Some("12".into())),
            None,
            "busy"
        );
        page.loaded(Ok(vec![hook("1", "Captain Hook"), hook("2", "Spidey Bot")]));
        assert_eq!(page.open.as_ref().unwrap().id, "2", "the new one opens");
        page.input(WebhookInput::Name("  ".into()), None);
        assert_eq!(page.change(), None, "a name is needed");
        page.input(WebhookInput::Name("Deploys".into()), None);
        page.input(WebhookInput::Channel("13".into()), None);
        assert_eq!(
            page.input(WebhookInput::Save, None),
            Some(WebhooksAction::Edit {
                id: "2".into(),
                name: Some("Deploys".into()),
                channel: Some("13".into()),
                avatar: None,
            })
        );
        page.loaded(Err("no".into()));
        assert_eq!(page.error.as_deref(), Some("no"));
        page.input(WebhookInput::Delete, None);
        assert!(page.deleting);
        assert_eq!(
            page.input(WebhookInput::Confirm, None),
            Some(WebhooksAction::Delete("2".into()))
        );
        page.loaded(Ok(vec![hook("1", "Captain Hook")]));
        assert!(page.open.is_none() && !page.deleting);
    }

    #[test]
    fn a_webhook_made_elsewhere_doesnt_open_after_a_save() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook")]);
        page.input(WebhookInput::Open("1".into()), None);
        page.input(WebhookInput::Name("Deploys".into()), None);
        assert!(page.input(WebhookInput::Save, None).is_some());
        page.loaded(Ok(vec![hook("1", "Deploys"), hook("2", "Someone's")]));
        assert_eq!(page.open.as_ref().unwrap().id, "1");
    }

    #[test]
    fn webhooks_changed_elsewhere_keep_the_draft_written() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook")]);
        page.input(WebhookInput::Open("1".into()), None);
        page.input(WebhookInput::Name("Deploys".into()), None);
        let moved = Webhook {
            channel: "13".into(),
            ..hook("1", "Spidey Bot")
        };
        page.follow(vec![moved, hook("2", "Someone's")]);
        let open = page.open.as_ref().unwrap();
        assert_eq!((open.id.as_str(), open.name.as_str()), ("1", "Deploys"));
        assert_eq!(open.channel, "13", "not written here");
        assert_eq!(
            page.change(),
            Some(WebhooksAction::Edit {
                id: "1".into(),
                name: Some("Deploys".into()),
                channel: None,
                avatar: None,
            })
        );
        page.input(WebhookInput::Delete, None);
        page.follow(vec![hook("2", "Someone's")]);
        assert!(page.open.is_none() && !page.deleting);
    }

    #[test]
    fn a_webhook_made_without_a_list_joins_those_known_and_opens() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook")]);
        page.input(WebhookInput::Create, Some("12".into()));
        page.made(hook("2", "Spidey Bot"));
        assert!(!page.busy && page.error.is_none());
        assert_eq!(page.webhooks.len(), 2);
        assert_eq!(page.open.as_ref().unwrap().id, "2");
    }

    #[test]
    fn a_webhooks_avatar_is_changed_or_removed_with_the_rest() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook")]);
        page.input(WebhookInput::Open("1".into()), None);
        assert_eq!(page.change(), None);
        page.open.as_mut().unwrap().avatar = PictureEdit::Reset;
        assert!(matches!(
            page.change(),
            Some(WebhooksAction::Edit {
                name: None,
                channel: None,
                avatar: Some(None),
                ..
            })
        ));
    }

    #[test]
    fn a_webhook_moved_keeps_the_name_it_has() {
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook ")]);
        page.input(WebhookInput::Open("1".into()), None);
        assert_eq!(page.change(), None, "a space Discord kept is no change");
        page.input(WebhookInput::Channel("13".into()), None);
        assert_eq!(
            page.change(),
            Some(WebhooksAction::Edit {
                id: "1".into(),
                name: None,
                channel: Some("13".into()),
                avatar: None,
            })
        );
    }

    #[test]
    fn the_search_finds_apps_by_name() {
        let app = |id: &str, name: &str| ServerApp {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        let mut page = WebhooksPage::default();
        // The list coming doesn't end the wait for a webhook being made.
        page.input(WebhookInput::Create, Some("12".into()));
        page.apps_loaded(Ok(vec![app("1", "Status Bot"), app("2", "Notes")]));
        assert!(page.busy);
        page.loaded(Ok(vec![]));
        page.input(WebhookInput::SearchApps("noTE".into()), None);
        let found: Vec<&str> = page.listed_apps().map(|app| app.id.as_str()).collect();
        assert_eq!(found, ["2"]);
    }

    #[test]
    fn a_followed_channel_is_unfollowed_and_an_app_removed() {
        let followed = Webhook {
            kind: 2,
            ..hook("3", "Server #news")
        };
        let mut page = WebhooksPage::new(vec![hook("1", "Captain Hook"), followed]);
        page.input(WebhookInput::Tab(IntegrationsTab::Followed), None);
        page.input(WebhookInput::Open("3".into()), None);
        page.input(WebhookInput::Delete, None);
        assert!(page.deleting && page.opened().is_some_and(|hook| hook.kind == 2));
        assert_eq!(
            page.input(WebhookInput::Confirm, None),
            Some(WebhooksAction::Delete("3".into()))
        );
        page.loaded(Ok(vec![hook("1", "Captain Hook")]));
        assert!(page.open.is_none() && page.tab == IntegrationsTab::Followed);

        let app = ServerApp {
            id: "9".into(),
            name: "Status Bot".into(),
            ..Default::default()
        };
        page.apps_loaded(Ok(vec![app]));
        page.input(WebhookInput::Tab(IntegrationsTab::Apps), None);
        page.input(WebhookInput::RemoveApp, None);
        assert!(!page.removing, "no app is open");
        page.input(WebhookInput::OpenApp("9".into()), None);
        page.input(WebhookInput::RemoveApp, None);
        assert!(page.removing);
        page.input(WebhookInput::Cancel, None);
        assert!(!page.removing);
        page.input(WebhookInput::RemoveApp, None);
        assert_eq!(
            page.input(WebhookInput::Confirm, None),
            Some(WebhooksAction::RemoveApp("9".into()))
        );
        page.apps_loaded(Ok(vec![]));
        assert!(page.open_app.is_none() && !page.removing && !page.busy);
        assert_eq!(page.apps, Some(vec![]));
    }
}
