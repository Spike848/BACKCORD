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
    message::{
        Message, Page, Reaction as DiscordReaction, Reply as DiscordReply, Shown, same_emoji,
    },
    service::{Discord, Live, Snapshot, Status},
};
use tokio::{
    sync::{
        broadcast::{self, error::RecvError},
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::{JoinHandle, JoinSet},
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
    discord::{self, AGED_MESSAGES, FULL_CHANNELS, KEPT_CHANNELS, KEPT_MESSAGES},
    mention::{Mentioned, Target},
    network::Network,
    played::{self, Played, Reach, Shelf},
    voice_message::{Player, Recording},
};

mod account;
mod app_commands;
mod audit_log;
pub mod auto_bump;
mod automod;
mod badge_farm;
mod billing;
mod bookmarks;
mod channels;
mod commands;
mod community;
mod data_privacy;
mod delete_all;
mod drafts;
pub use drafts::flush as flush_drafts;
mod channel_extras;
mod developer_tools;
mod events;
mod explore;
mod export;
mod expressions;
mod family;
mod for_you;
mod game_mentions;
mod gifs;
pub(crate) use gifs::favorite_key;
mod henchmen;
mod hypesquad;
mod identity;
mod interactions;
mod inventory;
mod kept_search;
pub(crate) mod link;
mod linked;
mod logger;
mod media_wall;
mod membership;
mod open_channel;
mod overwrites;
mod own_people;
mod own_pictures;
mod own_profile;
mod ownership;
mod paced;
pub(crate) use paced::stop_now as stop_paced_now;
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
mod room_template;
pub(crate) use room_template::stop_now as stop_rooms_now;
mod server_backup;
mod server_settings;
mod shop;
mod stage;
mod stickers;
mod unfinished;
mod waiting;
mod wall_links;
pub use waiting::{flush as flush_waiting, waits_in};
mod wipe_dms;
mod wipe_runs;
mod wipe_servers;
pub(crate) use wipe_dms::stop as stop_wipe_dms;
pub(crate) use wipe_servers::{end_count as stop_server_count, stop as stop_wipe_servers};

pub use channels::Channels;
pub use commands::{command, finished, live};
pub use open_channel::{Load, OpenChannel};
pub use render::written_bio;
pub(crate) use render::{emoji_in, mentioned};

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
/// The most saving a file that isn't an attachment takes: it's held in
/// memory first.
const MAX_SAVE_BYTES: usize = 100 * 1024 * 1024;
/// The largest attachment saved: Discord's largest upload.
const MAX_ATTACHMENT_BYTES: u64 = 500 * 1024 * 1024;
/// The largest video or sound file that plays, past Discord's 500 MB limit for
/// Nitro. It plays from disk.
const MAX_PLAYED_BYTES: u64 = 1024 * 1024 * 1024;
/// How long the pointer stays on a video or sound before it's readied, so
/// crossing one on the way elsewhere downloads nothing, and how long readying
/// it may take.
const READY_AFTER: Duration = Duration::from_millis(60);
const READY_WITHIN: Duration = Duration::from_secs(10);
/// How long after a connection what it brought has been read and shown.
const SETTLED: Duration = Duration::from_secs(15);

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
    /// Who wrote a forward's original, by its id.
    Source {
        room: String,
        id: String,
        said: open_channel::ForwardAuthor,
    },
    Sent {
        room: String,
        nonce: String,
        result: Result<Message, String>,
        /// Its [`crate::chat::SendOptions::report`].
        report: Option<u64>,
    },
    /// A message Send Queue holds back until then, as Discord asked; none
    /// once it goes again.
    Queued {
        room: String,
        nonce: String,
        until: Option<std::time::SystemTime>,
    },
    /// Whether a message waits for a connection.
    Offline {
        room: String,
        nonce: String,
        waiting: bool,
    },
    /// The messages the last start left unsent.
    Waiting(Vec<waiting::Waiting>),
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
        /// Data Saver fetched less than the whole: a lighter copy, or none.
        light: bool,
    },
    /// The first frame of a moving preview still downloading.
    FirstFrame {
        room: String,
        url: String,
        frame: Arc<Picture>,
    },
    /// The picture of a file going with the message sent under `nonce`, at
    /// its place among them, decoded from the file itself; none for one that
    /// can't be.
    OwnPicture {
        room: String,
        nonce: String,
        at: usize,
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
    Finished(Box<Done>),
    /// Time to put changed channels on disk.
    Save,
    Video(crate::playback::Wake),
    VoiceMessage(Option<crate::voice_message::Report>),
    /// Data Saver was switched, so many times by now.
    Saver(u64),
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
    /// Ticks only while a channel has changes to save (`unsaved`), so at
    /// rest it wakes nothing.
    saving: tokio::time::Interval,
    unsaved: bool,
    /// The video playing in the open channel or the thread beside it.
    video: Option<crate::playback::Playback>,
    /// How loud the last video played, and whether muted: the next plays
    /// the same.
    video_sound: (f32, bool),
    /// The files of what played lately, or was readied to.
    shelf: Shelf,
    /// The link of the video or sound readied last while the pointer was on
    /// it, and what readies it.
    warming: Option<(String, JoinHandle<()>)>,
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
    /// The media wall's search on its way.
    wall: media_wall::Looking,
    /// The messages not sent yet, as the application last heard of them.
    unsent: Vec<crate::chat::UnsentMessage>,
    /// How many times Data Saver was switched, as the open channels follow.
    saver: u64,
}

