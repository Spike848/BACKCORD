//! Discord's messages, profiles, embeds and members as BACKCORD's chat shows
//! them.

use super::{channels::SharedPreviews, *};
use backcord_discord::message::MentionTarget;
use backcord_discord::ready::Access;

/// A new Discord message as a notification: who wrote it, by their name in the server,
/// and what it says, or what it carries when it has no text. `verdict` is
/// what BACKCORD's own rules made of it: a keyword notifies as a mention,
/// and Anti Ping takes the mention away.
pub(super) fn notification(
    discord: &Discord,
    guild: Option<&str>,
    message: &Message,
    verdict: backcord_discord::notify_rules::Verdict,
) -> Notification {
    let snapshot = discord.snapshots().borrow().clone();
    let server = guild.and_then(|guild| snapshot.servers.iter().find(|server| server.id == guild));
    let author = discord
        .name(
            guild.unwrap_or(backcord_discord::ready::PRIVATE),
            &message.author_id,
        )
        .unwrap_or_else(|| message.author.clone());
    // A message of components says what its first text does.
    let written = backcord_discord::message::without_sound_tags(&message.content);
    let text = match written.as_ref() {
        "" => message
            .components
            .iter()
            .find_map(|card| {
                let text = card.texts().next()?;
                Some(if card.spoiler {
                    crate::spoiler::HIDDEN
                } else {
                    text
                })
            })
            .unwrap_or_default(),
        content => content,
    };
    let invite = message
        .invite
        .as_ref()
        .map(|invite| invite_text(&snapshot, guild, message, &author, invite));
    let sealed = sealed_words(message);
    let mut english_body = invite.is_some() || sealed.is_some();
    let told = |text: &str| {
        crate::chat::notification_text(&crate::spoiler::hide(
            &discord.render(server.map(|server| &*server.server), text),
        ))
    };
    let mut body = invite
        .or_else(|| sealed.map(str::to_owned))
        .unwrap_or_else(|| told(text));
    if body.is_empty() {
        body = if let Some(carried) = carried(message) {
            // BACKCORD's own words, translated as they show.
            english_body = true;
            carried.into()
        } else if let Some(poll) = &message.poll {
            // As Discord's client says it.
            format!("[poll] {}", poll.question)
        } else if let Some(title) = message
            .embeds
            .iter()
            .find_map(|embed| embed.title.as_deref())
        {
            // Its emoji and mentions by name, as a message's.
            told(title)
        } else {
            english_body = true;
            "Sent a message".into()
        };
    }
    let room = crate::discord::room_id(
        guild.unwrap_or(backcord_discord::ready::PRIVATE),
        &message.channel_id,
    );
    // Place Sounds: whose message it is, for a person's own sound.
    crate::last_notified::note(&room, &message.author_id);
    // Alert History: which message it tells of, for its text to go with it.
    crate::alert_history::note(&room, &body, &message.id);
    Notification {
        room,
        author,
        body,
        avatar: Some(discord.avatar(guild, &message.author_id)),
        mention: verdict.keyword
            || !verdict.ping_quieted
                && message.mentions_me(
                    snapshot.user_id.as_deref().unwrap_or_default(),
                    server.map(|server| &*server.marks),
                ),
        english_body,
        told: crate::chat::Told {
            bypass: verdict.bypass,
            keyword: verdict.keyword.then(|| format!("d:{}", message.id)),
            quiet: !verdict.notify,
        },
    }
}

/// What an encrypted message's notification says, in BACKCORD's own English
/// words: not its cipher text, which tells nothing, nor what it opens to,
/// which the system's list of notifications would keep in the clear.
fn sealed_words(message: &Message) -> Option<&'static str> {
    (crate::security::encrypted_messages() && backcord_discord::secret::is_sealed(&message.content))
        .then_some("Encrypted message")
}

/// What a message with no text carries, in BACKCORD's own English words, as
/// its notification says it; none without a file or a sound.
pub(super) fn carried(message: &Message) -> Option<&'static str> {
    let files = &message.attachments;
    if files.iter().any(|file| file.shown == Shown::Sticker) {
        Some("Sent a sticker")
    } else if files.iter().any(|file| file.image) {
        Some("Sent a picture")
    } else if !files.is_empty() {
        Some("Sent a file")
    } else if !message.sounds.is_empty() {
        Some("Sent a sound")
    } else {
        None
    }
}

/// The Rich Presence invite a message carries, for its card: one to join a
/// game, or asking to be invited to one, with the game it names, or one to
/// listen along on Spotify.
pub(super) fn game_invite(message: &Message, own: bool) -> Option<Arc<crate::chat::GameInvite>> {
    use backcord_discord::message::ActivityInvite;
    let (request, listen, name) = match message.invite.as_ref()? {
        ActivityInvite::Join(name) => (false, false, name.clone()),
        ActivityInvite::JoinRequest(name) => (true, false, name.clone()),
        ActivityInvite::Listen => (false, true, "Spotify".to_owned()),
        ActivityInvite::Started => return None,
    };
    Some(Arc::new(crate::chat::GameInvite {
        request,
        user: message.author_id.clone(),
        channel: message.channel_id.clone(),
        message: message.id.clone(),
        // An invite to listen names no application.
        application: if listen {
            String::new()
        } else {
            message.application_id.clone()?
        },
        name,
        own,
        listen,
    }))
}

/// The soundboard sounds a message carries, for the buttons that play them.
pub(super) fn sounds(message: &Message) -> Vec<crate::chat::MessageSound> {
    message
        .sounds
        .iter()
        .map(|sound| crate::chat::MessageSound {
            id: sound.id.clone(),
            name: sound.name.clone(),
            volume: sound.volume,
            emoji: sound
                .emoji_name
                .clone()
                .filter(|_| sound.emoji_id.is_none()),
            picture: sound
                .emoji_id
                .as_deref()
                .and_then(crate::discord::emoji_picture),
        })
        .collect()
}

/// An activity invite's notification, in Discord's words for where it
/// came: a DM, a group DM or a server's channel.
fn invite_text(
    snapshot: &backcord_discord::service::Snapshot,
    guild: Option<&str>,
    message: &Message,
    author: &str,
    invite: &backcord_discord::message::ActivityInvite,
) -> String {
    use backcord_discord::message::ActivityInvite;
    let group = guild.is_none()
        && snapshot.conversations.iter().any(|conversation| {
            conversation.id == message.channel_id && conversation.person.is_none()
        });
    match (invite, guild.is_some(), group) {
        (ActivityInvite::Started, ..) => format!("{author} started an activity"),
        (ActivityInvite::JoinRequest(game), ..) => {
            format!("{author} has requested an invite to {game}")
        }
        (ActivityInvite::Join(game), true, _) => {
            format!("{author} invited the channel to play {game}")
        }
        (ActivityInvite::Join(game), _, true) => {
            format!("{author} invited the group to play {game}")
        }
        (ActivityInvite::Join(game), ..) => format!("{author} invited you to play {game}"),
        (ActivityInvite::Listen, true, _) => {
            format!("{author} invited the channel to listen on Spotify")
        }
        (ActivityInvite::Listen, _, true) => {
            format!("{author} invited the group to listen on Spotify")
        }
        (ActivityInvite::Listen, ..) => format!("{author} invited you to listen on Spotify"),
    }
}

