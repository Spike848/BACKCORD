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
mod bookmarks;
mod channels;
mod commands;
mod community;
mod delete_all;
mod events;
mod explore;
mod export;
mod expressions;
mod gifs;
mod interactions;
mod linked;
mod membership;
mod open_channel;
mod overwrites;
mod own_profile;
mod ownership;
mod people;
mod reaction_notices;
mod render;
mod roles;
mod security;
mod server_settings;
mod stage;
mod stickers;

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
/// The largest YouTube video file played: hours of it, as yt-dlp picks.
const MAX_YOUTUBE_BYTES: u64 = 4 << 30;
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
    /// yt-dlp found a YouTube video's file, or why not.
    YouTube(Result<String, &'static str>),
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
    /// The YouTube video yt-dlp looks for the file of, to play in place of
    /// `video`.
    youtube: Option<Finding>,
    /// The voice message playing, or paused, in the open channel or the
    /// thread beside it.
    voice_message: Option<crate::voice_message::Player>,
    /// Auto-bump, while the account is linked.
    _auto_bump: auto_bump::Task,
}

impl Drop for Chat {
    /// What changed since the last save goes to disk before BACKCORD closes.
    fn drop(&mut self) {
        for channel in self
            .channels
            .open
            .iter_mut()
            .chain(&mut self.channels.recent)
        {
            if let Some((id, messages)) = channel.take_changes() {
                backcord_discord::cache::save_messages(&id, messages);
            }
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
            youtube: None,
            voice_message: None,
            _auto_bump: auto_bump,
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
                youtube,
            } => {
                let video = self.fresh_video(room, item, index);
                self.play_video(video, (width, height), speakers, youtube, events);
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
        let finding = self.youtube.take().is_some();
        if self.video.take().is_some() || finding {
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

    /// A video about to play, loading, as loud as the last played.
    fn fresh_video(&self, room: String, item: String, index: usize) -> Video {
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
            error: None,
        }
    }

    /// Plays an attachment's video in place of its poster, as it downloads,
    /// in place of any other; a YouTube card's once yt-dlp finds its file.
    fn play_video(
        &mut self,
        mut video: Video,
        frame: (u32, u32),
        speakers: Option<String>,
        youtube: Option<crate::youtube::YouTube>,
        events: &UnboundedSender<Event>,
    ) {
        self.video = None;
        self.youtube = None;
        if let Some(youtube) = youtube {
            self.find_youtube(video, frame, speakers, youtube, events);
            return;
        }
        let found = self
            .channels
            .shown_mut(&video.room)
            .and_then(|channel| channel.attachment(&video.item, video.index))
            .and_then(|attachment| Some((attachment.video_url.clone()?, attachment.size)));
        let Some((url, size)) = found else {
            video.loading = false;
            video.error = Some("This video is no longer available.".into());
            let _ = events.send(Event::Video(Some(video)));
            return;
        };
        let discord = self.discord.clone();
        let fetch = move |from, to| {
            let (discord, url) = (discord.clone(), url.clone());
            async move { discord.download_part(&url, from, to, MAX_VIDEO_BYTES).await }
        };
        let playback = crate::playback::Playback::start(
            video.clone(),
            &videos(),
            size,
            frame,
            speakers,
            fetch,
        );
        self.started(video, playback, events);
    }

    /// Asks yt-dlp for a YouTube video's file, which plays once it's found
    /// ([`Self::youtube_found`]). Without yt-dlp, the video says how to
    /// get it.
    fn find_youtube(
        &mut self,
        mut video: Video,
        frame: (u32, u32),
        speakers: Option<String>,
        youtube: crate::youtube::YouTube,
        events: &UnboundedSender<Event>,
    ) {
        let Some(program) = crate::youtube::program() else {
            video.loading = false;
            video.error = Some(crate::youtube::MISSING.into());
            let _ = events.send(Event::Video(Some(video)));
            return;
        };
        let _ = events.send(Event::Video(Some(video.clone())));
        let start_ms = youtube.start_ms;
        let task = tokio::spawn(async move { crate::youtube::resolve(&program, &youtube).await });
        self.youtube = Some(Finding {
            video,
            frame,
            speakers,
            start_ms,
            task: AbortOnDrop(task),
        });
    }

    /// Plays the YouTube video yt-dlp found the file of, from the time its
    /// link gave, or says why it can't.
    fn youtube_found(
        &mut self,
        finding: Finding,
        found: Result<String, &'static str>,
        events: &UnboundedSender<Event>,
    ) {
        let Finding {
            mut video,
            frame,
            speakers,
            start_ms,
            ..
        } = finding;
        let web = match found {
            Ok(url) => backcord_discord::web::Web::new().map(|web| (web, Arc::<str>::from(url))),
            Err(why) => {
                video.loading = false;
                video.error = Some(why.into());
                let _ = events.send(Event::Video(Some(video)));
                return;
            }
        };
        let playback = web.and_then(|(web, url)| {
            let fetch = move |from, to| {
                let (web, url) = (web.clone(), url.clone());
                async move { web.download_part(&url, from, to, MAX_YOUTUBE_BYTES).await }
            };
            crate::playback::Playback::start(video.clone(), &videos(), None, frame, speakers, fetch)
        });
        let playback = playback.map(|mut playback| {
            if start_ms > 0 {
                playback.start_at(start_ms);
            }
            playback
        });
        self.started(video, playback, events);
    }

    /// Keeps a video that started playing, or says it couldn't.
    fn started(
        &mut self,
        mut video: Video,
        playback: anyhow::Result<crate::playback::Playback>,
        events: &UnboundedSender<Event>,
    ) {
        match playback {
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
            found = next_youtube(&mut self.youtube) => Wake::YouTube(found),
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
                if online
                    && !self.online
                    && let Some(channel) = &mut self.channels.open
                {
                    channel.refresh(&self.discord, &self.done);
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
            Wake::YouTube(found) => {
                if let Some(finding) = self.youtube.take() {
                    self.youtube_found(finding, found, events);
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
/// A YouTube video whose file yt-dlp is looking for, and how it's to play.
struct Finding {
    video: Video,
    frame: (u32, u32),
    speakers: Option<String>,
    start_ms: u64,
    task: AbortOnDrop<Result<String, &'static str>>,
}

/// A task that stops when it's dropped, and with it yt-dlp.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn next_youtube(finding: &mut Option<Finding>) -> Result<String, &'static str> {
    match finding {
        Some(finding) => (&mut finding.task.0)
            .await
            .unwrap_or(Err(crate::youtube::FAILED)),
        None => std::future::pending().await,
    }
}

/// Where videos download to while they play.
fn videos() -> std::path::PathBuf {
    backcord_discord::cache::videos()
        .unwrap_or_else(|| std::env::temp_dir().join("backcord-videos"))
}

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