impl Drop for Chat {
    /// What changed since the last save goes to disk before BACKCORD closes.
    fn drop(&mut self) {
        for (id, messages) in self.channels.take_changes() {
            backcord_discord::cache::save_messages(&id, messages);
        }
        self.channels.kept.settle();
        crate::message_log::flush();
        crate::send_trail::flush();
        crate::alert_history::flush();
        crate::mutual_scanner::flush();
        crate::member_collect::leave();
    }
}

impl Chat {
    /// Connects when this device has a linked account; without one, there's
    /// nothing to start.
    pub(crate) fn start() -> anyhow::Result<Option<Self>> {
        let token = match backcord_discord::token::load_checked() {
            Ok(token) => token,
            Err(error) if error.is::<backcord_discord::token::NotLinked>() => return Ok(None),
            Err(error) => return Err(error),
        };
        let discord = Discord::start(token)?;
        crate::member_collect::serve(discord.clone());
        // Known already, unless it never connected here.
        if let Some(me) = discord.snapshots().borrow().user_id.as_deref() {
            crate::account_counts::signed_in(me);
        }
        let (done, finished) = tokio::sync::mpsc::unbounded_channel();
        let auto_bump = auto_bump::Task::start(discord.clone(), done.clone());
        // Made once the login's files are in place.
        let channels = Channels::default();
        channels.waiting.load(&done);
        Ok(Some(Self {
            states: Some(discord.snapshots()),
            live: Some(discord.live()),
            discord,
            online: false,
            channels,
            done,
            finished,
            pictures: discord::Pictures::new(),
            saving: {
                let mut saving =
                    tokio::time::interval_at(tokio::time::Instant::now() + SAVE_EVERY, SAVE_EVERY);
                saving.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                saving
            },
            unsaved: false,
            video: None,
            video_sound: (1.0, false),
            shelf: Shelf::default(),
            warming: None,
            voice_message: None,
            _auto_bump: auto_bump,
            quests: quests::Quests::default(),
            badge_farm: badge_farm::BadgeFarm::default(),
            henchmen: henchmen::Henchmen::default(),
            wall: media_wall::Looking::default(),
            unsent: Vec::new(),
            saver: crate::data_saver::switches(),
        }))
    }

    pub(crate) fn service(&self) -> Discord {
        self.discord.clone()
    }