/// A message as a pinned message or a search result shows it: who wrote
/// it, by their name, avatar and role colour in `server`, or for a DM with
/// none, their own; when; and what it says, and the files it carries.
/// [`with_previews`] brings its pictures.
pub(super) fn found(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    message: &Message,
) -> ChatMessage {
    // Fake Nitro shows links to emoji as emoji.
    let shown = crate::fake_nitro::shown_message(message);
    let message = shown.as_ref().unwrap_or(message);
    let guild = server.map(|server| server.id.as_str());
    let author = discord
        .name(
            guild.unwrap_or(backcord_discord::ready::PRIVATE),
            &message.author_id,
        )
        .unwrap_or_else(|| message.author.clone());
    let ordinary = message.system.is_none();
    let timestamp = message.timestamp();
    let (body, mentions) = rendered(discord, server, &message.content);
    let emoji = custom_emoji(message);
    let me = discord.snapshots().borrow().user_id.clone();
    let (body, notice) = match notice(discord, server, me.as_deref(), message, &author) {
        Some((line, notice)) => (line, Some(notice)),
        None => (body, None),
    };
    ChatMessage {
        id: format!("d:{}", message.id),
        item: format!("d:{}", message.id),
        application_id: message.application_id.clone(),
        flags: message.flags,
        sender: discord::sender_id(&message.author_id),
        spoilers: true,
        avatar: Some(discord.avatar(guild, &message.author_id)),
        decoration: discord.decoration(guild, &message.author_id),
        style: discord
            .style(guild, &message.author_id)
            .map(|style| Arc::new(style.into())),
        color: server.and_then(|server| discord.color(server, &message.author_id)),
        gradient: server.and_then(|server| discord.gradient(server, &message.author_id)),
        bot: message.bot,
        body,
        author,
        formatted: ordinary,
        time: crate::clock::time(timestamp),
        timestamp,
        edited: message.edited,
        edited_at: message.edited_at.map_or(0, |ms| ms / 1000),
        attachments: message
            .attachments
            .iter()
            .filter(|attachment| attachment.shown == Shown::Message)
            .map(|attachment| Attachment {
                name: attachment.name.clone(),
                size: attachment.size,
                image: attachment.image,
                dimensions: attachment.dimensions,
                preview: None,
                preview_failed: false,
                placeholder: None,
                shown_size: attachment.shown_size,
                placement: Placement::Message,
                spoiler: attachment.spoiler,
                video: attachment.video_url.is_some(),
                gif: super::gifs::favorite_gif(attachment),
                url: Some(
                    attachment
                        .link_url
                        .clone()
                        .unwrap_or_else(|| attachment.url.clone()),
                ),
                description: attachment.description.clone(),
                sensitive: attachment.sensitive,
            })
            .collect(),
        mentions,
        // Shown, not voted in: its author can't end it from here either.
        poll: message
            .poll
            .as_ref()
            .map(|poll| chat_poll(poll, false, &emoji)),
        emoji,
        voice: chat_voice(message),
        notice,
        activity: message.activity_instance.clone(),
        game_invite: game_invite(message, me.as_deref() == Some(message.author_id.as_str())),
        sounds: sounds(message),
        used: used_command(discord, guild, server, message),
        ..Default::default()
    }
}

/// The line above an app's answer: who used which command, in `guild`'s
/// names and `server`'s colours, unless it quotes a message instead, as
/// one to a message's command or a button does.
pub(super) fn used_command(
    discord: &Discord,
    guild: Option<&str>,
    server: Option<&backcord_discord::ready::Server>,
    message: &Message,
) -> Option<crate::chat::UsedCommand> {
    if message.reply.is_some() {
        return None;
    }
    let interaction = message.interaction.as_ref()?;
    let name = interaction.name.as_deref()?;
    let user = interaction.user_id.as_str();
    let named = |user: &str, fallback: &str| {
        discord
            .name(guild.unwrap_or(backcord_discord::ready::PRIVATE), user)
            .unwrap_or_else(|| fallback.to_owned())
    };
    // The deprecated object, without a type, answers a slash command.
    let slash = interaction
        .command_type
        .is_none_or(|kind| kind == backcord_discord::message::CHAT_INPUT);
    Some(crate::chat::UsedCommand {
        user: named(user, &interaction.user),
        sender: discord::sender_id(user),
        avatar: (!user.is_empty()).then(|| discord.avatar(guild, user)),
        color: server.and_then(|server| discord.color(server, user)),
        name: if slash {
            format!("/{name}")
        } else {
            name.to_owned()
        },
        // The picker finds a command by its own name, without its
        // subcommands'.
        slash: slash.then(|| name.split(' ').next().unwrap_or(name).to_owned()),
        target: interaction
            .target_user
            .as_ref()
            .map(|(target, fallback)| named(target, fallback)),
    })
}

/// A Discord voice message's recording, as its card shows it.
pub(super) fn chat_voice(message: &Message) -> Option<crate::chat::VoiceMessage> {
    message
        .voice
        .as_ref()
        .map(|voice| crate::chat::VoiceMessage {
            duration_ms: voice.duration_ms,
            waveform: voice.waveform.clone(),
        })
}

/// A Discord message's notice where it's read, in `server` if any, by
/// this account, `me`: its whole line, with `author` its author's name,
/// and how the timeline marks it.
pub(super) fn notice(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    me: Option<&str>,
    message: &Message,
    author: &str,
) -> Option<(String, crate::chat::Notice)> {
    use crate::chat::NoticeKind;
    use backcord_discord::message::{Notice, Reader};
    let guild = server.map_or(backcord_discord::ready::PRIVATE, |server| {
        server.id.as_str()
    });
    let time = |ms: u64| crate::clock::timestamp(i64::try_from(ms / 1000).unwrap_or_default(), 'f');
    let reader = Reader {
        server: server.map(|server| server.name.as_str()),
        me,
        time: &time,
    };
    let named = message.named().map(|named| {
        (
            named.id.clone(),
            discord
                .name(guild, &named.id)
                .unwrap_or_else(|| named.name.clone()),
        )
    });
    let line = message.said(
        author,
        named.as_ref().map(|(_, name)| name.as_str()),
        &reader,
    )?;
    let person = || named.clone().unwrap_or_default();
    let kind = match message.notice.as_ref()? {
        Notice::Pinned(id) => NoticeKind::Pinned(id.as_ref().map(|id| format!("d:{id}"))),
        Notice::Joined => NoticeKind::Joined,
        Notice::ThreadStarted => NoticeKind::ThreadStarted,
        Notice::Called { .. } if message.missed_call(me) => NoticeKind::MissedCall,
        Notice::Call | Notice::Called { .. } => NoticeKind::Call,
        Notice::PollResult => NoticeKind::PollResult,
        Notice::PollClosed(closed) => {
            NoticeKind::PollClosed(Arc::new(poll_closed(closed, &custom_emoji(message))))
        }
        Notice::Added(_) => {
            let (user, name) = person();
            NoticeKind::Added { user, name }
        }
        Notice::Removed(_) => {
            let (user, name) = person();
            NoticeKind::Removed { user, name }
        }
        Notice::Left => NoticeKind::Left,
        Notice::Renamed => NoticeKind::Renamed,
        Notice::IconChanged => NoticeKind::IconChanged,
        Notice::Boosted(_) => NoticeKind::Boosted,
        Notice::Followed => NoticeKind::Followed,
        Notice::DiscoveryRemoved => NoticeKind::DiscoveryRemoved,
        Notice::DiscoveryRelisted => NoticeKind::DiscoveryRelisted,
        Notice::DiscoveryWarning => NoticeKind::DiscoveryWarning,
        Notice::AutoMod => NoticeKind::AutoMod,
        Notice::Subscribed => NoticeKind::Subscribed,
        Notice::StageStarted | Notice::StageEnded | Notice::StageTopic => NoticeKind::Stage,
        Notice::Speaker => NoticeKind::Speaker,
        Notice::RaisedHand => NoticeKind::RaisedHand,
        Notice::SecurityOn(_) | Notice::SecurityOff => NoticeKind::Security,
        Notice::Raid => NoticeKind::Raid,
        Notice::FalseAlarm => NoticeKind::FalseAlarm,
        Notice::Purchased => NoticeKind::Purchased,
        Notice::Upgraded => NoticeKind::Upgraded,
        Notice::InviteReminder => NoticeKind::InviteReminder,
        Notice::StarterMissing => NoticeKind::StarterMissing,
        Notice::JoinRequest => NoticeKind::JoinRequest,
        Notice::Incident => NoticeKind::Incident,
        Notice::Report(_) => {
            let (user, name) = person();
            NoticeKind::Report { user, name }
        }
        Notice::ReportClosed => NoticeKind::ReportClosed,
        Notice::VoiceHangout => NoticeKind::VoiceHangout,
        Notice::FriendAccepted => NoticeKind::FriendAccepted,
    };
    let text = message.notice_words(&reader)?;
    Some((line, crate::chat::Notice { kind, text }))
}

/// How a closed poll went, for its notice's card; `emoji` are its
/// message's, which its winner's goes by.
fn poll_closed(
    closed: &backcord_discord::message::PollClosed,
    emoji: &[CustomEmoji],
) -> crate::chat::PollClosed {
    let count = |votes: u64| usize::try_from(votes).unwrap_or(usize::MAX);
    crate::chat::PollClosed {
        poll: closed.poll.as_ref().map(|id| format!("d:{id}")),
        question: closed.question.clone(),
        total: count(closed.total),
        winner: closed
            .winner
            .as_ref()
            .map(|winner| crate::chat::PollWinner {
                text: winner.text.clone(),
                emoji: winner
                    .emoji
                    .as_ref()
                    .map(|(key, id)| shown_as(emoji, key, id.as_deref())),
                votes: count(winner.votes),
                percent: closed.percent(),
            }),
        tied: closed.tied,
    }
}

