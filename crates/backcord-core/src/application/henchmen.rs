//! Summon Henchmen in the window (see `crate::henchmen`): the dock's
//! button summons every other saved account into this account's voice
//! channel, and dismisses them; a message's menu has them react with all
//! its reactions, or take them back.

use super::*;
use crate::badge_farm::AltNote;
use crate::henchmen::{HenchAnswer, HenchAsk, HenchReact, Henchman, ProfileEditing};

/// What's done with Summon Henchmen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HenchInput {
    /// Summons them, but those in `skip`, or dismisses those summoned;
    /// `stay`: they stay in the channel once the person leaves voice.
    /// `camera` and `live`: a fake camera, and a fake stream of 2 by 2
    /// black at one frame a second.
    Toggle {
        skip: Vec<String>,
        stay: bool,
        camera: bool,
        live: bool,
        /// Each keeps this account's Auto Voice Status in a channel of
        /// its own.
        voice_status: bool,
    },
    /// Auto Voice Status for henchmen, turned on or off at once.
    VoiceStatus(bool),
    /// Opens the captcha waiting for the person again.
    OpenCaptcha,
    /// Their camera and stream, turned on or off at once for those there.
    Media {
        camera: bool,
        live: bool,
    },
    /// The henchman `account` dragged onto the voice channel `room`: it
    /// goes there and stays until called back.
    Move {
        account: String,
        room: String,
    },
    /// Those moved come back to follow this account.
    Recall,
    /// Colonize: they share out among every voice channel of the server
    /// this account may join, as many in each, and stay there until
    /// called back.
    Colonize,
    /// Lists the saved accounts, for the button's menu.
    List,
    /// Edit Profile for this saved account: its profile read, to change.
    EditProfile(String),
    /// A part of the profile open, written.
    ProfileField(ProfileField, String),
    /// The server tag it's to wear, or none.
    ProfileTag(Option<String>),
    /// A new avatar picked: its MIME type and bytes.
    ProfileAvatar(String, Vec<u8>),
    /// All of it made up at random, as Identity's.
    ProfileRandom,
    SaveProfile,
    CloseProfile,
    /// "React with all" on the message `item`: every henchman but those
    /// in `skip` adds each of its reactions, or with `add` false takes
    /// them back. They needn't be summoned.
    ReactAll {
        item: String,
        add: bool,
        skip: Vec<String>,
    },
}

/// A part of a henchman's profile written in Edit Profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileField {
    DisplayName,
    Nick,
    Bio,
    Pronouns,
}

fn ask(ask: HenchAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Henchmen(
        ask,
    )))]
}

