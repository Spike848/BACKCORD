//! Solo media and Solo testo in the window (see `crate::auto_purge`): the
//! chats asked for, each run as it comes due, while Discord is connected
//! and the chat's plug-in is on, and what each run did.

use super::*;
use crate::auto_purge::{AutoPurgeChat, PurgeMode, RunReport};
use crate::chat::Permission;

/// What's done with Solo media and Solo testo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoPurgeInput {
    /// The plug-ins' switches, as Settings has them: whether each is on,
    /// and whether it deletes others' messages where it may.
    Plugins {
        media_only: bool,
        text_only: bool,
        media_others: bool,
        text_others: bool,
    },
    /// The chats the window kept, as it opens.
    Restore(Vec<AutoPurgeChat>),
    /// Runs `mode` in the chat `room` every `every_min` minutes, the
    /// first run at once; the chat's other mode, if it ran one, stops.
    Start {
        room: String,
        mode: PurgeMode,
        every_min: u32,
    },
    /// No more runs in the chat `room`; the one going on stops.
    Stop(String),
    /// Time passed: the runs due start.
    Tick,
}

impl AppState {
    /// Whether a chat's menu offers Solo media or Solo testo: a Discord
    /// channel, thread, DM or group with messages, while connected.
    pub fn may_auto_purge(&self, room: &str) -> bool {
        !self.preview
            && self.discord_online
            && Network::of(room) == Network::Discord
            && self
                .rooms
                .iter()
                .any(|shown| shown.id == room && shown.has_text() && !shown.request)
    }
}

impl AppState {
    /// Whether this account knows the chat `room`: a DM or group it
    /// lists, or a channel or thread of a server it's in.
    fn knows_chat(&self, room: &str) -> bool {
        match crate::discord::parse_room(room) {
            Some((guild, _)) if guild == crate::discord::DM_GUILD => {
                self.rooms.iter().any(|shown| shown.id == room)
            }
            Some((guild, _)) => self
                .servers
                .iter()
                .any(|server| crate::discord::parse_server(&server.id) == Some(guild)),
            None => false,
        }
    }

    /// When the next run of Solo media and Solo testo is due, in Unix
    /// milliseconds: none while nothing would start one, as offline or
    /// while each chat's run goes on.
    pub fn next_auto_purge(&self) -> Option<u64> {
        self.auto_purges_ahead().map(|chat| chat.next_ms).min()
    }

    /// With the clock before this, in Unix milliseconds, a run is due too: it
    /// was put back since that chat's last ([`AutoPurgeChat::due`]).
    pub fn auto_purge_put_back(&self) -> u64 {
        self.auto_purges_ahead()
            .map(AutoPurgeChat::put_back_before)
            .max()
            .unwrap_or_default()
    }

    /// The chats whose next run would start once it's due.
    fn auto_purges_ahead(&self) -> impl Iterator<Item = &AutoPurgeChat> {
        let connected = !self.preview && self.discord_online;
        self.auto_purge.chats.iter().filter(move |chat| {
            connected
                && self.auto_purge.on(chat.mode)
                && !chat.running
                && chat.runs_for(self.discord_user.as_deref())
                && self.knows_chat(&chat.room)
        })
    }
}

impl Application {
    /// The people of the Discord group DM `room` besides this account, by
    /// user id; nobody for any other room.
    pub fn group_people(&self, room: &str) -> &[String] {
        #[cfg(feature = "discord")]
        if let Some((guild, channel)) = crate::discord::parse_room(room)
            && guild == crate::discord::DM_GUILD
            && let Some(snapshot) = &self.discord
            && let Some(group) = snapshot
                .conversations
                .iter()
                .find(|conversation| conversation.group && conversation.id == channel)
        {
            return &group.recipients;
        }
        #[cfg(not(feature = "discord"))]
        let _ = room;
        &[]
    }