/// A Discord poll as a message shows it; `own` is this account's, which
/// may end it.
/// `emoji` are its message's, which its answers' go by.
pub(super) fn chat_poll(
    poll: &backcord_discord::message::Poll,
    own: bool,
    emoji: &[CustomEmoji],
) -> Poll {
    Poll {
        question: poll.question.clone(),
        answers: poll
            .answers
            .iter()
            .map(|answer| PollAnswer {
                id: answer.id,
                text: answer.text.clone(),
                emoji: answer
                    .emoji
                    .as_ref()
                    .map(|(key, id)| shown_as(emoji, key, id.as_deref())),
                votes: answer.votes,
                mine: answer.me,
            })
            .collect(),
        expiry: poll.expiry.map(|expiry| expiry / 1000),
        finalized: poll.finalized,
        multiselect: poll.multiselect,
        can_end: own && !poll.finalized,
    }
}

/// Gives `found`, as [`found`] made them from `messages`, the previews of
/// their first [`crate::chat::FOUND_PICTURES`] pictures each, as the timeline shows
/// them: from the previews the recent channels share, or downloaded a few
/// at a time. One that can't be had is marked so. While some are still
/// coming, `shows` is given `found` with those that came, at most once
/// every [`PICTURES_TOGETHER`]: one slow site used to hold them all back.
pub(super) async fn with_previews(
    discord: &Discord,
    previews: &SharedPreviews,
    messages: &[Message],
    found: &mut [ChatMessage],
    shows: &mut (dyn FnMut(&[ChatMessage]) + Send),
) {
    use futures_util::StreamExt;
    let wanted = wanted_previews(messages, found);
    let cached = |url: &str| {
        previews
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(url)
    };
    let coming = futures_util::stream::iter(wanted)
        .map(|(at, index, url)| async move {
            if let Some(picture) = cached(&url) {
                return (at, index, Some(picture));
            }
            let (mut picture, mut light) = preview(discord, &url, crate::data_saver::on()).await;
            // Data Saver went off as its lighter copy came.
            if light && !crate::data_saver::on() {
                let whole = preview(discord, &url, false).await.0;
                light = whole.is_none();
                picture = whole.or(picture);
            }
            if let Some(picture) = &picture {
                let mut previews = previews
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if light {
                    previews.insert_light(url, picture.clone());
                } else {
                    previews.insert(url, picture.clone());
                }
            }
            (at, index, picture)
        })
        .buffer_unordered(4);
    arriving(coming, found, shows).await;
}

/// How long pictures that arrive wait for others, to show together.
const PICTURES_TOGETHER: Duration = Duration::from_millis(100);

/// Puts each picture that comes, by message and attachment, in `found`,
/// and gives `shows` those that came, but for the last ones, which are the
/// caller's to show.
async fn arriving(
    coming: impl futures_util::Stream<Item = (usize, usize, Option<Arc<Picture>>)>,
    found: &mut [ChatMessage],
    shows: &mut (dyn FnMut(&[ChatMessage]) + Send),
) {
    use futures_util::StreamExt;
    let mut coming = std::pin::pin!(coming);
    // When those that came and don't show yet do.
    let mut due: Option<tokio::time::Instant> = None;
    loop {
        let next = match due {
            Some(due) if due <= tokio::time::Instant::now() => None,
            Some(due) => tokio::time::timeout_at(due, coming.next()).await.ok(),
            None => Some(coming.next().await),
        };
        let Some(next) = next else {
            due = None;
            shows(found);
            continue;
        };
        let Some((at, index, picture)) = next else {
            return;
        };
        let attachment = &mut found[at].attachments[index];
        attachment.preview_failed = picture.is_none();
        attachment.preview = picture;
        due.get_or_insert_with(|| tokio::time::Instant::now() + PICTURES_TOGETHER);
    }
}

/// The previews [`with_previews`] fetches, by message, attachment and
/// address: of each message as [`found`] showed it, which Fake Nitro may
/// have taken the pictures of links to emoji off.
pub(super) fn wanted_previews(
    messages: &[Message],
    found: &[ChatMessage],
) -> Vec<(usize, usize, String)> {
    let mut wanted = Vec::new();
    for (at, (message, found)) in messages.iter().zip(found).enumerate() {
        let fake = crate::fake_nitro::shown_message(message);
        let message = fake.as_ref().unwrap_or(message);
        let shown = message
            .attachments
            .iter()
            .filter(|attachment| attachment.shown == Shown::Message);
        wanted.extend(
            shown
                .zip(&found.attachments)
                .enumerate()
                .filter(|(_, (_, attachment))| attachment.image || attachment.video)
                .filter_map(|(index, (attachment, _))| {
                    // With Data Saver a GIF's video isn't fetched: its still is.
                    let still = attachment
                        .still_url
                        .as_ref()
                        .filter(|_| crate::data_saver::on());
                    let url = still.or(attachment.preview_url.as_ref())?;
                    Some((at, index, url.clone()))
                })
                .take(crate::chat::FOUND_PICTURES),
        );
    }
    wanted
}

/// The tallest a preview shows, a TikTok's in its card: one asked for at a
/// size of its own comes at that size, within this.
const TALLEST_PREVIEW: u32 = 450;

/// How many times a preview's download goes, while it may work later.
const PREVIEW_TRIES: u32 = 4;

/// The GIFs' videos downloading at once, fewer than all the previews' turns:
/// one shows nothing until it's whole, so they leave turns for the pictures,
/// their own stills among them, which show meanwhile.
static VIDEO_TURNS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(5);

/// Previews decoding at once, by half the computer's cores: a page of large
/// photos arriving together would otherwise take every core, and hold each
/// one's full pixels at the same time.
static DECODES: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> = std::sync::LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
    Arc::new(tokio::sync::Semaphore::new((cores / 2).clamp(2, 4)))
});

/// The previews `wanted`, each with its message's place, in the order they
/// download: from the middle of the rows `visible` out, as those hold a few
/// past each end of the view, which would otherwise go before what shows. At
/// the `newest` message there are none past the end, so the view's middle is
/// lower. A GIF's still goes before its video, which it stands in for.
pub(super) fn in_view_first(
    mut wanted: Vec<(u64, String)>,
    visible: &HashSet<u64>,
    newest: Option<u64>,
) -> Vec<String> {
    if wanted.len() > 1 {
        let mut rows: Vec<u64> = visible.iter().copied().collect();
        rows.sort_unstable();
        let at_end = newest.is_some() && rows.last().copied() == newest;
        let middle = if at_end {
            rows.len() * 3 / 4
        } else {
            rows.len() / 2
        };
        wanted.sort_by_key(|(order, url)| {
            let row = rows.partition_point(|row| row < order);
            (row.abs_diff(middle), super::gifs::names_video(url))
        });
    }
    wanted.into_iter().map(|(_, url)| url).collect()
}

/// A picture downloaded and decoded at the timeline's preview size. A
/// download that may work later goes again after 1, 2 and 4 seconds, its
/// turn free meanwhile, so a passing failure doesn't leave a hole. With
/// `saving` it comes as Data Saver has it, and whether that's less than the
/// whole is said beside it.
pub(super) async fn preview(
    discord: &Discord,
    url: &str,
    saving: bool,
) -> (Option<Arc<Picture>>, bool) {
    download_preview(discord, url, saving, &mut |_: &[u8], _: Option<u64>| {}).await
}

/// [`preview`], giving `show` a moving picture's first frame as soon as
/// that much of its file came, rather than once the whole did: a GIF of
/// several megabytes shows at once and plays when it's all in. `most_in`
/// says whether it's a large one more than half in ([`mostly_in`]).
pub(super) async fn preview_coming(
    discord: &Discord,
    url: &str,
    saving: bool,
    most_in: &std::sync::atomic::AtomicBool,
    show: impl Fn(Arc<Picture>) + Send + Sync + 'static,
) -> (Option<Arc<Picture>>, bool) {
    let mut early = EarlyFrame {
        size: preview_size(url),
        next: EARLY_BYTES,
        show: Some(Box::new(show)),
    };
    download_preview(
        discord,
        url,
        saving,
        &mut |data: &[u8], told: Option<u64>| {
            most_in.store(
                mostly_in(data.len(), told),
                std::sync::atomic::Ordering::Relaxed,
            );
            early.coming(data);
        },
    )
    .await
}

/// A preview this long or longer goes on downloading once most of it came,
/// though its row left the view.
const LARGE_PREVIEW: u64 = 1024 * 1024;

/// Whether more than half of a large preview came, of the bytes `told`.
fn mostly_in(came: usize, told: Option<u64>) -> bool {
    told.is_some_and(|told| told >= LARGE_PREVIEW && came as u64 > told / 2)
}

/// How much of a picture's file comes before its first frame is looked for:
/// a smaller file is all in as soon.
const EARLY_BYTES: usize = 64 * 1024;

/// Looks for a moving picture's first frame in its file as it downloads,
/// each time twice as much of it came, and decodes it once, off the
/// download's thread.
struct EarlyFrame {
    size: (u32, u32),
    /// How much of the file it looks at next.
    next: usize,
    /// None once a frame was found.
    show: Option<Box<dyn Fn(Arc<Picture>) + Send + Sync>>,
}