    /// Tells the application once the files' key comes, when it hasn't yet
    /// ([`Event::FilesKeyCame`]).
    pub(crate) fn tell_of_key(&self, events: &UnboundedSender<Event>) {
        if !backcord_discord::cache::waits_for_key() {
            return;
        }
        // Weak: the stream still ends with the backend.
        let events = events.downgrade();
        let session = backcord_discord::cache::current_session();
        tokio::spawn(async move {
            backcord_discord::cache::key_comes().await;
            if backcord_discord::cache::current_session() == session
                && let Some(events) = events.upgrade()
            {
                let _ = events.send(Event::FilesKeyCame);
            }
        });
    }

    pub(crate) fn command(&mut self, command: Command, events: &UnboundedSender<Event>) {
        self.carry_out(command, events);
        self.tell_unsent(events);
    }

    /// Tells the application of the messages not sent yet, when they changed.
    fn tell_unsent(&mut self, events: &UnboundedSender<Event>) {
        let unsent = self.channels.unsent(&self.discord);
        if unsent != self.unsent {
            self.unsent.clone_from(&unsent);
            let _ = events.send(Event::Unsent(Arc::new(unsent)));
        }
    }

    fn carry_out(&mut self, command: Command, events: &UnboundedSender<Event>) {
        match command {
            Command::Discord(DiscordCommand::Pictures(urls)) => {
                self.pictures.fetch(&self.discord, urls, events);
                return;
            }
            Command::Discord(DiscordCommand::CancelPictures(urls)) => {
                self.pictures.cancel(&urls);
                return;
            }
            Command::Discord(DiscordCommand::MediaWall {
                place,
                query,
                offset,
            }) => {
                let discord = Ok(&self.discord);
                let task = media_wall::look(discord, place, query, offset, events);
                self.wall.follow(task);
                return;
            }
            Command::Discord(DiscordCommand::StopMediaWall) => {
                self.wall.stop();
                return;
            }
            Command::Discord(DiscordCommand::PrefetchPictures(urls)) => {
                self.pictures.prefetch(&self.discord, urls);
                return;
            }
            Command::Discord(DiscordCommand::RestPreviews(unused)) => {
                self.channels.rest_previews(unused);
                return;
            }
            Command::Discord(DiscordCommand::Weigh(sheet)) => {
                sheet.add(self.channels.held());
                // Some milliseconds on a large account: beside the messages.
                let discord = self.discord.clone();
                tokio::task::spawn_blocking(move || sheet.add(discord.held()));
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
                self.warm(&room, &item, index);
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
            Command::PlayOn(speakers) => {
                if let Some(playback) = &mut self.video {
                    playback.play_on(speakers.clone());
                }
                if let Some(player) = &self.voice_message {
                    player.play_on(speakers);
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
            Command::StopVoiceMessage => {
                self.stop_voice_message(events);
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
            self.shelf.settle();
            let _ = events.send(Event::Video(None));
        }
    }

    fn stop_voice_message(&mut self, events: &UnboundedSender<Event>) {
        if self.voice_message.take().is_some() {
            self.shelf.settle();
            let _ = events.send(Event::VoiceMessage(None));
        }
    }

    /// Stops what plays from the message `id`, just deleted: its controls
    /// went with it.
    fn stop_deleted(&mut self, id: &str, events: &UnboundedSender<Event>) {
        let video = self.video.as_ref().is_some_and(|playback| {
            let video = &playback.video;
            went(&mut self.channels, id, &video.room, &video.item)
        });
        let voice_message = self.voice_message.as_ref().is_some_and(|player| {
            let playback = &player.playback;
            went(&mut self.channels, id, &playback.room, &playback.item)
        });
        if video {
            self.stop_video(events);
        }
        if voice_message {
            self.stop_voice_message(events);
        }
    }

    /// Plays a voice message on from where it paused, or from the start in
    /// place of any other as its recording downloads. With `moved_to`, it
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
        let (recording, duration_ms) = if let Some(path) = item.strip_prefix(crate::chat::RECORDED)
        {
            (Recording::on_disk(std::path::Path::new(path)), None)
        } else {
            let channel = self.channels.shown_mut(&room);
            let found = channel.and_then(|channel| {
                let attachment = channel.attachment(&item, index)?;
                let url = attachment.url.to_string();
                Some((url, attachment.size, channel.recording_ms(&item, index)))
            });
            let Some((url, size, duration_ms)) = found else {
                let _ = events.send(Event::VoiceMessage(Some(VoicePlayback {
                    room,
                    item,
                    index,
                    error: Some("This voice message is no longer available.".into()),
                    ..Default::default()
                })));
                return;
            };
            let reach = match duration_ms {
                Some(_) => played::VOICE,
                None => played::SOUND,
            };
            let recording = self.shelved(&url).and_then(|(file, warming)| {
                let link = link::Link::new(self.discord.clone(), url);
                let fetch = move |from, to| {
                    let link = link.clone();
                    async move { link.part(from, to).await }
                };
                Recording::downloading(file, warming, size, reach, fetch)
            });
            (recording, duration_ms)
        };
        let playback = VoicePlayback {
            room,
            item,
            index,
            duration_ms,
            ..Default::default()
        };
        match recording {
            Ok(recording) => {
                let player = Player::start(playback, speakers, tuning, moved_to, recording);
                let _ = events.send(Event::VoiceMessage(Some(player.playback.clone())));
                self.voice_message = Some(player);
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "could not play a sound");
                let _ = events.send(Event::VoiceMessage(Some(VoicePlayback {
                    error: Some("BACKCORD couldn't play this voice message.".into()),
                    ..playback
                })));
            }
        }
    }

    /// The file of what's at `url`, with what's there of it already, and what
    /// readies it, when that still goes. What readies another stops: what
    /// plays needs the connection more.
    fn shelved(&mut self, url: &str) -> anyhow::Result<(Arc<Played>, Option<JoinHandle<()>>)> {
        let warming = self.warming.take().and_then(|(readied, task)| {
            if readied == url {
                return Some(task);
            }
            task.abort();
            None
        });
        Ok((self.shelf.take(url, &played_directory())?, warming))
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

    /// Readies the video or sound the pointer is on, as a browser does a video it
    /// may play: its first bytes download, with an MP4's index, and a worker
    /// waits to play a video.
    fn warm(&mut self, room: &str, item: &str, index: usize) {
        let channel = self.channels.shown_mut(room);
        let found = channel.and_then(|channel| {
            let attachment = channel.attachment(item, index)?;
            if let Some(url) = &attachment.video_url {
                return Some((url.clone(), played::VIDEO));
            }
            let url = attachment.url.to_string();
            if channel.recording_ms(item, index).is_some() {
                return Some((url, played::VOICE));
            }
            crate::chat::is_audio_file(&attachment.name).then_some((url, played::SOUND))
        });
        let Some((url, reach)) = found else {
            return;
        };
        if reach == played::VIDEO {
            tokio::task::spawn_blocking(crate::stream_worker::Worker::warm);
        }
        if let Err(error) = self.ready(url, reach) {
            tracing::debug!(error = format!("{error:#}"), "could not ready a file");
        }
    }

    /// Downloads the start of what's at `url` in the background, in place of
    /// what was readied before.
    fn ready(&mut self, url: String, reach: Reach) -> anyhow::Result<()> {
        if let Some((readied, task)) = &self.warming {
            if *readied == url && !task.is_finished() {
                return Ok(());
            }
            task.abort();
        }
        self.warming = None;
        let file = self.shelf.take(&url, &played_directory())?;
        if file.warmed() {
            return Ok(());
        }
        let link = link::Link::new(self.discord.clone(), url.clone());
        let task = tokio::spawn(async move {
            tokio::time::sleep(READY_AFTER).await;
            let warm = played::warm(&file, reach, |from, to| link.part(from, to));
            match tokio::time::timeout(READY_WITHIN, warm).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::debug!(error = format!("{error:#}"), "could not ready a file");
                }
                Err(_) => tracing::debug!("readying a file took too long"),
            }
        });
        self.warming = Some((url, task));
        Ok(())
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
        let started = self.shelved(&url).and_then(|(file, warming)| {
            let link = link::Link::new(self.discord.clone(), url);
            let fetch = move |from, to| {
                let link = link.clone();
                async move { link.part(from, to).await }
            };
            crate::playback::Playback::start(
                video.clone(),
                file,
                warming,
                size,
                frame,
                speakers,
                fetch,
            )
        });
        match started {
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
        let unsaved = self.channels.unsaved();
        // The first change since the last save begins its wait.
        if unsaved && !self.unsaved {
            self.saving.reset();
        }
        self.unsaved = unsaved;
        tokio::select! {
            snapshot = changed(&mut self.states) => Wake::Snapshot(snapshot),
            event = next_live(&mut self.live) => Wake::Live(event),
            Some(finished) = self.finished.recv() => Wake::Finished(Box::new(finished)),
            _ = self.saving.tick(), if unsaved => Wake::Save,
            wake = next_video(&mut self.video) => Wake::Video(wake),
            report = next_voice_message(&mut self.voice_message) => Wake::VoiceMessage(report),
            switches = crate::data_saver::switched(self.saver) => Wake::Saver(switches),
        }
    }

    pub(crate) fn handle(&mut self, wake: Wake, events: &UnboundedSender<Event>) {
        let learns = matches!(wake, Wake::Live(_) | Wake::Snapshot(_));
        self.take_in(wake, events);
        // A profile on screen follows its person's new name, avatar or tag,
        // whichever way it came.
        if learns {
            for user in self.discord.changed_profiles() {
                let _ = events.send(Event::ProfileChanged { user });
            }
        }
        self.tell_unsent(events);
    }

    fn take_in(&mut self, wake: Wake, events: &UnboundedSender<Event>) {
        match wake {
            Wake::Snapshot(Some(snapshot)) => {
                if let Some(me) = snapshot.user_id.as_deref() {
                    crate::account_counts::signed_in(me);
                }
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
                        // The previews the outage failed come now.
                        if channel.retry_failed() {
                            render::publish(channel, &self.discord, &self.done, events);
                        }
                    }
                    self.pictures.came_back(&self.discord, events);
                }
                // Bot Accounts: a bot has no quests.
                let bot = backcord_discord::botlogin::active();
                if online && !self.online && !bot {
                    self.quests.start(&self.discord, events);
                }
                // Reading everything the connection brought frees much more
                // than it keeps.
                if online && !self.online {
                    crate::memory::free_unused(SETTLED);
                }
                self.online = online;
                // A thread a message leads to shows its new count on the link,
                // and the messages' menus what this account may do now.
                for channel in self
                    .channels
                    .open
                    .iter_mut()
                    .chain(&mut self.channels.aside)
                {
                    if channel.outdated(&snapshot) {
                        render::publish(channel, &self.discord, &self.done, events);
                    }
                }
                let _ = events.send(Event::Discord(snapshot));
                if let Some(channel) = &mut self.channels.open {
                    render::send_topic(channel, &self.discord, events, false);
                }
            }
            Wake::Live(Some(event)) => {
                let deleted = match &event {
                    Ok(Live::Deleted { id, .. }) => Some(id.clone()),
                    _ => None,
                };
                live(event, &self.discord, &mut self.channels, &self.done, events);
                if let Some(id) = deleted {
                    self.stop_deleted(&id, events);
                }
            }
            Wake::Finished(done) => {
                let mut done = *done;
                // Previews of one room that came together show together,
                // rather than the timeline being made anew for each.
                while matches!(done, Done::Picture { .. })
                    && let Ok(next) = self.finished.try_recv()
                {
                    match (std::mem::replace(&mut done, next), &done) {
                        (
                            Done::Picture {
                                room,
                                url,
                                picture,
                                light,
                            },
                            Done::Picture { room: next, .. },
                        ) if room == *next => {
                            if let Some(channel) = self.channels.get_mut(&room) {
                                if light {
                                    channel.light_picture(url, picture);
                                } else {
                                    channel.picture(url, picture);
                                }
                            }
                        }
                        (last, _) => finished(
                            last,
                            Some(&self.discord),
                            &mut self.channels,
                            &self.done,
                            events,
                        ),
                    }
                }
                finished(
                    done,
                    Some(&self.discord),
                    &mut self.channels,
                    &self.done,
                    events,
                );
            }
            Wake::Saver(switches) => {
                self.saver = switches;
                follow_saver(&mut self.channels, &self.discord, &self.done, events);
            }
            Wake::Save => self.channels.save(),
            Wake::Video(wake) => {
                if let Some(playback) = &mut self.video {
                    let shows = wake.shows();
                    playback.handle(wake);
                    if shows {
                        let _ = events.send(Event::Video(Some(playback.video.clone())));
                    }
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
                        self.shelf.settle();
                    }
                }
            }
            Wake::Snapshot(None) | Wake::Live(None) => {}
        }
    }
}

