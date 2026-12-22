//! A Discord text channel in BACKCORD's conversation view. BACKCORD keeps the open
//! channel's loaded messages in memory, and those of channels open lately,
//! so going back to one shows it at once; history loads from Discord and
//! live changes arrive through the gateway. See docs/discord/README.md.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_discord::{
    member_list::ListedMember,
    message::{Message, Page, Reply as DiscordReply, Shown},
    service::{Discord, Live, Snapshot, Status},
};
use tokio::{
    sync::{
        broadcast::{self, error::RecvError},
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::JoinSet,
};

use crate::{
    chat::{
        Attachment, Beside, ButtonStyle, Card, CardButton, CardRow, ChatMember, ChatMessage,
        Command, Contact, CustomEmoji, Delivery, Direction, DiscordCommand, Embed, EmbedField,
        Event, History, MAX_PREVIEW_DOWNLOAD_BYTES, MentionGroup, Notification, OutgoingFile,
        Picture, Placement, Poll, PollAnswer, Profile, ProfileBadge, ProfileBadgeLevel,
        ProfileConnection, ProfileFriend, ProfileRole, ProfileServer, Reaction, Reply, Role,
        SearchHit, ThreadLink, Topic, Video, VideoCommand, VoicePlayback,
    },
    discord::{self, KEPT_CHANNELS, KEPT_MESSAGES},
    mention::{Mentioned, Target},
    network::Network,
};

mod account;
mod app_commands;
mod audit_log;
pub mod auto_bump;
mod automod;
mod badge_farm;
mod bookmarks;
mod channels;
mod commands;
mod community;
mod data_privacy;
mod delete_all;
mod drafts;
mod events;
mod explore;
mod export;
mod expressions;
mod gifs;
mod henchmen;
mod identity;
mod interactions;
mod inventory;
mod linked;
mod logger;
mod membership;
mod mp4;
mod mq3_games;
mod mq8b;
mod mr5;
mod open_channel;
mod overwrites;
mod own_profile;
mod ownership;
mod paced;
mod people;
mod quests;
mod reaction_notices;
mod render;
mod reporting;
mod roles;
mod security;
mod send_trail;
pub(crate) use security::standing;
mod app_directory;
mod app_purchase;
mod server_settings;
mod shop;
mod stage;
mod stickers;
mod unopened;
mod wipe_dms;

pub use channels::Channels;
pub use commands::{command, finished, live};
pub use open_channel::{Load, OpenChannel};

/// Discord's message length limit without Nitro, in characters.
pub const MAX_CHARS: usize = 2000;
/// What a message may hold with Nitro; Discord itself refuses more than
/// an account may send.
pub const MAX_CHARS_NITRO: usize = 4000;
/// How long someone shows as typing after Discord says they started.
const TYPING: Duration = Duration::from_secs(10);
/// How often Discord hears that this account is still typing.
const TYPING_AGAIN: Duration = Duration::from_secs(8);
/// How long an open channel waits for its member list before saying none came.
const MEMBERS_WAIT: Duration = Duration::from_secs(8);
/// How often changed channels' newest messages go to disk; see
/// [`backcord_discord::cache`].
const SAVE_EVERY: Duration = Duration::from_secs(20);
/// Saving a file holds it in memory first.
const MAX_SAVE_BYTES: usize = 100 * 1024 * 1024;
/// The largest video that plays, past Discord's 500 MB limit for Nitro.
const MAX_VIDEO_BYTES: u64 = 1024 * 1024 * 1024;
/// The largest voice message or sound file that plays in place, kept
/// whole in memory while it does: a song of a few minutes, even lossless.
const MAX_VOICE_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// Work for the open channel that finished in the background.
pub enum Done {
    History {
        room: String,
        load: Load,
        /// [`OpenChannel::generation`] when it was asked for.
        generation: u64,
        result: Result<Page, String>,
    },
    /// The original a reply answers: none once it's gone.
    Original {
        room: String,
        id: String,
        result: Result<Option<DiscordReply>, String>,
    },
    /// Who wrote a forward's original, by its id: none when Discord
    /// didn't say.
    Source {
        room: String,
        id: String,
        author: Option<String>,
    },
    Sent {
        room: String,
        nonce: String,
        result: Result<Message, String>,
    },
    /// A message Send Queue holds back until then, as Discord asked; none
    /// once it goes again.
    Queued {
        room: String,
        nonce: String,
        until: Option<std::time::SystemTime>,
    },
    /// How far a message's files went, while they go.
    Uploading {
        room: String,
        nonce: String,
        stage: backcord_discord::upload_progress::Stage,
    },
    Edited {
        room: String,
        item: String,
        result: Result<Message, String>,
    },
    Deleted {
        room: String,
        id: String,
        result: Result<(), String>,
    },
    Pinned {
        room: String,
        id: String,
        pinned: bool,
        result: Result<(), String>,
    },
    Picture {
        room: String,
        url: String,
        picture: Option<Arc<Picture>>,
    },
    Image {
        room: String,
        item: String,
        index: usize,
        picture: Result<Arc<Picture>, &'static str>,
    },
    Saved {
        room: String,
        name: String,
        result: Result<(), &'static str>,
    },
    Copied {
        room: String,
        picture: Result<Vec<u8>, &'static str>,
    },
    FileText {
        room: String,
        item: String,
        index: usize,
        text: Result<(String, bool), &'static str>,
    },
    /// PDF Preview drew a PDF's first pages, of how many.
    FilePages {
        room: String,
        item: String,
        index: usize,
        pages: Result<(Vec<Arc<crate::chat::Picture>>, usize), &'static str>,
    },
    /// An action failed; the reason is for the person.
    Failed { room: String, message: String },
    /// Someone may have stopped typing.
    Typing { room: String },
    /// A channel opened a while ago; its member list should have come by now.
    MembersLate { room: String },
    /// Auto-bump's status changed.
    AutoBump(crate::chat::AutoBumpStatus),
}

/// What woke the Discord side of the chat actor.
pub(crate) enum Wake {
    Snapshot(Option<Arc<Snapshot>>),
    Live(Option<Result<Live, RecvError>>),
    Finished(Done),
    /// Time to put changed channels on disk.
    Save,
    Video(crate::playback::Wake),
    VoiceMessage(Option<crate::voice_message::Report>),
}

/// The linked Discord account in the chat actor: its connection and the open
/// channel. The chat actor owns it beside Matrix and voice.
pub(crate) struct Chat {
    discord: Discord,
    // Each becomes None once the connection is gone.
    states: Option<watch::Receiver<Arc<Snapshot>>>,
    live: Option<broadcast::Receiver<Live>>,
    online: bool,
    channels: Channels,
    done: UnboundedSender<Done>,
    finished: UnboundedReceiver<Done>,
    pictures: discord::Pictures,
    saving: tokio::time::Interval,
    /// The video playing in the open channel or the thread beside it.
    video: Option<crate::playback::Playback>,
    /// How loud the last video played, and whether muted: the next plays
    /// the same.
    video_sound: (f32, bool),
    /// The video last readied while the pointer was on its poster.
    video_warmed: Option<String>,
    /// The voice message playing, or paused, in the open channel or the
    /// thread beside it.
    voice_message: Option<crate::voice_message::Player>,
    /// Auto-bump, while the account is linked.
    _auto_bump: auto_bump::Task,
    /// The quests' heartbeats, once Discord connected.
    quests: quests::Quests,
    /// BadgeFarmer's run, if one goes on.
    badge_farm: badge_farm::BadgeFarm,
    /// Summon Henchmen's accounts, while summoned.
    henchmen: henchmen::Henchmen,
}

impl Drop for Chat {
    /// What changed since the last save goes to disk before BACKCORD closes.
    fn drop(&mut self) {
        for (id, messages) in self.channels.take_changes() {
            backcord_discord::cache::save_messages(&id, messages);
        }
    }
}

impl Chat {
    /// Connects when this device has a linked account; without one, there's
    /// nothing to start.
    pub(crate) fn start() -> anyhow::Result<Option<Self>> {
        let token = match backcord_discord::token::load() {
            Ok(token) => token,
            Err(error) if error.is::<backcord_discord::token::NotLinked>() => return Ok(None),
            Err(error) => return Err(error),
        };
        let discord = Discord::start(token)?;
        crate::member_collect::serve(discord.clone());
        let (done, finished) = tokio::sync::mpsc::unbounded_channel();
        let auto_bump = auto_bump::Task::start(discord.clone(), done.clone());
        Ok(Some(Self {
            states: Some(discord.snapshots()),
            live: Some(discord.live()),
            discord,
            online: false,
            channels: Channels::default(),
            done,
            finished,
            pictures: discord::Pictures::new(),
            saving: {
                let mut saving =
                    tokio::time::interval_at(tokio::time::Instant::now() + SAVE_EVERY, SAVE_EVERY);
                saving.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                saving
            },
            video: None,
            video_sound: (1.0, false),
            video_warmed: None,
            voice_message: None,
            _auto_bump: auto_bump,
            quests: quests::Quests::default(),
            badge_farm: badge_farm::BadgeFarm::default(),
            henchmen: henchmen::Henchmen::default(),
        }))
    }

    pub(crate) fn service(&self) -> Discord {
        self.discord.clone()
    }

    pub(crate) fn command(&mut self, command: Command, events: &UnboundedSender<Event>) {
        match command {
            Command::Discord(DiscordCommand::Pictures(urls)) => {
                self.pictures.fetch(&self.discord, urls, events);
                return;
            }
            Command::Discord(DiscordCommand::CancelPictures(urls)) => {
                self.pictures.cancel(&urls);
                return;
            }
            Command::Discord(DiscordCommand::PrefetchPictures(urls)) => {
                self.pictures.prefetch(&self.discord, urls);
                return;
            }
            Command::PlayVideo {
                room,
                item,
                index,
                width,
                height,
                speakers,
            } => {
                self.play_video(room, item, index, (width, height), speakers, events);
                return;
            }
            Command::Discord(DiscordCommand::Quests(crate::quests::QuestAsk::PlayVideo {
                quest,
                url,
                width,
                height,
                speakers,
            })) => {
                let video = self.new_video(crate::quests::VIDEO_ROOM.to_owned(), quest, 0);
                self.start_video(video, url, None, (width, height), speakers, events);
                return;
            }
            Command::Discord(DiscordCommand::Quests(ask)) => {
                self.quests.command(ask, &self.discord, events);
                return;
            }
            Command::Discord(DiscordCommand::Henchmen(crate::henchmen::HenchAsk::React {
                accounts,
                room,
                item,
                add,
            })) => {
                // The message's reactions, from the chat open with it.
                let found = self
                    .channels
                    .shown_mut(&room)
                    .and_then(|channel| channel.plain_reactions(&item));
                henchmen::Henchmen::react(accounts, &room, found, add, events);
                return;
            }
            Command::Discord(DiscordCommand::Henchmen(ask)) => {
                self.henchmen.command(ask, &self.discord, events);
                return;
            }
            Command::Discord(DiscordCommand::Identity(ask)) => {
                identity::command(ask, &self.discord, events);
                return;
            }
            Command::Discord(DiscordCommand::BadgeFarm(ask)) => {
                self.badge_farm.command(ask, &self.discord, events);
                return;
            }
            Command::WarmVideo { room, item, index } => {
                self.warm_video(&room, &item, index);
                return;
            }
            Command::Video(VideoCommand::Stop) => {
                self.stop_video(events);
                return;
            }
            Command::Video(command) => {
                if let Some(playback) = &mut self.video {
                    playback.command(command);
                    self.video_sound = (playback.video.volume, playback.video.muted);
                    let _ = events.send(Event::Video(Some(playback.video.clone())));
                }
                return;
            }
            Command::PlayVoiceMessage {
                room,
                item,
                index,
                speakers,
                tuning,
            } => {
                self.play_voice_message((room, item, index), speakers, tuning, None, events);
                return;
            }
            Command::MoveVoiceMessage {
                room,
                item,
                index,
                at_ms,
                speakers,
                tuning,
            } => {
                self.play_voice_message((room, item, index), speakers, tuning, Some(at_ms), events);
                return;
            }
            Command::TuneVoiceMessage(tuning) => {
                if let Some(player) = &self.voice_message {
                    player.tune(tuning);
                }
                return;
            }
            Command::PauseVoiceMessage => {
                if let Some(player) = &mut self.voice_message {
                    player.set_playing(false);
                    let _ = events.send(Event::VoiceMessage(Some(player.playback.clone())));
                }
                return;
            }
            // A video or voice message plays only while its channel is
            // open, or its thread beside it.
            Command::Open(_) | Command::CloseRoom => {
                self.stop_video(events);
                self.stop_voice_message(events);
            }
            Command::Aside(ref beside) => {
                let shown = self.channels.aside.as_ref().map(|aside| &aside.room);
                let closes = |room: &String| shown == Some(room) && beside.as_ref() != Some(room);
                let video = self
                    .video
                    .as_ref()
                    .is_some_and(|playback| closes(&playback.video.room));
                let voice_message = self
                    .voice_message
                    .as_ref()
                    .is_some_and(|player| closes(&player.playback.room));
                if video {
                    self.stop_video(events);
                }
                if voice_message {
                    self.stop_voice_message(events);
                }
            }
            _ => {}
        }
        self::command(
            command,
            Ok(&self.discord),
            &mut self.channels,
            &self.done,
            events,
        );
    }

    fn stop_video(&mut self, events: &UnboundedSender<Event>) {
        if self.video.take().is_some() {
            let _ = events.send(Event::Video(None));
        }
    }

    fn stop_voice_message(&mut self, events: &UnboundedSender<Event>) {
        if self.voice_message.take().is_some() {
            let _ = events.send(Event::VoiceMessage(None));
        }
    }

    /// Plays a voice message on from where it paused, or from the start in
    /// place of any other once its recording downloads. With `moved_to`, it
    /// moves there instead, playing or paused as it was, or in place of any
    /// other waits there paused.
    fn play_voice_message(
        &mut self,
        (room, item, index): (String, String, usize),
        speakers: Option<String>,
        tuning: crate::chat::VoiceTuning,
        moved_to: Option<u64>,
        events: &UnboundedSender<Event>,
    ) {
        if let Some(player) = self.voice_message.as_mut().filter(|player| {
            let playback = &player.playback;
            playback.room == room && playback.item == item && playback.index == index
        }) {
            player.tune(tuning);
            match moved_to {
                Some(at) => player.move_to(at),
                None => player.set_playing(true),
            }
            let _ = events.send(Event::VoiceMessage(Some(player.playback.clone())));
            return;
        }
        self.voice_message = None;
        // A recording not yet sent plays from its file.
        if let Some(path) = item.strip_prefix(crate::chat::RECORDED) {
            let path = std::path::PathBuf::from(path);
            let playback = VoicePlayback {
                room,
                item,
                index,
                ..Default::default()
            };
            let player = crate::voice_message::Player::start(
                playback,
                speakers,
                tuning,
                moved_to,
                async move { tokio::fs::read(&path).await.map_err(anyhow::Error::from) },
            );
            let _ = events.send(Event::VoiceMessage(Some(player.playback.clone())));
            self.voice_message = Some(player);
            return;
        }
        let url = self
            .channels
            .shown_mut(&room)
            .and_then(|channel| channel.attachment(&item, index))
            .map(|recording| recording.url.clone());
        let playback = VoicePlayback {
            room,
            item,
            index,
            ..Default::default()
        };
        let Some(url) = url else {
            let _ = events.send(Event::VoiceMessage(Some(VoicePlayback {
                error: Some("This voice message is no longer available.".into()),
                ..playback
            })));
            return;
        };
        let discord = self.discord.clone();
        let player =
            crate::voice_message::Player::start(playback, speakers, tuning, moved_to, async move {
                discord.download_now(&url, MAX_VOICE_MESSAGE_BYTES).await
            });
        let _ = events.send(Event::VoiceMessage(Some(player.playback.clone())));
        self.voice_message = Some(player);
    }

    /// Plays an attachment's video in place of its poster, as it downloads,
    /// in place of any other.
    fn play_video(
        &mut self,
        room: String,
        item: String,
        index: usize,
        frame: (u32, u32),
        speakers: Option<String>,
        events: &UnboundedSender<Event>,
    ) {
        let mut video = self.new_video(room, item, index);
        let found = self
            .channels
            .shown_mut(&video.room)
            .and_then(|channel| channel.attachment(&video.item, index))
            .and_then(|attachment| Some((attachment.video_url.clone()?, attachment.size)));
        let Some((url, size)) = found else {
            video.loading = false;
            video.error = Some("This video is no longer available.".into());
            let _ = events.send(Event::Video(Some(video)));
            return;
        };
        self.start_video(video, url, size, frame, speakers, events);
    }

    /// Readies the video the pointer is on, as a browser does a video it
    /// may play: a worker waits to play it, and the connection its file
    /// comes on opens with a byte of it.
    fn warm_video(&mut self, room: &str, item: &str, index: usize) {
        let url = self
            .channels
            .shown_mut(room)
            .and_then(|channel| channel.attachment(item, index))
            .and_then(|attachment| attachment.video_url.clone());
        let Some(url) = url else {
            return;
        };
        tokio::task::spawn_blocking(crate::stream_worker::Worker::warm);
        if self.video_warmed.as_deref() == Some(url.as_str()) {
            return;
        }
        self.video_warmed = Some(url.clone());
        let discord = self.discord.clone();
        tokio::spawn(async move {
            if let Err(error) = discord
                .download_part(&url, 0, Some(1), MAX_VIDEO_BYTES)
                .await
            {
                tracing::debug!(error = format!("{error:#}"), "could not ready a video");
            }
        });
    }

    /// A video about to play, at the last one's volume.
    fn new_video(&mut self, room: String, item: String, index: usize) -> Video {
        self.video = None;
        Video {
            room,
            item,
            index,
            frames: None,
            duration_ms: None,
            size: None,
            loading: true,
            playing: true,
            ended: false,
            sound: false,
            muted: self.video_sound.1,
            volume: self.video_sound.0,
            speed: 1.0,
            error: None,
        }
    }

    /// Downloads the video at `url` (`size` bytes, when known) as it plays.
    fn start_video(
        &mut self,
        mut video: Video,
        url: String,
        size: Option<u64>,
        frame: (u32, u32),
        speakers: Option<String>,
        events: &UnboundedSender<Event>,
    ) {
        let directory = backcord_discord::cache::videos()
            .unwrap_or_else(|| std::env::temp_dir().join("backcord-videos"));
        let discord = self.discord.clone();
        let fetch = move |from, to| {
            let (discord, url) = (discord.clone(), url.clone());
            async move { discord.download_part(&url, from, to, MAX_VIDEO_BYTES).await }
        };
        match crate::playback::Playback::start(
            video.clone(),
            &directory,
            size,
            frame,
            speakers,
            fetch,
        ) {
            Ok(playback) => {
                let _ = events.send(Event::Video(Some(playback.video.clone())));
                self.video = Some(playback);
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "could not play a video");
                video.loading = false;
                video.error = Some("BACKCORD couldn't play this video.".into());
                let _ = events.send(Event::Video(Some(video)));
            }
        }
    }

    /// Waits for Discord. Cancel safe: the chat actor handles what it returns.
    pub(crate) async fn wait(&mut self) -> Wake {
        tokio::select! {
            snapshot = changed(&mut self.states) => Wake::Snapshot(snapshot),
            event = next_live(&mut self.live) => Wake::Live(event),
            Some(finished) = self.finished.recv() => Wake::Finished(finished),
            _ = self.saving.tick() => Wake::Save,
            wake = next_video(&mut self.video) => Wake::Video(wake),
            report = next_voice_message(&mut self.voice_message) => Wake::VoiceMessage(report),
        }
    }

    pub(crate) fn handle(&mut self, wake: Wake, events: &UnboundedSender<Event>) {
        match wake {
            Wake::Snapshot(Some(snapshot)) => {
                let online = snapshot.status == Status::Online;
                if !online && !snapshot.servers.is_empty() {
                    backcord_discord::startup::cached_shown();
                }
                // Live events stop with the connection: kept channels load
                // their latest page again when opened, and messages sent
                // while disconnected arrive with the open one's.
                if !online && self.online {
                    self.channels.missed();
                }
                // The thread open beside it missed them too.
                if online && !self.online {
                    for channel in self
                        .channels
                        .open
                        .iter_mut()
                        .chain(&mut self.channels.aside)
                    {
                        channel.refresh(&self.discord, &self.done);
                    }
                }
                // Bot Accounts: a bot has no quests.
                let bot = backcord_discord::botlogin::active();
                if online && !self.online && !bot {
                    self.quests.start(&self.discord, events);
                }
                self.online = online;
                // A thread a message leads to shows its new count on the link.
                for channel in self
                    .channels
                    .open
                    .iter_mut()
                    .chain(&mut self.channels.aside)
                {
                    if channel.loaded && channel.links_changed(&snapshot) {
                        render::publish(channel, &self.discord, &self.done, events);
                    }
                }
                let _ = events.send(Event::Discord(snapshot));
                if let Some(channel) = &mut self.channels.open {
                    render::send_topic(channel, &self.discord, events, false);
                }
            }
            Wake::Live(Some(event)) => {
                live(event, &self.discord, &mut self.channels, &self.done, events);
            }
            Wake::Finished(done) => {
                finished(
                    done,
                    Some(&self.discord),
                    &mut self.channels,
                    &self.done,
                    events,
                );
            }
            Wake::Save => self.channels.save(),
            Wake::Video(wake) => {
                if let Some(playback) = &mut self.video {
                    playback.handle(wake);
                    let _ = events.send(Event::Video(Some(playback.video.clone())));
                }
            }
            Wake::VoiceMessage(report) => {
                if let Some(player) = &mut self.voice_message {
                    let gone = report.is_none();
                    let playing = player.handle(report);
                    let _ = events.send(Event::VoiceMessage(
                        (!gone).then(|| player.playback.clone()),
                    ));
                    if !playing {
                        self.voice_message = None;
                    }
                }
            }
            Wake::Snapshot(None) | Wake::Live(None) => {}
        }
    }
}

