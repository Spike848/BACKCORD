//! Apps' commands and the buttons, menus and forms on their messages.

use super::*;

impl Discord {
    /// The apps' commands for a channel: its server's index, or the DM
    /// with a bot's, merged with this account's own. Discord's client asks
    /// for no other DM's or group DM's. Each index is fetched when first
    /// asked for, which the person typing `/` or opening a menu with Apps
    /// does, and kept until Discord's client would count it out of date
    /// ([`commands::Stale`]). A DM's that can't be had leaves the account's
    /// own.
    pub async fn command_index(
        &self,
        guild: Option<&str>,
        channel: &str,
    ) -> Result<Arc<commands::CommandIndex>> {
        let fetch = |resource: String| async move { self.api.command_index(&resource).await };
        let place = match guild {
            Some(guild) => {
                let owner = commands::Owner::Guild(guild.to_owned());
                Some(self.commands.get(owner, None, fetch).await?)
            }
            None => match self.dm_bot(channel) {
                Some(bot) => {
                    let owner = commands::Owner::Channel(channel.to_owned());
                    self.commands
                        .get(owner, Some(&bot), fetch)
                        .await
                        .inspect_err(|error| tracing::debug!(%error, "no command index for a DM"))
                        .ok()
                }
                None => None,
            },
        };
        let own = self
            .commands
            .get(commands::Owner::User, None, fetch)
            .await?;
        Ok(match place {
            // The account's own come first: a command in both is theirs,
            // as Discord's client takes it.
            Some(place) => Arc::new(own.merged(&place)),
            None => own,
        })
    }

    /// The bot a one-to-one DM is with, if it's with one.
    fn dm_bot(&self, channel: &str) -> Option<String> {
        let person = self
            .snapshots
            .borrow()
            .conversations
            .iter()
            .find(|dm| dm.id == channel && !dm.group)?
            .person
            .clone()?;
        self.read_names().is_bot(&person).then_some(person)
    }

    /// Uses a bot's message component or submits its form in this gateway
    /// session, as the person just did. Discord takes the request at once
    /// and tells the app's answer over the gateway, as
    /// [`Live::InteractionSuccess`], [`Live::InteractionFailure`] or
    /// [`Live::InteractionModal`]; this waits for it, up to
    /// [`interactions::UNANSWERED`], and says whether it came. It is never
    /// sent again.
    pub async fn interact(&self, interaction: &interactions::Interaction) -> Result<bool> {
        self.interact_with_files(interaction, Vec::new()).await
    }

    /// Runs an app's command as the person just sent it, with the contents
    /// of its files, in the order its `files` names them, uploaded first
    /// as Discord's client does. Like [`Self::interact`], this waits for
    /// the app's answer; the answer's message then comes as any other,
    /// naming the [`Live::InteractionCreated`] id in its
    /// `interaction_metadata`.
    pub async fn run_command(
        &self,
        run: interactions::CommandUse,
        files: Vec<Vec<u8>>,
    ) -> Result<bool> {
        if files.len() != run.files.len() {
            bail!("BACKCORD lost a file of this command. Choose it again.");
        }
        let files = run.files.iter().cloned().zip(files).collect();
        self.interact_with_files(&interactions::Interaction::Command(run), files)
            .await
    }

    /// Where Auto-bump's `/bump` goes from `channel`: its server, which
    /// this account must see it in, and DISBOARD's `/bump` there, which it
    /// must be allowed to use; or why it can't go, as [`auto_bump::Outcome`].
    pub async fn bump_target(
        &self,
        channel: &str,
    ) -> std::result::Result<auto_bump::Target, auto_bump::Outcome> {
        use auto_bump::Outcome;
        let snapshot = self.snapshots.borrow().clone();
        if snapshot.status != Status::Online {
            return Err(Outcome::Failed(auto_bump::NOT_CONNECTED.into()));
        }
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let found = snapshot.servers.iter().find_map(|server| {
            let found = server
                .server
                .channel(channel)
                .filter(|found| found.thread.is_none())?;
            let seen = server.access(found, me, &server.marks.roles) != ready::Access::Hidden;
            seen.then_some((server, found))
        });
        let Some((server, found)) = found else {
            return Err(Outcome::Unusable(auto_bump::NO_CHANNEL));
        };
        let index = self
            .command_index(Some(&server.id), channel)
            .await
            .map_err(|error| Outcome::Failed(error.to_string()))?;
        let Some(command) = index.commands.iter().find(|command| {
            command.application_id == auto_bump::DISBOARD
                && command.name == auto_bump::BUMP
                && command.kind == commands::CHAT_INPUT
        }) else {
            return Err(Outcome::Unusable(auto_bump::NO_DISBOARD));
        };
        let place = commands::Place {
            guild: Some(&server.id),
            channel,
            parent: None,
            recipient: None,
            permissions: server.channel_permissions(found, me, &server.marks.roles),
            roles: &server.marks.roles,
            nsfw: found.nsfw,
        };
        if !index.may_use(command, &place) {
            return Err(Outcome::Unusable(auto_bump::NOT_ALLOWED));
        }
        Ok(auto_bump::Target {
            guild: server.id.clone(),
            command: command.clone(),
        })
    }

