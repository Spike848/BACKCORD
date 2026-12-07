//! Copy Emoji & Stickers, from a message's menu: the custom emoji and
//! stickers a message shows, each ticked or not, added to a server where
//! this account may add them, under the same names. Discord gets them one
//! at a time; [`Event::ExpressionsCopied`] says how it went.

use super::*;
use crate::chat::{Permission, Placement};

/// An emoji or sticker a message shows, as Copy Emoji & Stickers lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copyable {
    pub name: String,
    /// Where its picture downloads from, at the size an upload takes.
    pub url: String,
    /// Its picture as the dialog shows it.
    pub picture: String,
    pub sticker: bool,
    pub animated: bool,
}

/// Copy Emoji & Stickers' dialog, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyDialog {
    pub items: Vec<Copyable>,
    /// Those ticked, by their place.
    pub picked: Vec<usize>,
    /// The servers this account may add emoji and stickers to: id, name.
    pub servers: Vec<(String, String)>,
    pub server: Option<String>,
    pub busy: bool,
    /// How the last went, for the dialog.
    pub result: Option<String>,
}

/// Something done in Copy Emoji & Stickers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyInput {
    /// Opens it for the message with this item id.
    Open(String),
    Close,
    Pick(usize),
    Server(String),
    Add,
}

/// A name Discord takes for an emoji: letters, digits and underscores,
/// 2 to 32 of them.
pub fn emoji_name(name: &str) -> String {
    let name: String = name
        .trim_matches(':')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    match name.len() {
        0 => "emoji".to_owned(),
        1 => format!("{name}_"),
        _ => name,
    }
}

/// A sticker's address at the size an upload takes, or none for a Lottie
/// one, which only Discord's partners may upload.
fn sticker_upload(url: &str) -> Option<String> {
    let path = url.split('?').next().unwrap_or(url);
    if path.ends_with(".json") {
        return None;
    }
    Some(format!("{path}?size=320"))
}

/// Whether `message` shows no emoji or sticker that may be copied, for its
/// menu.
pub fn copyable_is_empty(message: &ChatMessage) -> bool {
    !message.all_emoji().any(|emoji| !emoji.id.is_empty())
        && !message.attachments.iter().any(|attachment| {
            attachment.placement == Placement::Sticker
                && attachment.url.as_deref().and_then(sticker_upload).is_some()
        })
}

/// The emoji and stickers `message` shows that may be copied.
pub fn copyable(message: &ChatMessage) -> Vec<Copyable> {
    let mut items: Vec<Copyable> = Vec::new();
    for emoji in message.all_emoji() {
        if emoji.id.is_empty() || items.iter().any(|item| item.picture == emoji.picture) {
            continue;
        }
        #[cfg(feature = "discord")]
        let url = backcord_discord::ready::custom_emoji(&emoji.id, emoji.animated, 128);
        #[cfg(not(feature = "discord"))]
        let url = emoji.picture.clone();
        items.push(Copyable {
            name: emoji_name(&emoji.text),
            url,
            picture: emoji.picture.clone(),
            sticker: false,
            animated: emoji.animated,
        });
    }
    for attachment in &message.attachments {
        if attachment.placement != Placement::Sticker {
            continue;
        }
        let Some(url) = attachment.url.as_deref().and_then(sticker_upload) else {
            continue;
        };
        items.push(Copyable {
            name: attachment.name.chars().take(30).collect(),
            animated: url.contains(".gif"),
            picture: attachment.url.as_deref().unwrap_or_default().to_owned(),
            url,
            sticker: true,
        });
    }
    items
}

impl Application {
    pub(super) fn copy_expressions(&mut self, input: CopyInput) -> Vec<Effect> {
        if let CopyInput::Open(item) = &input {
            let Some(message) = self.state.message(item) else {
                return vec![];
            };
            let items = copyable(message);
            if items.is_empty() {
                return vec![];
            }
            let servers: Vec<(String, String)> = self
                .state
                .servers
                .iter()
                .filter(|server| {
                    self.may(&server.id, Permission::CreateExpressions)
                        || self.may(&server.id, Permission::ManageExpressions)
                })
                .map(|server| (server.id.clone(), server.name.clone()))
                .collect();
            self.state.copy_expressions = Some(CopyDialog {
                picked: (0..items.len()).collect(),
                items,
                server: servers.first().map(|(id, _)| id.clone()),
                servers,
                ..CopyDialog::default()
            });
            return vec![];
        }
        let Some(dialog) = self.state.copy_expressions.as_mut() else {
            return vec![];
        };
        match input {
            CopyInput::Open(_) => {}
            CopyInput::Close => {
                if !dialog.busy {
                    self.state.copy_expressions = None;
                }
            }
            CopyInput::Pick(index) if !dialog.busy => {
                if let Some(at) = dialog.picked.iter().position(|picked| *picked == index) {
                    dialog.picked.remove(at);
                } else if index < dialog.items.len() {
                    dialog.picked.push(index);
                    dialog.picked.sort_unstable();
                }
            }
            CopyInput::Server(server) if !dialog.busy => {
                if dialog.servers.iter().any(|(id, _)| *id == server) {
                    dialog.server = Some(server);
                }
            }
            CopyInput::Add if !dialog.busy => {
                let Some(server) = dialog.server.clone() else {
                    return vec![];
                };
                let items: Vec<Copyable> = dialog
                    .picked
                    .iter()
                    .filter_map(|index| dialog.items.get(*index).cloned())
                    .collect();
                if items.is_empty() {
                    return vec![];
                }
                dialog.busy = true;
                dialog.result = None;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::CopyExpressions { server, items },
                ))];
            }
            CopyInput::Pick(_) | CopyInput::Server(_) | CopyInput::Add => {}
        }
        vec![]
    }

    pub(super) fn expressions_copied(&mut self, added: usize, failed: Vec<String>) {
        let Some(dialog) = self.state.copy_expressions.as_mut() else {
            return;
        };
        dialog.busy = false;
        dialog.result = Some(if failed.is_empty() {
            format!("Added {added}.")
        } else {
            format!("Added {added}. Not added: {}", failed.join("; "))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_discords_rules() {
        assert_eq!(emoji_name(":pog:"), "pog");
        assert_eq!(emoji_name("a"), "a_");
        assert_eq!(emoji_name("hé llo"), "h__llo");
        assert_eq!(emoji_name(""), "emoji");
        assert_eq!(emoji_name(&"x".repeat(40)).len(), 32);
    }

    #[test]
    fn lottie_stickers_cant_be_copied() {
        assert_eq!(
            sticker_upload("https://cdn.discordapp.com/stickers/9.json"),
            None
        );
        assert_eq!(
            sticker_upload("https://cdn.discordapp.com/stickers/7.png?size=160").as_deref(),
            Some("https://cdn.discordapp.com/stickers/7.png?size=320")
        );
    }
}