impl EarlyFrame {
    fn coming(&mut self, data: &[u8]) {
        if data.len() < self.next || self.show.is_none() {
            return;
        }
        self.next = data.len().saturating_mul(2);
        if !crate::chat::has_first_frame(data) {
            return;
        }
        let Some(show) = self.show.take() else { return };
        let (data, (width, height)) = (data.to_vec(), self.size);
        tokio::task::spawn_blocking(move || {
            if let Some(frame) = crate::chat::first_frame(&data, width, height) {
                show(Arc::new(frame));
            }
        });
    }
}

/// The size a preview from `url` is decoded to fit.
fn preview_size(url: &str) -> (u32, u32) {
    let scale = backcord_discord::message::picture_scale();
    let side = |side: u32| (f64::from(side) * scale) as u32;
    // A sticker is decoded at the size a message shows it, as Discord draws
    // it, whatever the timeline's preview size is.
    if backcord_discord::ready::is_sticker(url) {
        let side = side(backcord_discord::stickers::MESSAGE_SIZE);
        (side, side)
    } else {
        (side(crate::chat::PREVIEW_WIDTH), side(TALLEST_PREVIEW))
    }
}

/// The picture of the person's own file at `path`, going with a message, at
/// the size its preview shows at, as Discord's copy of it would come.
pub(super) async fn own_picture(path: std::path::PathBuf) -> Option<Arc<Picture>> {
    let scale = backcord_discord::message::picture_scale();
    let side = |side: u32| (f64::from(side) * scale) as u32;
    let size = (
        side(crate::chat::PREVIEW_WIDTH),
        side(crate::chat::PREVIEW_HEIGHT),
    );
    let turn = DECODES.clone().acquire_owned().await.ok();
    tokio::task::spawn_blocking(move || {
        let _turn = turn;
        super::own_pictures::decoded(&path, size)
    })
    .await
    .ok()
    .flatten()
    .map(Arc::new)
}

async fn download_preview(
    discord: &Discord,
    url: &str,
    saving: bool,
    coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
) -> (Option<Arc<Picture>>, bool) {
    let video = super::gifs::names_video(url);
    // A video on disk needs no turn, nor one whose link ran out another;
    // and with Data Saver the whole one costs nothing if it's there.
    let ran_out = super::link::has_run_out(url);
    let mut kept = if video || ran_out || saving {
        discord.kept_picture(url, MAX_PREVIEW_DOWNLOAD_BYTES).await
    } else {
        None
    };
    // A GIF's still shows in its place, and the viewer plays it on a click.
    if saving && video && kept.is_none() {
        return (None, true);
    }
    // In a channel left open overnight, say: Discord would answer that the
    // file is gone.
    let renewed = if ran_out && kept.is_none() {
        super::link::fresh(discord, url).await
    } else {
        None
    };
    let from = renewed.as_deref().unwrap_or(url);
    let lighter = (saving && kept.is_none())
        .then(|| crate::data_saver::lighter(from))
        .flatten();
    let light = lighter.is_some();
    let from = lighter.as_deref().unwrap_or(from);
    let mut tries = 1;
    let data = loop {
        if let Some(data) = kept.take() {
            break data;
        }
        let downloaded = {
            let _turn = if video {
                VIDEO_TURNS.acquire().await.ok()
            } else {
                None
            };
            discord
                .download_coming(from, MAX_PREVIEW_DOWNLOAD_BYTES, &mut *coming)
                .await
        };
        match downloaded {
            Ok(data) => break data,
            Err(error)
                if tries < PREVIEW_TRIES && backcord_discord::api::may_work_later(&error) =>
            {
                tokio::time::sleep(Duration::from_secs(1 << (tries - 1))).await;
                tries += 1;
            }
            Err(error) => {
                let url = backcord_discord::safe_fetch::logged(url);
                tracing::debug!(%error, url, "could not download a preview");
                return (None, light);
            }
        }
    };
    let (size, url) = (preview_size(url), url.to_owned());
    let turn = DECODES.clone().acquire_owned().await.ok();
    let picture = tokio::task::spawn_blocking(move || {
        // Held until the decode ends, which giving the preview up doesn't
        // stop.
        let _turn = turn;
        decode(&url, &data, size)
    })
    .await
    .ok()
    .flatten()
    .map(Arc::new);
    (picture, light)
}

/// A picture downloaded from `url`, decoded to fit `width` by `height`: as
/// Lottie when `url` is a Lottie sticker's, which nothing else is.
pub(super) fn decode(url: &str, data: &[u8], (width, height): (u32, u32)) -> Option<Picture> {
    let picture = if backcord_discord::ready::lottie_sticker(url) {
        crate::chat::decode_lottie(data, width, height)
    } else {
        crate::chat::decode_picture(data, width, height)
    };
    picture.map(|picture| crate::discord::read_kept(url, picture))
}

/// Messages found in a room, as [`found`] shows them, with the room's server.
pub(super) fn found_in(discord: &Discord, room: &str, messages: &[Message]) -> Vec<ChatMessage> {
    let snapshot = discord.snapshots().borrow().clone();
    let server = discord::parse_room(room)
        .and_then(|(guild, _)| snapshot.servers.iter().find(|server| server.id == guild))
        .map(|server| &*server.server);
    messages
        .iter()
        .map(|message| found(discord, server, message))
        .collect()
}

/// Messages a search found in a server, or with [`backcord_discord::ready::PRIVATE`]
/// in DMs, as [`found`] shows them, each with its room.
pub(super) fn hits_in(
    discord: &Discord,
    guild: &str,
    messages: &[Message],
    threads: &[(String, String, Option<String>)],
) -> Vec<SearchHit> {
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == guild)
        .map(|server| &*server.server);
    messages
        .iter()
        .map(|message| SearchHit {
            room: discord::room_id(guild, &message.channel_id),
            message: found(discord, server, message),
            thread: threads
                .iter()
                .find(|(id, ..)| *id == message.channel_id)
                .map(|(_, name, parent)| {
                    let parent = parent
                        .as_deref()
                        .map(|parent| discord::room_id(guild, parent));
                    (name.clone(), parent)
                }),
        })
        .collect()
}

/// The display's scale past which a message of emoji alone, which shows them
/// at 48 pixels, needs more than [`crate::chat::EMOJI_PICTURE_SIZE`].
const SHARP_EMOJI: f64 = 1.25;

/// Whether a message is of emoji alone, as far as its custom ones' size goes:
/// no word is beside them.
fn large_emoji(content: &str) -> bool {
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        if rest[..start].chars().any(char::is_alphanumeric) {
            return false;
        }
        match rest[start..].find('>') {
            Some(end) => rest = &rest[start + end + 1..],
            None => break,
        }
    }
    !rest.chars().any(char::is_alphanumeric)
}

/// The name in a custom emoji's text, `:name:` or `:name~1:`.
fn emoji_name(text: &str) -> &str {
    let name = text.trim_matches(':');
    name.split_once('~').map_or(name, |(name, _)| name)
}

/// A message's custom emoji by name and id, for its texts to be rendered
/// with ([`rendered_among`]).
pub(super) fn named_emoji(emoji: &[CustomEmoji]) -> Vec<(String, String)> {
    emoji
        .iter()
        .map(|emoji| (emoji_name(&emoji.text).to_owned(), emoji.id.clone()))
        .collect()
}

/// What an emoji shows as among its message's: a custom one, with an id, by
/// its text there.
fn shown_as(emoji: &[CustomEmoji], key: &str, id: Option<&str>) -> String {
    id.and_then(|id| emoji.iter().find(|known| known.id == id))
        .map_or(key, |known| known.text.as_str())
        .to_owned()
}

/// The key a message's reaction has in BACKCORD: its emoji, or a custom
/// one's text among the message's emoji, so two of one name are two.
pub(super) fn reaction_key(
    reaction: &backcord_discord::message::Reaction,
    emoji: &[CustomEmoji],
) -> String {
    let id = reaction.emoji.split_once(':').map(|(_, id)| id);
    shown_as(emoji, &reaction.key, id)
}