    /// Sends DISBOARD's `/bump` in `channel` as this account, as
    /// [`Self::run_command`] runs a command the person sent, and reads
    /// DISBOARD's answer, waiting for it up to [`auto_bump::ANSWER_WAIT`].
    pub async fn bump(&self, channel: &str) -> auto_bump::Outcome {
        use auto_bump::Outcome;
        let target = match self.bump_target(channel).await {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let run = interactions::CommandUse {
            nonce: message::nonce(),
            guild: Some(target.guild),
            channel: channel.to_owned(),
            application: auto_bump::DISBOARD.to_owned(),
            command: Arc::new(target.command.to_json()),
            options: json!([]),
            target: None,
            files: Vec::new(),
        };
        let nonce = run.nonce.clone();
        // Listening before sending, so the answer's message is heard.
        let mut live = self.live.subscribe();
        match self.run_command(run, Vec::new()).await {
            Ok(true) => {}
            Ok(false) => return Outcome::Failed(auto_bump::NO_ANSWER.into()),
            Err(error) => return Outcome::Failed(error.to_string()),
        }
        let answered = async {
            let mut id = None;
            loop {
                match live.recv().await {
                    Ok(Live::InteractionCreated {
                        nonce: created,
                        id: given,
                    }) if created == nonce => id = Some(given),
                    Ok(Live::InteractionFailure {
                        nonce: failed,
                        reason,
                    }) if failed == nonce => {
                        return Outcome::Failed(interactions::failure_reason(reason).into());
                    }
                    Ok(Live::Created(message) | Live::Updated(message))
                        if id.is_some()
                            && message.interaction.as_ref().map(|used| &used.id) == id.as_ref() =>
                    {
                        let text = auto_bump::answer_text(&message);
                        // "Thinking…" first, as a deferred answer: its words
                        // come with an update.
                        if !text.trim().is_empty() {
                            return auto_bump::read(&text);
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        return Outcome::Failed(auto_bump::NOT_CONNECTED.into());
                    }
                }
            }
        };
        tokio::time::timeout(auto_bump::ANSWER_WAIT, answered)
            .await
            .unwrap_or_else(|_| Outcome::Failed(auto_bump::NO_ANSWER.into()))
    }

    /// Submits a bot's form as the person just did, with the contents of
    /// the files its file uploads carry, in the order its `files` names
    /// them, uploaded first. Like [`Self::interact`], this waits for the
    /// app's answer.
    pub async fn submit_form(
        &self,
        form: &interactions::Interaction,
        files: Vec<Vec<u8>>,
    ) -> Result<bool> {
        let interactions::Interaction::Modal { files: names, .. } = form else {
            bail!("Only a form carries files.");
        };
        if files.len() != names.len() {
            bail!("BACKCORD lost a file of this form. Choose it again.");
        }
        let files = names.iter().cloned().zip(files).collect();
        self.interact_with_files(form, files).await
    }

    /// Asks an app for its choices for the option being typed: at once, or
    /// within [`interactions::AUTOCOMPLETE_PAUSE`] of another, once typing
    /// pauses that long, as Discord's client. Only the newest is answered:
    /// this gives `None` for one a newer one replaced, before or after it
    /// was sent, and for one Discord said nothing more of within
    /// [`interactions::UNANSWERED`]. It is never sent again.
    pub async fn autocomplete(&self, run: interactions::CommandUse) -> Result<Option<Value>> {
        let (turn, at_once) = self.autocompletes.start(std::time::Instant::now());
        if !at_once {
            while let Some(due) = self.autocompletes.due()
                && due > std::time::Instant::now()
            {
                tokio::time::sleep_until(due.into()).await;
                if !self.autocompletes.newest(turn) {
                    return Ok(None);
                }
            }
            self.autocompletes.went(turn);
        }
        let session = self.session().await?;
        let mut live = self.live.subscribe();
        let interaction = interactions::Interaction::Autocomplete(run);
        self.api
            .interact(&interaction.body(&session, &[]), false)
            .await?;
        let nonce = interaction.nonce();
        let answered = async {
            loop {
                match live.recv().await {
                    Ok(Live::AutocompleteChoices {
                        nonce: answered,
                        choices,
                    }) if answered == nonce => return Ok(choices),
                    Ok(Live::InteractionFailure {
                        nonce: answered,
                        reason,
                    }) if answered == nonce => {
                        return Err(anyhow!(interactions::failure_reason(reason)));
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        std::future::pending::<()>().await;
                    }
                }
            }
        };
        let Ok(choices) = tokio::time::timeout(interactions::UNANSWERED, answered).await else {
            return Ok(None);
        };
        let choices = choices?;
        Ok(self.autocompletes.newest(turn).then_some(choices))
    }

    async fn interact_with_files(
        &self,
        interaction: &interactions::Interaction,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<bool> {
        let session = self.session().await?;
        let uploads = self.upload(interaction.channel(), files, None).await?;
        // Listening before sending, so an answer that comes first is heard.
        let mut live = self.live.subscribe();
        let body = interaction.body(&session, &uploads);
        let sent = self
            .api
            .interact(&body, interaction.again_when_limited())
            .await;
        if sent.is_err() {
            self.discard(&uploads).await;
        }
        sent?;
        let nonce = interaction.nonce();
        let answered = async {
            loop {
                match live.recv().await {
                    Ok(
                        Live::InteractionSuccess { nonce: answered }
                        | Live::InteractionFailure {
                            nonce: answered, ..
                        },
                    ) if answered == nonce => return,
                    Ok(Live::InteractionModal(form) | Live::InteractionPage(form))
                        if form["nonce"] == nonce =>
                    {
                        return;
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
                }
            }
        };
        Ok(tokio::time::timeout(interactions::UNANSWERED, answered)
            .await
            .is_ok())
    }

    /// The apps added to a server, as Integrations' Bots and Apps lists
    /// them, each with what its bot's role allows; takes Manage Server.
    pub async fn server_apps(&self, guild: &str) -> Result<Vec<server_settings::ServerApp>> {
        let (apps, settings) =
            tokio::join!(self.api.guild_integrations(guild), self.api.guild(guild));
        Ok(server_settings::parse_apps(&apps?, &settings?))
    }

    /// An app's commands in a server with who may use them, as Command
    /// Permissions shows them, and the server's roles to pick from.
    pub async fn app_commands(
        &self,
        guild: &str,
        app: &str,
    ) -> Result<server_settings::AppCommands> {
        let fetch = |resource: String| async move { self.api.command_index(&resource).await };
        let owner = commands::Owner::Guild(guild.to_owned());
        let (index, permissions, settings) = tokio::join!(
            self.commands.get(owner, None, fetch),
            self.api.command_permissions(app, guild),
            self.api.guild(guild),
        );
        Ok(server_settings::AppCommands {
            commands: server_settings::parse_app_commands(&index?.commands, app),
            overwrites: server_settings::parse_command_permissions(&permissions?),
            roles: server_settings::parse_pickable_roles(&settings?),
        })
    }

    /// Replaces who may use an app's command in a server, or all of the
    /// app's (`command` is its id).
    pub async fn set_command_permissions(
        &self,
        guild: &str,
        app: &str,
        command: &str,
        overwrites: &[server_settings::CommandOverwrite],
    ) -> Result<()> {
        let permissions: Vec<(String, u8, bool)> = overwrites
            .iter()
            .map(|overwrite| (overwrite.id.clone(), overwrite.kind, overwrite.allowed))
            .collect();
        self.api
            .edit_command_permissions(app, guild, command, &permissions)
            .await
    }
}