impl Application {
    pub(super) fn henchmen_input(&mut self, input: HenchInput) -> Vec<Effect> {
        match input {
            HenchInput::OpenCaptcha => match self.state.henchmen.captcha() {
                Some(page) => vec![Effect::OpenPage(page.to_owned())],
                None => vec![],
            },
            HenchInput::List => self.dispatch(Action::LoadAccounts),
            HenchInput::ReactAll { item, add, skip } => {
                if self.state.preview {
                    return vec![];
                }
                self.state.henchmen.reacting = Some(HenchReact { item, add, skip });
                // The accounts are listed first, then they react.
                if self.state.saved_accounts.is_empty() {
                    return self.dispatch(Action::LoadAccounts);
                }
                self.henchmen_react()
            }
            HenchInput::Media { camera, live } => {
                self.state.henchmen.camera = camera;
                self.state.henchmen.live = live;
                if self.state.henchmen.on {
                    ask(HenchAsk::Media { camera, live })
                } else {
                    vec![]
                }
            }
            HenchInput::Move { account, room } => {
                let Some((guild, channel)) = crate::discord::parse_room(&room) else {
                    return vec![];
                };
                if !self.state.henchmen.on
                    || !self
                        .state
                        .henchmen
                        .members
                        .iter()
                        .any(|member| member.account == account)
                {
                    return vec![];
                }
                ask(HenchAsk::Move {
                    account,
                    guild: guild.to_owned(),
                    channel: channel.to_owned(),
                })
            }
            HenchInput::Colonize => self.colonize(),
            HenchInput::VoiceStatus(on) => {
                self.state.henchmen.voice_status = on;
                self.tell_henchmen_status()
            }
            HenchInput::Recall => {
                if self.state.henchmen.on {
                    ask(HenchAsk::Recall)
                } else {
                    vec![]
                }
            }
            HenchInput::EditProfile(account) => {
                let name = self
                    .state
                    .saved_accounts
                    .iter()
                    .find(|saved| saved.id == account)
                    .map(|saved| saved.name.clone())
                    .unwrap_or_default();
                // The nickname is the one in the server of the call; a DM
                // or group call ("@me") has no server, nor nickname.
                let guild = self
                    .state
                    .connected_server_call()
                    .map(|(guild, _)| guild)
                    .filter(|guild| backcord_discord::henchman_profile::is_server(guild));
                self.state.henchmen.editing = Some(ProfileEditing {
                    account: account.clone(),
                    name,
                    guild: guild.clone(),
                    ..ProfileEditing::default()
                });
                ask(HenchAsk::ReadProfile { account, guild })
            }
            HenchInput::CloseProfile => {
                self.state.henchmen.editing = None;
                vec![]
            }
            HenchInput::ProfileField(field, typed) => {
                if let Some(editing) = self.editable_profile() {
                    let profile = &mut editing.draft.profile;
                    match field {
                        ProfileField::DisplayName => profile.display_name = typed,
                        ProfileField::Nick => profile.nick = Some(typed),
                        ProfileField::Bio => profile.bio = typed,
                        ProfileField::Pronouns => profile.pronouns = typed,
                    }
                    editing.saved = None;
                }
                vec![]
            }
            HenchInput::ProfileTag(tag) => {
                if let Some(editing) = self.editable_profile() {
                    editing.draft.profile.tag = tag;
                    editing.saved = None;
                }
                vec![]
            }
            HenchInput::ProfileAvatar(mime, bytes) => {
                if let Some(editing) = self.editable_profile() {
                    editing.draft.avatar = Some((mime, bytes));
                    editing.saved = None;
                }
                vec![]
            }
            HenchInput::ProfileRandom => {
                if let Some(editing) = self.editable_profile() {
                    let made = crate::identity::random(&mut rand::rng());
                    let profile = &mut editing.draft.profile;
                    profile.display_name.clone_from(&made.display_name);
                    if editing.guild.is_some() {
                        profile.nick = Some(made.display_name);
                    }
                    profile.bio = made.bio;
                    profile.pronouns = made.pronouns;
                    // A tag it may wear, or none, at random.
                    let tags = profile.tags.len();
                    let pick = rand::random_range(0..=tags);
                    profile.tag = profile.tags.get(pick).map(|(id, _)| id.clone());
                    editing.draft.avatar = Some(("image/png".to_owned(), made.avatar));
                    editing.saved = None;
                }
                vec![]
            }
            HenchInput::SaveProfile => {
                let Some(editing) = self
                    .state
                    .henchmen
                    .editing
                    .as_mut()
                    .filter(|editing| !editing.busy && matches!(editing.loaded, Some(Ok(()))))
                else {
                    return vec![];
                };
                editing.busy = true;
                editing.saved = None;
                ask(HenchAsk::SaveProfile {
                    account: editing.account.clone(),
                    guild: editing.guild.clone(),
                    edit: Box::new(editing.draft.clone()),
                })
            }
            HenchInput::Toggle {
                skip,
                stay,
                camera,
                live,
                voice_status,
            } => {
                if self.state.henchmen.on {
                    self.state.henchmen.on = false;
                    self.state.henchmen.members.clear();
                    return ask(HenchAsk::Dismiss);
                }
                if self.state.preview {
                    return vec![];
                }
                // The accounts are listed first, then summoned.
                self.state.henchmen.pending = true;
                self.state.henchmen.skip = skip;
                self.state.henchmen.stay = stay;
                self.state.henchmen.voice_status = voice_status;
                self.state.henchmen.camera = camera;
                self.state.henchmen.live = live;
                let mut effects = self.dispatch(Action::LoadAccounts);
                if !self.state.saved_accounts.is_empty() {
                    effects.extend(self.summon_henchmen());
                }
                effects
            }
        }
    }

    /// The henchman's profile being edited, while it can change: not while
    /// it saves, as what's typed then would show as saved without going.
    fn editable_profile(&mut self) -> Option<&mut ProfileEditing> {
        self.state
            .henchmen
            .editing
            .as_mut()
            .filter(|editing| !editing.busy)
    }

    /// Auto Voice Status as henchmen keep it, while their mode is on and
    /// this account's sets one (not while it learns).
    fn hench_status(&self) -> Option<crate::henchmen::HenchStatus> {
        if !self.state.henchmen.voice_status {
            return None;
        }
        let chosen = self
            .state
            .auto_voice_status
            .as_ref()
            .filter(|chosen| !chosen.learn)?;
        (!chosen.status.is_empty() || !chosen.plain.is_empty()).then(|| {
            crate::henchmen::HenchStatus {
                status: chosen.status.clone(),
                plain: chosen.plain.clone(),
                excluded: chosen.excluded.clone(),
            }
        })
    }