/// The custom emoji in a message's text, embeds, components, reactions and
/// poll, each once, and by a text of its own: another of one's name as
/// `:name~1:`.
pub(super) fn custom_emoji(message: &Message) -> Vec<CustomEmoji> {
    let mut found = emoji_in(&message.content);
    if backcord_discord::message::picture_scale() > SHARP_EMOJI && large_emoji(&message.content) {
        for emoji in &mut found {
            emoji.picture = backcord_discord::ready::custom_emoji(
                &emoji.id,
                emoji.animated,
                crate::chat::LARGE_EMOJI_PICTURE_SIZE,
            );
        }
    }
    for card in &message.components {
        for text in card.texts().chain(card.rows.iter().flat_map(button_emoji)) {
            for emoji in emoji_in(text) {
                if !found.iter().any(|known| known.id == emoji.id) {
                    found.push(emoji);
                }
            }
        }
    }
    // An embed's Markdown has custom emoji too, animated ones among them,
    // and so does its title.
    for embed in &message.embeds {
        let texts = embed
            .title
            .iter()
            .chain(&embed.description)
            .map(String::as_str)
            .chain(
                embed
                    .fields
                    .iter()
                    .flat_map(|field| [field.name.as_str(), field.value.as_str()]),
            );
        for text in texts {
            for emoji in emoji_in(text) {
                if !found.iter().any(|known| known.id == emoji.id) {
                    found.push(emoji);
                }
            }
        }
    }
    let reactions = message.reactions.iter().filter_map(|reaction| {
        let (_, id) = reaction.emoji.split_once(':')?;
        Some((&reaction.key, id, reaction.animated))
    });
    let answers = message
        .poll
        .iter()
        .flat_map(|poll| &poll.answers)
        .filter_map(|answer| {
            let (key, id) = answer.emoji.as_ref()?;
            Some((key, id.as_deref()?, answer.animated))
        });
    // A closed poll's result has its winner's alone.
    let won = match &message.notice {
        Some(backcord_discord::message::Notice::PollClosed(closed)) => closed.winner.as_ref(),
        _ => None,
    };
    let won = won.and_then(|winner| {
        let (key, id) = winner.emoji.as_ref()?;
        Some((key, id.as_deref()?, winner.animated))
    });
    for (key, id, animated) in reactions.chain(answers).chain(won) {
        match found.iter_mut().find(|known| known.id == id) {
            // Seen in the text as a still, though Discord says it moves.
            Some(known) => {
                if animated && !known.animated {
                    known.animated = true;
                    known.picture = backcord_discord::ready::custom_emoji(
                        id,
                        true,
                        crate::chat::EMOJI_PICTURE_SIZE,
                    );
                }
            }
            None => found.push(CustomEmoji {
                text: key.clone(),
                id: id.to_owned(),
                animated,
                usable: true,
                picture: backcord_discord::ready::custom_emoji(
                    id,
                    animated,
                    crate::chat::EMOJI_PICTURE_SIZE,
                ),
            }),
        }
    }
    // Each text was read on its own, so two of them may have given one name
    // to two emoji.
    for index in 0..found.len() {
        let name = emoji_name(&found[index].text).to_owned();
        let place = found[..index]
            .iter()
            .filter(|known| emoji_name(&known.text) == name)
            .count();
        found[index].text = match place {
            0 => format!(":{name}:"),
            place => format!(":{name}~{place}:"),
        };
    }
    found
}

/// A reply quote's first line as plain text, with the Discord custom emoji
/// that appear in it (each once, with its static or animated picture URL).
pub(super) fn reply_snippet(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    content: &str,
) -> (String, Vec<CustomEmoji>) {
    reply_snippet_with(|text| discord.render(server, text), content)
}

fn reply_snippet_with(
    render: impl FnOnce(&str) -> String,
    content: &str,
) -> (String, Vec<CustomEmoji>) {
    let content = crate::fake_nitro::shown_text(content);
    let hidden = crate::spoiler::hide(&content);
    crate::chat::reply_snippet(&render(&hidden), emoji_in(&hidden))
}

/// The custom emoji in Discord's markup, each by the text it's rendered
/// as: another of one's name as `:name~1:` (`Names::render`).
pub(crate) fn emoji_in(content: &str) -> Vec<CustomEmoji> {
    let found = backcord_discord::message::custom_emoji(content);
    let named = |index: usize| {
        let name = &found[index].name;
        match found[..index]
            .iter()
            .filter(|known| known.name == *name)
            .count()
        {
            0 => format!(":{name}:"),
            place => format!(":{name}~{place}:"),
        }
    };
    let texts: Vec<String> = (0..found.len()).map(named).collect();
    found
        .into_iter()
        .zip(texts)
        .map(|(emoji, text)| CustomEmoji {
            text,
            // Its address says whether it moves, which is how its frames come:
            // Discord serves an animated emoji as a GIF and a still one as a PNG.
            picture: backcord_discord::ready::custom_emoji(
                &emoji.id,
                emoji.animated,
                crate::chat::EMOJI_PICTURE_SIZE,
            ),
            id: emoji.id,
            animated: emoji.animated,
            usable: true,
        })
        .collect()
}

/// The server `room` is in, as `snapshot` has it; none for a DM's.
pub(super) fn server_of<'a>(
    snapshot: &'a Snapshot,
    room: &str,
) -> Option<&'a Arc<backcord_discord::ready::Server>> {
    let (guild, _) = discord::parse_room(room)?;
    snapshot
        .servers
        .iter()
        .find(|server| server.id == guild)
        .map(|server| &server.server)
}

/// What a message written in `room` says, for a notification or a line of
/// text apart from its timeline: whom and what it mentions by their names
/// there.
pub(super) fn said_in(discord: &Discord, room: &str, content: &str) -> String {
    let snapshot = discord.snapshots().borrow().clone();
    let server = server_of(&snapshot, room).map(|server| &**server);
    discord.render(server, content)
}

/// Sends the open server channel's topic, as [`Event::Topic`], when it
/// opens (`opened`), and after that when the topic changes, or the names
/// of people it mentions do.
pub(super) fn send_topic(
    channel: &mut OpenChannel,
    discord: &Discord,
    events: &UnboundedSender<Event>,
    opened: bool,
) {
    if channel.guild == backcord_discord::ready::PRIVATE {
        return;
    }
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == channel.guild)
        .map(|server| &*server.server);
    let raw = server
        .and_then(|server| {
            server
                .text_channels
                .iter()
                .find(|known| known.id == channel.channel)
        })
        .and_then(|known| known.topic.clone());
    let names = raw
        .as_deref()
        .filter(|raw| raw.contains("<@"))
        .map_or(0, |_| discord.names_version_in(&channel.guild));
    let sent = (raw, names);
    if !opened && channel.topic_sent.as_ref() == Some(&sent) {
        return;
    }
    let topic = sent.0.as_deref().map(|raw| topic(discord, server, raw));
    discord.ask_unnamed(&channel.guild);
    channel.topic_sent = Some(sent);
    let _ = events.send(Event::Topic {
        room: channel.room.clone(),
        topic,
    });
}

/// A channel's topic, from Discord's markup, as BACKCORD shows it.
fn topic(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    raw: &str,
) -> Arc<Topic> {
    let (body, mentions) = rendered(discord, server, raw);
    Arc::new(Topic {
        body,
        mentions,
        emoji: emoji_in(raw),
    })
}

/// A forum's topic, its post guidelines, by server and channel id.
pub(super) fn forum_topic(discord: &Discord, guild: &str, forum: &str) -> Option<Arc<Topic>> {
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot.servers.iter().find(|server| server.id == guild)?;
    let raw = server.channel(forum)?.topic.clone()?;
    Some(topic(discord, Some(server), &raw))
}

/// A message's body as BACKCORD shows it, and who and what it mentions there.
pub(super) fn rendered(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    content: &str,
) -> (String, Vec<Mentioned>) {
    rendered_among(discord, server, content, &[])
}

/// [`rendered`] for one of a message's several texts, whose custom emoji
/// `named` are ([`named_emoji`]).
pub(super) fn rendered_among(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    content: &str,
    named: &[(String, String)],
) -> (String, Vec<Mentioned>) {
    let (body, mentions) = discord.render_mentions_among(server, content, named);
    let mentions = mentions
        .into_iter()
        .map(|mention| {
            mentioned(server, mention, |id| {
                server.and_then(|server| discord.color(server, id))
            })
        })
        .collect();
    (body, mentions)
}

/// A mention Discord's markup had, as BACKCORD's; `color` is a member's
/// name's, by user id.
pub(crate) fn mentioned(
    server: Option<&backcord_discord::ready::Server>,
    mention: backcord_discord::message::Mention,
    color: impl Fn(&str) -> Option<u32>,
) -> Mentioned {
    // Only a role's mention has a colour of its own, as in Discord's
    // client. A member's, like @everyone's and @here's, takes the
    // colour of mentions, not that of the member's highest role.
    let (target, color) = match mention.target {
        // Role Colors Everywhere: a member's mention in the colour
        // of their highest coloured role.
        MentionTarget::User(id) => {
            let color = crate::extras::role_colors_everywhere()
                .then(|| color(&id))
                .flatten();
            (Target::User(id), color)
        }
        MentionTarget::Role(id) => {
            let color = server
                .and_then(|server| server.role_colors.get(&id))
                .map(|(_, color)| *color);
            (Target::Role(id), color)
        }
        MentionTarget::Channel(id) => {
            let guild = server.map_or("", |server| server.id.as_str());
            // Local Edits: the colour chosen here for its name.
            let color = backcord_discord::localedit::channel_colour(&id);
            (Target::Channel(discord::room_id(guild, &id)), color)
        }
        MentionTarget::Everyone => (Target::Everyone, None),
        MentionTarget::Time { seconds, style } => (Target::Time { seconds, style }, None),
        MentionTarget::Command(command) => (Target::Command(command), None),
        MentionTarget::Tag(tag) => (Target::Tag(tag), None),
    };
    Mentioned {
        text: mention.text,
        target,
        color,
        at: mention.at,
    }
}

