//! Integrations' Webhooks, as Discord's server settings list them: each
//! webhook with who made it and when, and New Webhook; opening one shows
//! its name and channel, Copy Webhook URL and Delete Webhook, and Save
//! Changes once either changed. See "Webhooks" in
//! docs/discord/server-settings.md.

use crate::chat::{Webhook, WebhooksAction};

/// The names Discord's client gives new webhooks, one after the other.
pub const WEBHOOK_NAMES: [&str; 2] = ["Captain Hook", "Spidey Bot"];

/// Discord's limit on a webhook's name.
pub const WEBHOOK_NAME_LIMIT: usize = 80;

/// Something done on Webhooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebhookInput {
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebhookDraft {
    pub id: String,
    pub name: String,
    pub channel: String,
}

/// Webhooks, as fetched.
#[derive(Clone, Debug, Default)]
pub struct WebhooksPage {
    pub webhooks: Vec<Webhook>,
    pub open: Option<WebhookDraft>,
    /// Delete Webhook's question is showing.
    pub deleting: bool,
    /// Discord is taking a change.
    pub busy: bool,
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

    /// The open webhook's change, once it differs and may be saved.
    pub fn change(&self) -> Option<WebhooksAction> {
        let (draft, hook) = (self.open.as_ref()?, self.opened()?);
        let name = draft.name.trim();
        let valid = !name.is_empty() && name.chars().count() <= WEBHOOK_NAME_LIMIT;
        (valid && (name != hook.name || draft.channel != hook.channel)).then(|| {
            WebhooksAction::Edit {
                id: draft.id.clone(),
                name: name.to_owned(),
                channel: draft.channel.clone(),
            }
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
        match result {
            Ok(webhooks) => {
                let before: Vec<String> =
                    self.webhooks.iter().map(|hook| hook.id.clone()).collect();
                self.webhooks = webhooks;
                self.error = None;
                // A new one opens, as Discord's does.
                let made = self
                    .webhooks
                    .iter()
                    .rev()
                    .find(|hook| !before.contains(&hook.id))
                    .map(|hook| hook.id.clone());
                let id = made.or_else(|| self.open.as_ref().map(|open| open.id.clone()));
                self.open = id.and_then(|id| {
                    let hook = self.webhooks.iter().find(|hook| hook.id == id)?;
                    Some(WebhookDraft {
                        id,
                        name: hook.name.clone(),
                        channel: hook.channel.clone(),
                    })
                });
            }
            Err(error) => self.error = Some(error),
        }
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
            WebhookInput::Create => {
                let channel = first_channel?;
                self.busy = true;
                return Some(WebhooksAction::Create {
                    channel,
                    name: self.next_name().to_owned(),
                });
            }
            WebhookInput::Open(id) => {
                if self.open.as_ref().is_some_and(|open| open.id == id) {
                    self.open = None;
                } else if let Some(hook) = self.webhooks.iter().find(|hook| hook.id == id) {
                    self.open = Some(WebhookDraft {
                        id,
                        name: hook.name.clone(),
                        channel: hook.channel.clone(),
                    });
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
            WebhookInput::Confirm => {
                let id = self.open.as_ref().filter(|_| self.deleting)?.id.clone();
                self.busy = true;
                return Some(WebhooksAction::Delete(id));
            }
            WebhookInput::Cancel => self.deleting = false,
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
                name: "Deploys".into(),
                channel: "13".into()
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
}