/// Data Saver was switched: the open channel and the thread beside it show
/// so at once, though nothing comes in them. Those kept follow as they open.
fn follow_saver(
    channels: &mut Channels,
    discord: &Discord,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    for channel in channels.open.iter_mut().chain(&mut channels.aside) {
        render::publish(channel, discord, done, events);
    }
}

/// Where the files of what plays are.
fn played_directory() -> PathBuf {
    backcord_discord::cache::videos()
        .unwrap_or_else(|| std::env::temp_dir().join("backcord-videos"))
}

/// Whether the timeline's `item` of `room` is the message `id`, deleted, and
/// no longer shows: what Message Logger keeps does.
fn went(channels: &mut Channels, id: &str, room: &str, item: &str) -> bool {
    render::sent_id(item) == Some(id)
        && channels
            .shown_mut(room)
            .is_none_or(|channel| channel.sent_message(item).is_none())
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

/// An error as a person reads it: what failed, without the causes under it
/// (statuses, routes), which go to the log.
fn in_words(error: &anyhow::Error) -> String {
    tracing::warn!(error = format!("{error:#}"), "told of a failure");
    error.to_string()
}

/// How long until a list Discord refused, right after it made something for
/// it, is asked for once more.
const LIST_AGAIN: Duration = Duration::from_secs(2);

/// What a list holds after a change: all Discord sent, or only what it
/// made.
enum Listed<T, M> {
    All(T),
    Only(M),
}

/// Lists again after a change Discord took. A refusal of the list isn't one
/// of what it `made`, which would then be made twice: the list is asked for
/// once more after `pause`, and what was made stands without it.
async fn listed_after<T, M, F, Work>(
    made: Option<M>,
    pause: Duration,
    mut list: Work,
) -> anyhow::Result<Listed<T, M>>
where
    Work: FnMut() -> F,
    F: Future<Output = anyhow::Result<T>>,
{
    let first = list().await;
    let Some(made) = made.filter(|_| first.is_err()) else {
        return first.map(Listed::All);
    };
    tokio::time::sleep(pause).await;
    Ok(match list().await {
        Ok(all) => Listed::All(all),
        Err(error) => {
            tracing::info!(
                error = format!("{error:#}"),
                "Discord made something but didn't list it"
            );
            Listed::Only(made)
        }
    })
}

/// Answers a command for Discord while Discord isn't running, which `why`
/// explains: it fails, so nothing waits on it.
pub(crate) fn without(command: Command, why: &str, events: &UnboundedSender<Event>) {
    let (done, _) = tokio::sync::mpsc::unbounded_channel();
    self::command(command, Err(why), &mut Channels::default(), &done, events);
}

#[cfg(test)]
mod tests;