/// The roles a message in a server channel may mention, after @everyone and @here
/// for those allowed them, then the channels it may link with `#`.
pub(super) fn mention_groups(discord: &Discord, room: &str) -> Vec<MentionGroup> {
    let Some((guild, channel)) = discord::parse_room(room) else {
        return vec![];
    };
    let snapshot = discord.snapshots().borrow().clone();
    let Some(server) = snapshot.servers.iter().find(|server| server.id == guild) else {
        return vec![];
    };
    // A voice channel's chat may mention everyone too.
    let everyone = server
        .channel(channel)
        .is_some_and(|known| known.marks.mention_everyone);
    let mut groups = Vec::new();
    if everyone {
        for name in ["everyone", "here"] {
            groups.push(MentionGroup {
                name: name.into(),
                mention: format!("@{name}"),
                color: None,
                channel: false,
                voice: false,
            });
        }
    }
    groups.extend(
        server
            .mentionable(everyone)
            .into_iter()
            .map(|(id, name, color)| MentionGroup {
                name,
                mention: format!("<@&{id}>"),
                color,
                channel: false,
                voice: false,
            }),
    );
    // Its text and voice channels this account can see, in Discord's order.
    let text = server.text_channels().map(|known| (known, false));
    let voice = server.voice_channels().map(|known| (known, true));
    groups.extend(
        text.chain(voice)
            .filter(|(known, _)| known.marks.access != Access::Hidden)
            .map(|(known, voice)| MentionGroup {
                name: known.channel.name.clone(),
                mention: format!("<#{}>", known.channel.id),
                color: None,
                channel: true,
                voice,
            }),
    );
    groups
}

/// A Discord profile as BACKCORD's profile card shows it, with the server's role
/// names, colours and names known now.
/// A profile's badges, as the card shows them.
pub(super) fn chat_badges(badges: Vec<backcord_discord::profile::Badge>) -> Vec<ProfileBadge> {
    badges
        .into_iter()
        .map(|badge| ProfileBadge {
            id: badge.id,
            level_icon: badge.level_icon,
            description: badge.description,
            icon: badge.icon,
            link: badge.link,
            level: badge.level.map(|level| ProfileBadgeLevel {
                kind: level.kind,
                title: level.title,
                progress: level.progress,
                picture: level.picture,
            }),
        })
        .collect()
}

/// A bio in Discord's form as the profile will show it, for the editor's
/// card: its times, its custom emoji by name, and tags in code as typed. A
/// person's tag, whose name only the service knows, stays one.
pub fn written_bio(bio: &str) -> crate::chat::Topic {
    let names = backcord_discord::message::Names::default();
    let (body, mentions) = names.render_mentions(None, bio);
    crate::chat::Topic {
        body,
        mentions: mentions
            .into_iter()
            .map(|mention| mentioned(None, mention, |_| None))
            .collect(),
        emoji: emoji_in(bio),
    }
}

pub(super) fn chat_profile(
    discord: &Discord,
    guild: &str,
    profile: backcord_discord::profile::Profile,
) -> Profile {
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == guild)
        .map(|server| &*server.server);
    let bio_emoji = profile.bio.as_deref().map(emoji_in).unwrap_or_default();
    let (bio, bio_mentions) = profile
        .bio
        .as_deref()
        .map(|bio| rendered(discord, server, bio))
        .unwrap_or_default();
    Profile {
        // Mark User: the name held.
        name: backcord_discord::local_names::held(&profile.user_id)
            .map_or(profile.name, str::to_owned),
        // User PFP and Edit Users: the avatar and banner chosen here.
        avatar: Some(
            backcord_discord::people_plus::avatar(&profile.user_id).unwrap_or(profile.avatar),
        ),
        // What's known of them now, else what the profile itself said: the
        // names forget people not seen for long, while a profile is kept.
        decoration: discord
            .decoration(Some(guild), &profile.user_id)
            .or_else(|| {
                let sku = profile.decoration?;
                Some(backcord_discord::collectibles::picture(sku).into())
            }),
        style: discord
            .style(Some(guild), &profile.user_id)
            .map(|style| Arc::new(style.into())),
        effect: profile.effect,
        // `chat_profile`'s caller adds the frame's layers, which the shop
        // describes.
        frame: Default::default(),
        theme: profile.theme,
        private: profile.private,
        flags: profile.flags,
        banner: backcord_discord::people_plus::banner(&profile.user_id).or(profile.banner),
        accent: profile.accent,
        pronouns: profile.pronouns.unwrap_or_default(),
        bio,
        bio_mentions,
        roles: server
            .map(|server| server.named_roles(&profile.roles))
            .unwrap_or_default()
            .into_iter()
            .map(|(id, name, color)| ProfileRole { id, name, color })
            .collect(),
        created: Some(crate::clock::profile_day(profile.created / 1000)),
        joined: profile
            .joined
            .map(|ms| crate::clock::profile_day(ms / 1000)),
        joined_at: profile.joined,
        // The server whose date `joined` is, drawn beside it.
        server_name: server
            .filter(|_| profile.joined.is_some())
            .map(|server| server.name.clone())
            .unwrap_or_default(),
        server_icon: server
            .filter(|_| profile.joined.is_some())
            .and_then(|server| server.icon.clone()),
        servers: profile
            .mutual_servers
            .into_iter()
            .filter_map(|mutual| {
                let server = snapshot
                    .servers
                    .iter()
                    .find(|server| server.id == mutual.id)?;
                Some(ProfileServer {
                    id: discord::server_id(&server.id),
                    name: server.name.clone(),
                    icon: server.icon.clone(),
                    banner: server.banner.clone(),
                    members: server.member_count,
                    channels: server.text_channels.len() + server.voice_channels.len(),
                    nick: mutual.nick,
                })
            })
            .collect(),
        friends: profile
            .mutual_friends
            .into_iter()
            .map(|friend| ProfileFriend {
                id: friend.id,
                name: friend.name,
                avatar: Some(friend.avatar),
            })
            .collect(),
        tag: discord::server_tag(profile.tag),
        badges: chat_badges(profile.badges),
        bio_emoji,
        // The note comes with its own request; see `fill_profile`.
        note: String::new(),
        connections: profile
            .connections
            .into_iter()
            .map(|connection| ProfileConnection {
                kind: connection.kind,
                name: connection.name,
                verified: connection.verified,
                url: connection.url,
                since: connection.since.map(|ms| crate::clock::day(ms / 1000)),
            })
            .collect(),
        widgets: profile
            .widgets
            .into_iter()
            .map(|widget| crate::chat::ProfileWidget {
                title: widget.title,
                application: widget.application,
                lists_games: widget.lists_games,
                games: widget
                    .games
                    .into_iter()
                    .map(|game| crate::chat::ProfileGame {
                        id: game.id,
                        name: game.name,
                        icon: game.icon,
                        cover: game.cover,
                        comment: game.comment,
                        tags: game.tags,
                    })
                    .collect(),
            })
            .collect(),
        wishlist_place: profile.wishlist.map(|place| crate::chat::WishlistPlace {
            id: place.id,
            private: place.private,
        }),
        // Each tab of the full profile asks for its own when it opens.
        wishlist: Default::default(),
        board_asked: false,
        board_named: false,
        recent: Vec::new(),
        recent_asked: false,
        recent_came: false,
        handle: profile.username,
        id: profile.user_id,
        // What the member list knows; the profile doesn't say.
        presence: None,
        activity: None,
        activities: Default::default(),
    }
}

/// The emoji of a row's buttons and menu options, in Discord's markup.
fn button_emoji(row: &backcord_discord::components::Row) -> Vec<&str> {
    use backcord_discord::components::{Beside, Row};
    if let Row::Select { options, .. } = row {
        return options
            .iter()
            .filter_map(|option| option.emoji.as_deref())
            .collect();
    }
    let buttons = match row {
        Row::Buttons(buttons) => buttons.iter().collect(),
        Row::Text {
            beside: Some(Beside::Button(button)),
            ..
        } => vec![button],
        _ => Vec::new(),
    };
    buttons
        .into_iter()
        .filter_map(|button| button.emoji.as_deref())
        .collect()
}

