//! Joining a Discord server by an invite: Join a Server, from the "+" at the
//! foot of the server rail, takes a pasted link or code, and a clicked
//! invite link opens the same dialog with it. Either looks the invite up
//! and shows its server before anyone joins; joining waits for the click.

use super::*;
use crate::chat::{InvitePreview, JoinedServer};

/// The Join a Server dialog, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinDialog {
    /// The code of the invite looked up or shown.
    pub code: Option<String>,
    /// What the invite shows, once Discord answered.
    pub preview: Option<InvitePreview>,
    /// This account is in the server already, so the dialog opens it.
    pub member: bool,
    /// A clicked invite link opened the dialog, which then has no field.
    pub from_link: bool,
    pub resolving: bool,
    pub joining: bool,
    /// The page with the captcha Discord asked for before joining.
    pub captcha: Option<String>,
    pub error: Option<String>,
    /// Explore servers started it, for the server by this Discord id: the
    /// dialog doesn't show, joins once the invite is found, and tells the
    /// list how it went.
    pub explore: Option<String>,
}

/// The card under a message for an invite it links to, by the invite's
/// code in [`AppState::invite_cards`], as Discord shows one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InviteCard {
    /// Asked of Discord, which hasn't answered yet.
    Loading,
    /// The server it invites to.
    Found(InvitePreview),
    /// The same, whose server had no room as this account tried to join.
    Full(InvitePreview),
    /// Discord knows no such invite: it was deleted, or it ran out.
    Invalid,
}

impl Application {
    /// Opens Join a Server, empty; nothing without a linked Discord account.
    pub(super) fn open_join(&mut self) -> Vec<Effect> {
        if self.state.discord_online || self.state.preview {
            self.state.join = Some(JoinDialog::default());
        }
        vec![]
    }

    /// Looks up the invite in what someone typed or pasted into Join a
    /// Server.
    pub(super) fn find_invite(&mut self, typed: String) -> Vec<Effect> {
        let Some(join) = self.state.join.as_mut().filter(|join| !join.joining) else {
            return vec![];
        };
        let Some(code) = typed_code(&typed) else {
            join.error =
                Some("Paste an invite link, such as https://discord.gg/backdoor666.".into());
            return vec![];
        };
        *join = JoinDialog {
            code: Some(code.clone()),
            resolving: true,
            ..JoinDialog::default()
        };
        self.resolve(code, Some(typed))
    }

    /// Opens the dialog for a clicked invite link, by its code, and looks
    /// the invite up.
    pub(super) fn open_invite_link(&mut self, code: String) -> Vec<Effect> {
        if !self.state.discord_online && !self.state.preview {
            return vec![];
        }
        self.state.join = Some(JoinDialog {
            code: Some(code.clone()),
            from_link: true,
            resolving: true,
            ..JoinDialog::default()
        });
        self.resolve(code, None)
    }