/// What the playing video next does, or never without one.
async fn next_video(video: &mut Option<crate::playback::Playback>) -> crate::playback::Wake {
    match video {
        Some(playback) => playback.wait().await,
        None => std::future::pending().await,
    }
}

/// What the voice message playing next tells, or never without one.
async fn next_voice_message(
    player: &mut Option<crate::voice_message::Player>,
) -> Option<crate::voice_message::Report> {
    match player {
        Some(player) => player.wait().await,
        None => std::future::pending().await,
    }
}

/// The next snapshot, or never after the connection is gone.
async fn changed(states: &mut Option<watch::Receiver<Arc<Snapshot>>>) -> Option<Arc<Snapshot>> {
    let Some(receiver) = states else {
        return std::future::pending().await;
    };
    if receiver.changed().await.is_err() {
        *states = None;
        return None;
    }
    Some(receiver.borrow_and_update().clone())
}

/// The next message event, or never after the connection is gone.
async fn next_live(
    live: &mut Option<broadcast::Receiver<Live>>,
) -> Option<Result<Live, RecvError>> {
    let Some(receiver) = live else {
        return std::future::pending().await;
    };
    match receiver.recv().await {
        Err(RecvError::Closed) => {
            *live = None;
            None
        }
        event => Some(event),
    }
}

/// Why Discord commands fail when no account is linked.
pub(crate) const NOT_LINKED: &str = "Discord isn't linked on this device.";

/// Answers a command for Discord while Discord isn't running, which `why`
/// explains: it fails, so nothing waits on it.
pub(crate) fn without(command: Command, why: &str, events: &UnboundedSender<Event>) {
    let (done, _) = tokio::sync::mpsc::unbounded_channel();
    self::command(command, Err(why), &mut Channels::default(), &done, events);
}

#[cfg(test)]
mod tests;