/// A message's components as BACKCORD shows them, their mentions written as
/// names and their emoji as the message's `named` are.
pub(super) fn chat_card(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    card: &backcord_discord::components::Card,
    named: &[(String, String)],
) -> Card {
    use backcord_discord::components::{Beside as DiscordBeside, Row, Style};
    let plain = |text: &str| discord.render_mentions_among(server, text, named).0;
    let button = |button: &backcord_discord::components::Button| CardButton {
        emoji: button.emoji.as_deref().map(plain),
        label: button.label.clone(),
        style: match button.style {
            Style::Primary => ButtonStyle::Primary,
            Style::Secondary => ButtonStyle::Secondary,
            Style::Success => ButtonStyle::Success,
            Style::Danger => ButtonStyle::Danger,
            Style::Link => ButtonStyle::Link,
            Style::Premium => ButtonStyle::Premium,
        },
        url: button.url.clone(),
        custom_id: button.custom_id.clone(),
        sku_id: button.sku_id.clone(),
        disabled: button.disabled,
    };
    Card {
        framed: card.framed,
        color: card.color,
        spoiler: card.spoiler,
        rows: card
            .rows
            .iter()
            .map(|row| match row {
                Row::Text { text, beside } => {
                    let (text, mentions) = rendered_among(discord, server, text, named);
                    CardRow::Text {
                        text,
                        mentions,
                        beside: beside.as_ref().map(|beside| match beside {
                            DiscordBeside::Thumbnail(slot) => Beside::Thumbnail(*slot),
                            DiscordBeside::Button(each) => Beside::Button(button(each)),
                        }),
                    }
                }
                Row::Media(slot) => CardRow::Media(*slot),
                Row::Separator { divider, large } => CardRow::Separator {
                    divider: *divider,
                    large: *large,
                },
                Row::Buttons(buttons) => CardRow::Buttons(buttons.iter().map(button).collect()),
                Row::Select {
                    text,
                    disabled,
                    kind,
                    custom_id,
                    options,
                    defaults,
                    channel_types,
                    min_values,
                    max_values,
                } => CardRow::Select {
                    text: plain(text),
                    disabled: *disabled,
                    kind: *kind,
                    custom_id: custom_id.clone(),
                    options: options
                        .iter()
                        .map(|option| crate::chat::CardOption {
                            label: option.label.clone(),
                            value: option.value.clone(),
                            description: option.description.clone(),
                            default: option.default,
                            emoji: option.emoji.as_deref().map(plain),
                        })
                        .collect(),
                    defaults: defaults.clone(),
                    channel_types: channel_types.clone(),
                    min_values: *min_values,
                    max_values: *max_values,
                },
                Row::Activity(entry) => {
                    let guild = server.map_or(backcord_discord::ready::PRIVATE, |server| {
                        server.id.as_str()
                    });
                    CardRow::Activity(Box::new(crate::chat::CardActivity {
                        author: discord
                            .name(guild, &entry.author)
                            .unwrap_or_else(|| "Discord user".to_owned()),
                        kind: entry.kind,
                        title: entry.title.clone(),
                        live: entry.live,
                        hours: entry.hours,
                        tracks: entry.tracks,
                        thumbnail: entry.thumbnail,
                    }))
                }
                Row::Checkpoint(checkpoint) => {
                    let mut checkpoint = checkpoint.clone();
                    checkpoint.top_emoji = checkpoint
                        .top_emoji
                        .map(|emoji| discord.render(server, &emoji));
                    CardRow::Checkpoint(checkpoint)
                }
                Row::Unknown => CardRow::Unknown,
            })
            .collect(),
    }
}

/// An embed's title or a field's name: its channels, times and emoji are
/// drawn, but people and roles stay as written, as in Discord's client.
fn rendered_title(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    title: &str,
    named: &[(String, String)],
) -> (String, Vec<Mentioned>) {
    let mut text = String::with_capacity(title.len());
    let mut mentions = Vec::new();
    for (index, piece) in title.split("<@").enumerate() {
        if index > 0 {
            text.push_str("<@");
        }
        let (piece, found) = rendered_among(discord, server, piece, named);
        mentions.extend(
            found
                .into_iter()
                .filter(|found| {
                    matches!(
                        found.target,
                        Target::Channel(_) | Target::Time { .. } | Target::Tag(_)
                    )
                })
                .map(|mut found| {
                    for at in &mut found.at {
                        *at += text.len();
                    }
                    found
                }),
        );
        text.push_str(&piece);
    }
    (text, mentions)
}

/// An embed as BACKCORD shows it, its mentions written as names and its emoji
/// as the message's `named` are.
pub(super) fn chat_embed(
    discord: &Discord,
    server: Option<&backcord_discord::ready::Server>,
    embed: &backcord_discord::embed::Embed,
    named: &[(String, String)],
) -> Embed {
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    // Mentions are kept, not flattened to text, so the window can draw them
    // as links, as it does in a message.
    let (description, description_mentions) = embed
        .description
        .as_deref()
        .map(|description| rendered_among(discord, server, description, named))
        .unwrap_or_default();
    let (title, title_mentions) = embed
        .title
        .as_deref()
        .map(|title| rendered_title(discord, server, title, named))
        .unwrap_or_default();
    Embed {
        color: embed.color,
        provider: text(&embed.provider),
        provider_url: text(&embed.provider_url),
        author: text(&embed.author),
        author_url: text(&embed.author_url),
        author_icon: embed.author_icon.clone(),
        // Its custom emoji as the description's are, for the window to draw.
        title,
        title_mentions,
        url: text(&embed.url),
        description,
        description_mentions,
        fields: embed
            .fields
            .iter()
            .map(|field| {
                let (value, value_mentions) = rendered_among(discord, server, &field.value, named);
                let (name, name_mentions) = rendered_title(discord, server, &field.name, named);
                EmbedField {
                    name,
                    name_mentions,
                    value,
                    value_mentions,
                    inline: field.inline,
                }
            })
            .collect(),
        footer: text(&embed.footer),
        timestamp: embed.timestamp,
        footer_icon: embed.footer_icon.clone(),
        video: embed.video,
        sources: embed.sources.clone(),
    }
}

pub(super) fn chat_member(member: ListedMember) -> ChatMember {
    ChatMember {
        bot: member.bot,
        id: member.user_id,
        name: member.name,
        username: member.username,
        role: Role::Member,
        avatar: Some(member.avatar),
        decoration: member.decoration,
        nameplate: member.nameplate.map(Into::into),
        style: member.style.map(|style| Arc::new(style.into())),
        group: Some(member.group),
        group_icon: member.group_icon,
        role_icon: member.role_icon,
        presence: Some(discord::presence(member.presence)),
        color: member.color,
        activity: member.activity,
        activities: member.activities,
        roles: member.roles,
        timed_out_until: member.timed_out_until,
        tag: discord::server_tag(member.tag),
        boosting_since: member.boosting_since,
    }
}

pub(super) fn publish(
    channel: &mut OpenChannel,
    discord: &Discord,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    // The timeline stays as it is while the messages around one jumped to
    // are on their way.
    if channel.focusing || channel.holds_back() {
        return;
    }
    let messages = channel.publish(discord, done);
    let _ = events.send(Event::Timeline {
        room: channel.room.clone(),
        messages,
    });
}