    /// Tells the henchmen there the Auto Voice Status they keep.
    pub(super) fn tell_henchmen_status(&self) -> Vec<Effect> {
        if !self.state.henchmen.on {
            return vec![];
        }
        ask(HenchAsk::VoiceStatus(self.hench_status()))
    }

    /// Colonize: each henchman summoned sent to its share of the server's
    /// voice channels this account may join and that aren't full.
    fn colonize(&mut self) -> Vec<Effect> {
        if !self.state.henchmen.on {
            return vec![];
        }
        let Some(room) = self.state.voice.room.clone() else {
            self.state.notice = Some("Join a voice channel to colonize its server.".to_owned());
            return vec![];
        };
        let channels = self.colony_channels(&room);
        if channels.is_empty() {
            self.state.notice = Some("No voice channel here to colonize.".to_owned());
            return vec![];
        }
        let accounts: Vec<String> = self
            .state
            .henchmen
            .members
            .iter()
            .map(|member| member.account.clone())
            .collect();
        crate::henchmen::colonies(&accounts, &channels)
            .into_iter()
            .filter_map(|(account, to)| {
                let (guild, channel) = crate::discord::parse_room(&to)?;
                Some(Effect::Backend(Command::Discord(DiscordCommand::Henchmen(
                    HenchAsk::Move {
                        account,
                        guild: guild.to_owned(),
                        channel: channel.to_owned(),
                    },
                ))))
            })
            .collect()
    }

    /// The voice channels of the server of the voice channel `room`, by
    /// room id in the list's order, that this account may join and that
    /// aren't full.
    fn colony_channels(&self, room: &str) -> Vec<String> {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(room) {
            return server
                .voice_channels
                .iter()
                .map(|channel| crate::discord::room_id(&server.id, &channel.id))
                .filter(|id| {
                    self.may(id, crate::chat::Permission::Connect) && !self.state.voice_full(id)
                })
                .collect();
        }
        let _ = room;
        vec![]
    }

    /// Summons every saved account but this one into its voice channel.
    pub(super) fn summon_henchmen(&mut self) -> Vec<Effect> {
        if !std::mem::take(&mut self.state.henchmen.pending) || self.state.henchmen.on {
            return vec![];
        }
        let Some((guild, channel)) = self.state.connected_server_call() else {
            self.state.notice = Some("Join a voice channel to summon your henchmen.".to_owned());
            return vec![];
        };
        let me = self.state.discord_user.clone().unwrap_or_default();
        let (picked, over) = crate::henchmen::chosen(
            self.state
                .saved_accounts
                .iter()
                .map(|account| account.id.as_str()),
            &me,
            &self.state.henchmen.skip,
        );
        let members: Vec<Henchman> = picked
            .into_iter()
            .filter_map(|id| {
                self.state
                    .saved_accounts
                    .iter()
                    .find(|account| account.id == id)
            })
            .map(|account| Henchman {
                account: account.id.clone(),
                name: account.name.clone(),
                note: AltNote::Connecting,
            })
            .collect();
        if over {
            self.state.notice = Some(format!(
                "Only the first {} henchmen come: untick some in the button's menu.",
                crate::henchmen::MOST_HENCHMEN
            ));
        }
        if members.is_empty() {
            self.state.notice = Some(
                "No henchmen yet: add your other accounts once with Switch Account.".to_owned(),
            );
            return vec![];
        }
        let accounts = members
            .iter()
            .map(|member| member.account.clone())
            .collect();
        self.state.henchmen.on = true;
        self.state.henchmen.members = members;
        self.state.henchmen.summary = None;
        self.state.henchmen.summons += 1;
        ask(HenchAsk::Summon {
            summons: self.state.henchmen.summons,
            accounts,
            guild,
            channel,
            stay: self.state.henchmen.stay,
            camera: self.state.henchmen.camera,
            live: self.state.henchmen.live,
            voice_status: self.hench_status(),
        })
    }

    /// "React with all", as asked: every saved account but this one and
    /// those left out, at most [`crate::henchmen::MOST_HENCHMEN`].
    pub(super) fn henchmen_react(&mut self) -> Vec<Effect> {
        let Some(asked) = self.state.henchmen.reacting.take() else {
            return vec![];
        };
        let Some(room) = self
            .state
            .room_of(&asked.item)
            .filter(|room| Network::of(room) == Network::Discord)
            .cloned()
        else {
            return vec![];
        };
        let me = self.state.discord_user.clone().unwrap_or_default();
        let (picked, _) = crate::henchmen::chosen(
            self.state
                .saved_accounts
                .iter()
                .map(|account| account.id.as_str()),
            &me,
            &asked.skip,
        );
        if picked.is_empty() {
            self.state.notice = Some(
                "No henchmen yet: add your other accounts once with Switch Account.".to_owned(),
            );
            return vec![];
        }
        let accounts = picked.into_iter().map(str::to_owned).collect();
        self.state.notice = Some(if asked.add {
            "Henchmen are reacting…".to_owned()
        } else {
            "Henchmen are taking their reactions back…".to_owned()
        });
        ask(HenchAsk::React {
            accounts,
            room,
            item: asked.item,
            add: asked.add,
        })
    }