    pub(super) fn auto_purge_input(&mut self, input: AutoPurgeInput) -> Vec<Effect> {
        let purges = &mut self.state.auto_purge;
        match input {
            AutoPurgeInput::Plugins {
                media_only,
                text_only,
                media_others,
                text_others,
            } => {
                let narrowed = [
                    (PurgeMode::MediaOnly, purges.media_others && !media_others),
                    (PurgeMode::TextOnly, purges.text_others && !text_others),
                ];
                purges.media_only = media_only;
                purges.text_only = text_only;
                purges.media_others = media_others;
                purges.text_others = text_others;
                // A plug-in turned off stops its runs going on; its chats
                // stay asked for, for when it's turned on again. So does one
                // no longer to delete others' messages: a run keeps to what
                // it started with, and the next has this account's alone.
                purges
                    .chats
                    .iter()
                    .filter(|chat| {
                        chat.running
                            && (!purges.on(chat.mode) || narrowed.contains(&(chat.mode, true)))
                    })
                    .map(|chat| {
                        Effect::Backend(Command::Discord(DiscordCommand::StopAutoPurge {
                            room: chat.room.clone(),
                        }))
                    })
                    .collect()
            }
            AutoPurgeInput::Restore(chats) => {
                purges.chats = chats
                    .into_iter()
                    .filter(|chat| Network::of(&chat.room) == Network::Discord)
                    .collect();
                vec![]
            }
            AutoPurgeInput::Start {
                room,
                mode,
                every_min,
            } => {
                if !self.state.may_auto_purge(&room) || !self.state.auto_purge.on(mode) {
                    return vec![];
                }
                let every_min = every_min.clamp(1, crate::auto_purge::MOST_MINUTES);
                let name = self.state.place_name(&room);
                let user = self.state.discord_user.clone();
                let purges = &mut self.state.auto_purge;
                let mut effects = vec![];
                match purges.chats.iter_mut().find(|chat| chat.room == room) {
                    Some(chat) => {
                        if chat.mode != mode {
                            // The other mode's run stops, and the new mode
                            // reads the whole history first.
                            if chat.running {
                                effects.push(Effect::Backend(Command::Discord(
                                    DiscordCommand::StopAutoPurge { room: room.clone() },
                                )));
                            }
                            chat.mode = mode;
                            chat.newest = None;
                        }
                        // It's this account's now, whose messages no run
                        // read yet.
                        if chat.user != user {
                            chat.user = user;
                            chat.newest = None;
                        }
                        chat.every_min = every_min;
                        chat.name = name;
                        chat.next_ms = 0;
                    }
                    None => purges.chats.push(AutoPurgeChat {
                        room,
                        user,
                        name,
                        mode,
                        every_min,
                        newest: None,
                        next_ms: 0,
                        running: false,
                        deleted: 0,
                    }),
                }
                purges.version += 1;
                effects.extend(self.auto_purge_due(crate::clock::now_ms()));
                effects
            }
            AutoPurgeInput::Stop(room) => {
                let Some(at) = purges.chats.iter().position(|chat| chat.room == room) else {
                    return vec![];
                };
                let chat = purges.chats.remove(at);
                purges.version += 1;
                if chat.running {
                    vec![Effect::Backend(Command::Discord(
                        DiscordCommand::StopAutoPurge { room },
                    ))]
                } else {
                    vec![]
                }
            }
            AutoPurgeInput::Tick => self.auto_purge_due(crate::clock::now_ms()),
        }
    }

    /// Starts the runs due at `now` of the chats this account asked for
    /// whose plug-in is on, while Discord is connected: one another account
    /// asked for would delete with this one's login. Each next one is due a while after.
    pub(super) fn auto_purge_due(&mut self, now: u64) -> Vec<Effect> {
        if self.state.preview || !self.state.discord_online {
            return vec![];
        }
        let due: Vec<(String, PurgeMode, Option<String>)> = self
            .state
            .auto_purge
            .chats
            .iter()
            .filter(|chat| {
                self.state.auto_purge.on(chat.mode)
                    && chat.due(now)
                    && chat.runs_for(self.state.discord_user.as_deref())
                    && self.state.knows_chat(&chat.room)
            })
            .map(|chat| (chat.room.clone(), chat.mode, chat.newest.clone()))
            .collect();
        let mut effects = Vec::new();
        for (room, mode, after) in due {
            // Others' messages only in a server's channel where this
            // account may manage messages.
            let in_server = crate::discord::parse_room(&room)
                .is_some_and(|(guild, _)| guild != crate::discord::DM_GUILD);
            let others = self.state.auto_purge.others(mode)
                && in_server
                && self.may(&room, Permission::ManageMessages);
            if let Some(chat) = self
                .state
                .auto_purge
                .chats
                .iter_mut()
                .find(|chat| chat.room == room)
            {
                chat.running = true;
                chat.deleted = 0;
                chat.next_ms = now + chat.every_ms();
            }
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::AutoPurge {
                    room,
                    mode,
                    after,
                    others,
                },
            )));
        }
        effects
    }

    /// How a run goes: the count while it goes, and once it ended, the
    /// newest message read for the next run, if it read all it was to, and
    /// a notice when it deleted something or stopped early.
    pub(super) fn auto_purged(&mut self, room: &str, mode: PurgeMode, run: RunReport) {
        let RunReport {
            deleted,
            ended,
            newest,
            whole,
            error,
        } = run;
        let purges = &mut self.state.auto_purge;
        let Some(chat) = purges.chats.iter_mut().find(|chat| chat.room == room) else {
            return;
        };
        // A run of the mode the chat had before, stopped as it changed:
        // its end lets the new mode's first run start, and that's all.
        let same = chat.mode == mode;
        if same {
            chat.deleted = chat.deleted.max(deleted);
        }
        if !ended {
            return;
        }
        chat.running = false;
        if !same {
            return;
        }
        if whole && newest.is_some() && chat.newest != newest {
            chat.newest = newest;
            purges.version += 1;
        }
        let (name, count) = (chat.name.clone(), chat.deleted);
        // Each mode's words whole, so the window translates them.
        let notice = match (mode, error) {
            (PurgeMode::MediaOnly, Some(error)) => {
                format!("Media Only in {name} stopped: {error}")
            }
            (PurgeMode::TextOnly, Some(error)) => format!("Text Only in {name} stopped: {error}"),
            (_, None) if count == 0 => return,
            (PurgeMode::MediaOnly, None) if count == 1 => {
                format!("Media Only in {name}: 1 message deleted.")
            }
            (PurgeMode::TextOnly, None) if count == 1 => {
                format!("Text Only in {name}: 1 message deleted.")
            }
            (PurgeMode::MediaOnly, None) => {
                format!("Media Only in {name}: {count} messages deleted.")
            }
            (PurgeMode::TextOnly, None) => {
                format!("Text Only in {name}: {count} messages deleted.")
            }
        };
        self.state.notice = Some(notice);
    }

    /// Every run going on ends, as no word of them can come: the backend
    /// stopped. The chats stay asked for.
    pub(super) fn auto_purge_stopped(&mut self) {
        for chat in &mut self.state.auto_purge.chats {
            chat.running = false;
        }
    }
}