/// The Discord message id of a sent message's timeline item.
pub(super) fn sent_id(item: &str) -> Option<&str> {
    item.strip_prefix("d:")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures of pins and results show as they come, a slow one holding
    /// up none; all are there at the end, one that failed marked.
    #[tokio::test]
    async fn pictures_show_as_they_come_and_none_waits_for_a_slow_one() {
        use futures_util::StreamExt;
        let picture = || Some(Arc::new(Picture::default()));
        let mut found = vec![
            ChatMessage {
                attachments: vec![Default::default(), Default::default()],
                ..ChatMessage::default()
            },
            ChatMessage {
                attachments: vec![Default::default()],
                ..ChatMessage::default()
            },
        ];
        let coming = futures_util::stream::iter([
            (0, 0, picture(), 600),
            (0, 1, None, 1),
            (1, 0, picture(), 5),
        ])
        .map(|(at, index, picture, wait)| async move {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            (at, index, picture)
        })
        .buffer_unordered(3);
        let has = |found: &[ChatMessage]| -> Vec<(bool, bool)> {
            let files = found.iter().flat_map(|message| &message.attachments);
            files
                .map(|file| (file.preview.is_some(), file.preview_failed))
                .collect()
        };
        let mut shown = Vec::new();
        let mut shows = |found: &[ChatMessage]| shown.push(has(found));
        arriving(coming, &mut found, &mut shows).await;
        assert_eq!(shown, [[(false, false), (false, true), (true, false)]]);
        assert_eq!(has(&found), [(true, false), (false, true), (true, false)]);
    }

    /// An encrypted DM's notification showed its cipher text.
    #[test]
    fn an_encrypted_messages_notification_says_only_that_it_is_one() {
        let message = |content: &str| Message {
            content: content.into(),
            ..Message::default()
        };
        let sealed = message(&format!("{}AAAA", backcord_discord::secret::PREFIX));
        assert_eq!(sealed_words(&sealed), None, "off, it shows as it came");
        crate::security::test_encrypted_messages(true);
        let said = (sealed_words(&sealed), sealed_words(&message("hi")));
        crate::security::test_encrypted_messages(false);
        assert_eq!(said, (Some("Encrypted message"), None));
    }

    /// A closed poll's notice leads to its poll, with its winner's share
    /// and its custom emoji as the message shows it; a tie names nobody.
    #[test]
    fn a_closed_polls_notice_says_how_it_went() {
        use backcord_discord::message::{PollClosed, PollWinner};
        let emoji = [CustomEmoji {
            text: ":pog~1:".into(),
            id: "7".into(),
            animated: false,
            usable: true,
            picture: String::new(),
        }];
        let mut closed = PollClosed {
            poll: Some("5".into()),
            question: "Pizza?".into(),
            total: 3,
            winner: Some(PollWinner {
                text: "Yes".into(),
                emoji: Some((":pog:".into(), Some("7".into()))),
                votes: 2,
                ..PollWinner::default()
            }),
            tied: false,
        };
        let card = poll_closed(&closed, &emoji);
        assert_eq!(card.poll.as_deref(), Some("d:5"));
        assert_eq!(card.total, 3);
        let winner = card.winner.expect("a winner");
        assert_eq!(winner.emoji.as_deref(), Some(":pog~1:"));
        assert_eq!((winner.votes, winner.percent), (2, Some(67)));
        closed.winner = None;
        closed.tied = true;
        let card = poll_closed(&closed, &emoji);
        assert!(card.tied && card.winner.is_none());
    }

    /// A Rich Presence invite's card names its game and who sent it where;
    /// a message without one has none.
    #[test]
    fn a_rich_presence_invite_becomes_its_card() {
        use backcord_discord::message::ActivityInvite;
        let mut message = Message {
            id: "4".into(),
            channel_id: "3".into(),
            author_id: "2".into(),
            application_id: Some("9".into()),
            invite: Some(ActivityInvite::JoinRequest("Factorio".into())),
            ..Message::default()
        };
        let invite = game_invite(&message, false).expect("a card");
        assert_eq!(
            *invite,
            crate::chat::GameInvite {
                request: true,
                user: "2".into(),
                channel: "3".into(),
                message: "4".into(),
                application: "9".into(),
                name: "Factorio".into(),
                own: false,
                listen: false,
            }
        );
        // An invite to listen along names no game.
        message.invite = Some(ActivityInvite::Listen);
        message.application_id = None;
        let listen = game_invite(&message, true).expect("a card");
        assert!(listen.listen && listen.own && listen.application.is_empty());
        assert_eq!(listen.name, "Spotify");
        message.invite = Some(ActivityInvite::Started);
        assert!(game_invite(&message, false).is_none());
    }

    /// A message not sent named its server's channels and roles
    /// "#unknown": it was read as a DM's.
    #[test]
    fn a_message_not_sent_goes_by_its_servers_names() {
        let server = backcord_discord::ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [],
            "channels": [{"id": "11", "type": 0, "name": "general", "position": 0}],
        }))
        .unwrap();
        let snapshot = Snapshot {
            servers: vec![server.into()],
            ..Snapshot::default()
        };
        let names = backcord_discord::message::Names::default();
        let here = server_of(&snapshot, &discord::room_id("10", "11")).map(|server| &**server);
        assert_eq!(names.render(here, "see <#11>"), "see #general");
        let dm = discord::room_id(backcord_discord::ready::PRIVATE, "11");
        assert!(server_of(&snapshot, &dm).is_none());
    }

    /// Two emoji of one name are two, wherever in the message each is.
    #[test]
    fn a_messages_emoji_of_one_name_are_told_apart() {
        let reaction = |id: &str| DiscordReaction {
            key: ":pog:".into(),
            emoji: format!("pog:{id}"),
            count: 1,
            me: false,
            animated: false,
            burst: 0,
            me_burst: false,
            burst_colors: vec![],
        };
        let message = Message {
            content: "hi <:pog:5>".into(),
            reactions: vec![reaction("5"), reaction("7")],
            ..Message::default()
        };
        let emoji = custom_emoji(&message);
        let texts: Vec<&str> = emoji.iter().map(|emoji| emoji.text.as_str()).collect();
        assert_eq!(texts, [":pog:", ":pog~1:"]);
        let keys: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| reaction_key(reaction, &emoji))
            .collect();
        assert_eq!(keys, texts);
        assert_eq!(
            named_emoji(&emoji)[1],
            ("pog".to_owned(), "7".to_owned()),
            "its other texts are rendered with these"
        );
    }

    /// Discord serves an animated emoji as a GIF and a still one as a PNG, so
    /// the address is what gives BACKCORD an animation to draw at all.
    #[test]
    fn an_animated_emoji_is_asked_for_as_a_gif() {
        let moving = emoji_in("hi <a:party:7>");
        assert!(moving[0].animated);
        assert!(
            moving[0].picture.contains("/emojis/7.webp"),
            "{}",
            moving[0].picture
        );
        let still = emoji_in("hi <:talk:8>");
        assert!(!still[0].animated);
        assert!(
            still[0].picture.contains("/emojis/8.png"),
            "{}",
            still[0].picture
        );
    }

    #[test]
    fn a_message_of_emoji_alone_is_told_from_one_with_words() {
        for alone in ["<:talk:8>", "<:talk:8> <a:party:7>\n🎉", "🎉"] {
            assert!(large_emoji(alone), "{alone}");
        }
        for words in ["hi <:talk:8>", "<:talk:8> hi", "<:talk:8> 5", "a < b"] {
            assert!(!large_emoji(words), "{words}");
        }
    }

    #[test]
    fn only_a_large_preview_over_half_in_goes_on_out_of_view() {
        let large = LARGE_PREVIEW as usize;
        assert!(mostly_in(large / 2 + 1, Some(LARGE_PREVIEW)));
        assert!(!mostly_in(large / 2, Some(LARGE_PREVIEW)));
        assert!(!mostly_in(large - 1, Some(LARGE_PREVIEW - 1)));
        assert!(!mostly_in(large, None));
    }

    #[test]
    fn previews_in_view_download_before_those_past_its_ends() {
        let wanted = |orders: std::ops::Range<u64>| -> Vec<(u64, String)> {
            orders.map(|order| (order, order.to_string())).collect()
        };
        let visible: HashSet<u64> = (10..26).collect();
        // Six rows either side of four in view, 16 to 19.
        let order = in_view_first(wanted(10..26), &visible, Some(90));
        let mut first = order[..4].to_vec();
        first.sort_unstable();
        assert_eq!(first, ["16", "17", "18", "19"]);
        assert_eq!(order.len(), 16);
        // At the newest message, the view is the last rows.
        let order = in_view_first(wanted(10..26), &visible, Some(25));
        assert_eq!(order[0], "22");
        assert_eq!(order.last().unwrap(), "10");
        // A GIF's still goes before its video.
        let gif = ["https://a/cat.mp4", "https://a/cat.png?width=9"];
        let order = in_view_first(gif.map(|url| (12, url.to_owned())).into(), &visible, None);
        assert_eq!(order, [gif[1], gif[0]]);
    }

    #[test]
    fn reply_snippets_keep_static_and_animated_custom_emoji_for_the_first_line() {
        let names = backcord_discord::message::Names::default();
        let (body, emoji) = reply_snippet_with(
            |text| names.render(None, text),
            "**hi** <:AMkiss:123> <a:party:7> `<:code:5>` ||<:secret:9>||\n<:line2:8>",
        );
        // One in code shows its tag, as the message's text does.
        assert_eq!(body, "hi :AMkiss: :party: <:code:5> (spoiler)");
        assert_eq!(emoji.len(), 2);
        assert_eq!(emoji[0].text, ":AMkiss:");
        assert_eq!(emoji[0].id, "123");
        assert!(!emoji[0].animated);
        assert!(emoji[0].picture.contains("/emojis/123.png"));
        assert_eq!(emoji[1].text, ":party:");
        assert_eq!(emoji[1].id, "7");
        assert!(emoji[1].animated);
        assert!(emoji[1].picture.contains("/emojis/7.webp"));
    }
}