    pub(super) fn henchmen_answered(&mut self, answer: HenchAnswer) -> Vec<Effect> {
        let (summons, account, note) = match answer {
            HenchAnswer::Started {
                add,
                accounts,
                emojis,
            } => {
                self.state.notice = Some(if add {
                    format!("Henchmen are reacting… ({accounts} accounts, {emojis} emoji)")
                } else {
                    format!(
                        "Henchmen are taking their reactions back… ({accounts} accounts, {emojis} emoji)"
                    )
                });
                return vec![];
            }
            HenchAnswer::Reacted {
                add,
                accounts,
                emojis,
                tally,
            } => {
                let reacted = tally.reacted;
                self.state.notice = Some(if emojis == 0 {
                    "This message has no reactions for your henchmen to copy.".to_owned()
                } else if let Some(why) = tally.why_none().filter(|_| add) {
                    why.to_owned()
                } else if add && tally.partly > 0 {
                    format!(
                        "{reacted} of {accounts} henchmen reacted; Discord refused some reactions."
                    )
                } else if add {
                    format!("{reacted} of {accounts} henchmen reacted.")
                } else {
                    format!("{reacted} of {accounts} henchmen took their reactions back.")
                });
                return vec![];
            }
            HenchAnswer::Status {
                summons,
                account,
                note,
            } => (summons, account, note),
            HenchAnswer::Profile { account, result } => {
                if let Some(editing) = self
                    .state
                    .henchmen
                    .editing
                    .as_mut()
                    .filter(|editing| editing.account == account)
                {
                    match result {
                        Ok(profile) => {
                            editing.draft.before = Some(profile.clone());
                            editing.draft.profile = profile;
                            editing.loaded = Some(Ok(()));
                        }
                        Err(error) => editing.loaded = Some(Err(error)),
                    }
                }
                return vec![];
            }
            HenchAnswer::Saved { account, result } => {
                if let Some(editing) = self
                    .state
                    .henchmen
                    .editing
                    .as_mut()
                    .filter(|editing| editing.account == account)
                {
                    editing.busy = false;
                    if result.is_ok() {
                        editing.draft.avatar = None;
                        // What's there now, for the next save to differ from.
                        editing.draft.before = Some(editing.draft.profile.clone());
                        // The name shown for it, now the one written.
                        let name = editing.draft.profile.display_name.trim().to_owned();
                        if !name.is_empty() {
                            editing.name = name;
                        }
                    }
                    editing.saved = Some(result);
                }
                return vec![];
            }
        };
        let henchmen = &mut self.state.henchmen;
        // An answer after they were dismissed, or from a summons before
        // this one (its henchman slow to go), is the old summons'.
        if !henchmen.on || summons != henchmen.summons {
            return vec![];
        }
        let Some(member) = henchmen
            .members
            .iter_mut()
            .find(|member| member.account == account)
        else {
            return vec![];
        };
        let mut effects = vec![];
        match &note {
            AltNote::Ended(Some(why)) => {
                self.state.notice = Some(format!("{}: {why}", member.name));
            }
            // Its turn for a captcha: the person solves it in the browser.
            AltNote::Captcha(_, page) => effects.push(Effect::OpenPage(page.clone())),
            _ => {}
        }
        member.note = note;
        if henchmen
            .members
            .iter()
            .all(|member| matches!(member.note, AltNote::Ended(_)))
        {
            henchmen.on = false;
        }
        // Every one in or kept out: how many came, and why the others didn't.
        let summary = crate::henchmen::join_summary(&self.state.henchmen.members, self.call_full());
        if let Some(said) =
            summary.filter(|said| self.state.henchmen.summary.as_ref() != Some(said))
        {
            tracing::info!(target: "backcord::henchmen", summary = said, "henchmen summoned");
            self.state.notice = Some(said.clone());
            self.state.henchmen.summary = Some(said);
        }
        effects
    }

    /// Whether the voice channel this account is in is at its user limit.
    fn call_full(&self) -> bool {
        let Some(room) = self.state.voice.room.as_deref() else {
            return false;
        };
        self.state.rooms.iter().any(|known| {
            known.id == room
                && known.voice_limit > 0
                && known.people.len() >= known.voice_limit as usize
        })
    }
}