    fn resolve(&self, code: String, typed: Option<String>) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ResolveInvite { code, typed },
        ))]
    }

    pub(super) fn invite_resolved(
        &mut self,
        code: String,
        result: Result<InvitePreview, String>,
    ) -> Vec<Effect> {
        // A message's card for it shows what Discord answered, whichever
        // asked.
        // One Discord couldn't answer for now is asked again as it shows.
        if result
            .as_ref()
            .is_err_and(|error| error.starts_with(crate::chat::PASSING))
        {
            self.state.invite_cards.remove(&code);
        } else if let Some(card) = self.state.invite_cards.get_mut(&code) {
            *card = match &result {
                Ok(preview) => InviteCard::Found(preview.clone()),
                Err(_) => InviteCard::Invalid,
            };
            // Its server's icon is asked for with the pictures on screen,
            // which go through the messages again for it.
            if result.as_ref().is_ok_and(|preview| preview.icon.is_some()) {
                self.pictured_timeline = Arc::new(Vec::new());
                self.pictured_aside = Arc::new(Vec::new());
            }
        }
        let Some(join) = self
            .state
            .join
            .as_mut()
            .filter(|join| join.resolving && join.code.as_ref() == Some(&code))
        else {
            return vec![];
        };
        join.resolving = false;
        let explore = join.explore.clone();
        let preview = match result {
            Ok(preview) => preview,
            Err(error) => {
                match explore {
                    Some(guild) => self.explore_join_failed(&guild, error),
                    None => join.error = Some(error),
                }
                return vec![];
            }
        };
        join.member = self
            .state
            .servers
            .iter()
            .any(|server| server.id == preview.server);
        // A clicked link to a server this account is in goes there, as in
        // Discord.
        if join.member && join.from_link {
            if explore.is_some() {
                self.state.explore = None;
            }
            return self.open_joined(&preview.server, preview.room);
        }
        join.preview = Some(preview);
        if explore.is_some() {
            return self.join_server();
        }
        vec![]
    }

    /// Joins by the invite the dialog shows, or opens its server for a
    /// member.
    pub(super) fn join_server(&mut self) -> Vec<Effect> {
        let Some(join) = self.state.join.as_mut().filter(|join| !join.joining) else {
            return vec![];
        };
        let Some(preview) = join.preview.clone() else {
            return vec![];
        };
        if join.member {
            return self.open_joined(&preview.server, preview.room);
        }
        if self.state.preview {
            return vec![];
        }
        join.joining = true;
        join.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::JoinServer {
                preview: Box::new(preview),
                from_link: join.from_link,
            },
        ))]
    }

    pub(super) fn join_captcha(&mut self, code: String, page: String) -> Vec<Effect> {
        let Some(join) = self
            .state
            .join
            .as_mut()
            .filter(|join| join.joining && join.code.as_ref() == Some(&code))
        else {
            return vec![];
        };
        // Explore servers closed since: no one waits for this join, which
        // would keep every other from starting.
        if join.explore.is_some() && self.state.explore.is_none() {
            self.state.join = None;
            return vec![];
        }
        join.captcha = Some(page.clone());
        if let Some(guild) = join.explore.clone() {
            self.explore_captcha(&guild);
        }
        vec![Effect::OpenPage(page)]
    }

    /// Opens the captcha Discord asked for again, as linking's does.
    pub(super) fn open_join_captcha(&self) -> Vec<Effect> {
        match self
            .state
            .join
            .as_ref()
            .and_then(|join| join.captcha.clone())
        {
            Some(page) => vec![Effect::OpenPage(page)],
            None => vec![],
        }
    }

    pub(super) fn server_joined(
        &mut self,
        code: String,
        result: Result<JoinedServer, String>,
    ) -> Vec<Effect> {
        if let Err(error) = &result {
            self.refused_card(&code, error);
        }
        let Some(join) = self
            .state
            .join
            .as_mut()
            .filter(|join| join.joining && join.code.as_ref() == Some(&code))
        else {
            return vec![];
        };
        join.joining = false;
        join.captcha = None;
        let explore = join.explore.clone();
        let joined = match result {
            Ok(joined) => joined,
            Err(error) => {
                match explore {
                    Some(guild) => self.explore_join_failed(&guild, error),
                    None => join.error = Some(error),
                }
                return vec![];
            }
        };
        // Explore servers closes on the server it joined.
        if explore.is_some() {
            self.state.explore = None;
        }
        // Its rules and questions show over it once Discord sends them,
        // when it asks any.
        let mut effects = self.open_joined(&joined.server, joined.room);
        effects.extend(self.ask_membership(joined.server, false, joined.form));
        effects
    }

    /// Discord refused to join by an invite: its card under a message says
    /// so when it ran out since it was looked up, or its server is full.
    fn refused_card(&mut self, code: &str, error: &str) {
        #[cfg(feature = "discord")]
        if let Some(card) = self.state.invite_cards.get_mut(code) {
            if error.ends_with(backcord_discord::invite::GONE) {
                *card = InviteCard::Invalid;
            } else if error.ends_with(backcord_discord::invite::FULL)
                && let InviteCard::Found(preview) = &*card
            {
                *card = InviteCard::Full(preview.clone());
            }
        }
        #[cfg(not(feature = "discord"))]
        let _ = (code, error);
    }

    /// The button on a message's invite card: joins the server, showing
    /// how it goes (and any captcha Discord asks for) in Join a Server, or
    /// opens it for a member.
    pub(super) fn join_from_card(&mut self, code: String) -> Vec<Effect> {
        let Some(InviteCard::Found(preview) | InviteCard::Full(preview)) =
            self.state.invite_cards.get(&code).cloned()
        else {
            return vec![];
        };
        if self
            .state
            .servers
            .iter()
            .any(|server| server.id == preview.server)
        {
            return self.open_joined(&preview.server, preview.room);
        }
        if self.state.join.as_ref().is_some_and(|join| join.joining) {
            return vec![];
        }
        self.state.join = Some(JoinDialog {
            code: Some(code),
            preview: Some(preview),
            from_link: true,
            ..JoinDialog::default()
        });
        self.join_server()
    }

    /// Closes the dialog and opens the invite's channel, now or once it
    /// lists, or else its server, once that lists without the channel.
    fn open_joined(&mut self, server: &str, room: String) -> Vec<Effect> {
        self.state.join = None;
        if self.state.rooms.iter().any(|listed| listed.id == room) {
            return self.dispatch(Action::Open(room));
        }
        if self.state.servers.iter().any(|listed| listed.id == server) {
            return self.dispatch(Action::Navigate(Navigation::Server(server.to_owned())));
        }
        self.pending_join = Some((server.to_owned(), room.clone()));
        self.pending_open = Some(room);
        vec![]
    }
}

/// The invite code in what someone typed, as Discord reads it.
fn typed_code(typed: &str) -> Option<String> {
    #[cfg(feature = "discord")]
    {
        backcord_discord::invite::typed_code(typed).map(str::to_owned)
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = typed;
        None
    }
}
