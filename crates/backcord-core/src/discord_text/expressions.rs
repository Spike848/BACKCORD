//! Emoji and Stickers in a Discord server's settings: listing them,
//! uploading, renaming and deleting them as Discord's client does, and
//! reading a picture chosen for a new one. See "Emoji" and "Stickers" in
//! docs/discord/server-settings.md.

use std::path::Path;

use backcord_discord::{
    api,
    server_settings::{BannedUser, GuildEmoji, GuildSticker},
};
use image::{ImageFormat, imageops::FilterType};

use super::{commands::NOT_DISCORD, own_profile::picture, *};
use crate::chat::{
    EmojiAction, Made, PickedPicture, Picture, Pixels, RoleMember, ServerEmoji, ServerPreview,
    ServerSound, ServerSticker, SoundsAction, StickerAction, StickerForm, TagServer,
    TagServerAnswer, file_size,
};
use crate::emoji_studio::{self, EmojiSource, Framing};

/// An emoji as Discord's client sends one: square, at most 128 pixels, and
/// under 256 KB; its preview at the size the upload dialog shows it.
const EMOJI_LIMIT: usize = 256 * 1024;
/// A sticker: within 320 pixels and under 512 KB, with a preview at the
/// size Discord's upload dialog shows it.
const STICKER: u32 = 320;
const STICKER_PREVIEW: u32 = 160;
const STICKER_LIMIT: usize = 512 * 1024;
/// The largest file BACKCORD reads for a sticker before it shrinks it.
const STICKER_FILE: u64 = 10 * 1024 * 1024;

/// Changes that go to Discord one after another, in the order they were
/// made: two on their way at once could land the other way round, and the
/// list fetched after the first come last, with what the second changed.
pub(super) struct Turns(std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>>);

impl Turns {
    pub(super) const fn new() -> Self {
        Self(std::sync::Mutex::new(None))
    }

    /// Does `work` once what was given before is over.
    pub(super) fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        let (over, next) = tokio::sync::oneshot::channel::<()>();
        let before = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(next);
        tokio::spawn(async move {
            // It never says anything: it's dropped when the work ends,
            // however it does.
            if let Some(before) = before {
                let _ = before.await;
            }
            work.await;
            drop(over);
        });
    }
}

/// Emoji's and Stickers' changes.
static CHANGES: Turns = Turns::new();

/// Discord's codes for a server out of emoji slots, static or animated, and
/// for a picture too big.
const TOO_MANY_EMOJI: [u64; 2] = [30008, 30018];
const TOO_BIG: u64 = 50045;

/// What a copied emoji's or sticker's picture is, by its address: a moving
/// emoji comes as an animated WebP, not a GIF as a moving sticker does.
fn copied_mime(item: &crate::application::Copyable) -> &'static str {
    if item.url.contains(".webp") {
        "image/webp"
    } else if item.animated {
        "image/gif"
    } else {
        "image/png"
    }
}

/// Adds emoji and stickers seen in messages to a server, one at a time,
/// answering with [`Event::ExpressionsCopied`].
fn copy_expressions(
    server: String,
    items: Vec<crate::application::Copyable>,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = events.send(Event::ExpressionsCopied {
            added: 0,
            failed: vec![why],
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        use base64::Engine as _;
        let (mut added, mut failed) = (0, Vec::new());
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            }
            let limit = if item.sticker {
                STICKER_LIMIT
            } else {
                EMOJI_LIMIT
            };
            let result = async {
                let data = discord.download(&item.url, limit).await?;
                let mime = copied_mime(item);
                if item.sticker {
                    let file = if item.animated {
                        "sticker.gif"
                    } else {
                        "sticker.png"
                    };
                    let fields = [
                        ("name", item.name.as_str()),
                        ("tags", "slight_smile"),
                        ("description", ""),
                    ];
                    discord
                        .stepping_up(|| discord.create_sticker(&guild, fields, (file, mime, &data)))
                        .await
                } else {
                    let image = format!(
                        "data:{mime};base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(&data)
                    );
                    discord
                        .stepping_up(|| discord.create_emoji(&guild, &item.name, &image))
                        .await
                        .map(drop)
                }
            }
            .await;
            match result {
                Ok(()) => added += 1,
                Err(error) => {
                    tracing::info!(
                        error = format!("{error:#}"),
                        "Discord refused a copied emoji or sticker"
                    );
                    let why = match api::code(&error) {
                        Some(code) if TOO_MANY_EMOJI.contains(&code) => "no free slots".to_owned(),
                        Some(TOO_BIG) => "too big".to_owned(),
                        _ => error.to_string(),
                    };
                    failed.push(format!("{}: {why}", item.name));
                }
            }
        }
        let _ = events.send(Event::ExpressionsCopied { added, failed });
    });
}

/// Acts on Emoji or Stickers, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    if let Command::Discord(DiscordCommand::CopyExpressions { server, items }) = command {
        copy_expressions(server, items, discord, events);
        return None;
    }
    let (server, work) = match command {
        Command::Discord(DiscordCommand::Emoji { server, action }) => (server, Ok(action)),
        Command::Discord(DiscordCommand::Stickers { server, action }) => (server, Err(*action)),
        // A server's preview, for the card that an emoji of it opens.
        Command::Discord(DiscordCommand::ServerPreview { server }) => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let result = Err(discord.err().unwrap_or(NOT_DISCORD).to_owned());
                let _ = events.send(Event::ServerPreview { server, result });
                return None;
            };
            let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
            tokio::spawn(async move {
                let result = server_preview(&discord, &guild).await;
                let _ = events.send(Event::ServerPreview { server, result });
            });
            return None;
        }
        // The server a tag is from, for the tag's card.
        Command::Discord(DiscordCommand::TagServer { server }) => {
            let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
                let result = Err(discord.err().unwrap_or(NOT_DISCORD).to_owned());
                let _ = events.send(Event::TagServer { server, result });
                return None;
            };
            let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
            tokio::spawn(async move {
                let result = tag_server(&discord, &guild).await;
                let _ = events.send(Event::TagServer { server, result });
            });
            return None;
        }
        other => return Some(other),
    };
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = Err(discord.err().unwrap_or(NOT_DISCORD).to_owned());
        let _ = events.send(match work {
            Ok(action) => Event::EmojisChanged {
                server,
                upload: matches!(action, EmojiAction::Upload { .. }),
                result: why,
                emojis: None,
            },
            Err(action) => Event::StickersChanged {
                server,
                form: sticker_form(&action),
                result: why,
                stickers: None,
            },
        });
        return None;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    CHANGES.spawn(async move {
        let event = match work {
            Ok(action) => {
                let upload = matches!(action, EmojiAction::Upload { .. });
                let result = emoji(&discord, &guild, action).await;
                Event::EmojisChanged {
                    server,
                    upload,
                    result,
                    emojis: emojis(&discord, &guild).await.ok(),
                }
            }
            Err(action) => {
                let form = sticker_form(&action);
                let result = sticker(&discord, &guild, action).await;
                Event::StickersChanged {
                    server,
                    form,
                    result,
                    stickers: stickers(&discord, &guild).await.ok(),
                }
            }
        };
        let _ = events.send(event);
    });
    None
}

/// How many of a server's members are around, and whether Discover lists it,
/// for the card of one of its emoji.
async fn server_preview(discord: &Discord, guild: &str) -> Result<ServerPreview, String> {
    let preview = discord
        .guild_preview(guild)
        .await
        .map_err(|error| error.to_string())?;
    Ok(ServerPreview {
        online: preview.online,
        discoverable: preview.discoverable,
    })
}

/// What a server tag's card shows of the server it's from.
async fn tag_server(discord: &Discord, guild: &str) -> TagServerAnswer {
    let profile = discord
        .tag_server(guild)
        .await
        .map_err(|error| error.to_string())?;
    Ok(profile.map(|profile| TagServer {
        name: profile.name,
        icon: profile.icon,
        description: profile.description,
        members: profile.members,
        online: profile.online,
        created_ms: backcord_discord::message::snowflake_ms(guild),
    }))
}

async fn emoji(discord: &Discord, guild: &str, action: EmojiAction) -> Result<(), String> {
    let result = match action {
        EmojiAction::Reload => return Ok(()),
        EmojiAction::Upload {
            name,
            picture: new,
            framing,
        } => {
            let new = emoji_file(new, framing).await?;
            let image = picture(&Some(new));
            let image = image.as_str().unwrap_or_default();
            discord
                .stepping_up(|| discord.create_emoji(guild, &name, image))
                .await
                .map(drop)
        }
        EmojiAction::Rename { id, name } => {
            discord
                .stepping_up(|| discord.rename_emoji(guild, &id, &name))
                .await
        }
        EmojiAction::Delete(id) => {
            discord
                .stepping_up(|| discord.delete_emoji(guild, &id))
                .await
        }
    };
    result.map_err(|error| {
        tracing::info!(error = format!("{error:#}"), "Discord refused an emoji");
        match api::code(&error) {
            Some(code) if TOO_MANY_EMOJI.contains(&code) => {
                "This server does not have any open emoji slots!".to_owned()
            }
            Some(TOO_BIG) => too_big_emoji(),
            _ => format!("Oh no! Something went wrong. {error}"),
        }
    })
}

/// Whether a sticker's form waits for the answer to `action`.
fn sticker_form(action: &StickerAction) -> bool {
    matches!(
        action,
        StickerAction::Upload { .. } | StickerAction::Edit { .. }
    )
}

async fn sticker(discord: &Discord, guild: &str, action: StickerAction) -> Result<(), String> {
    let result = match action {
        StickerAction::Reload => Ok(()),
        StickerAction::Upload { form, file } => {
            let filename = match file.mime {
                "image/gif" => "sticker.gif",
                _ => "sticker.png",
            };
            let fields = [
                ("name", form.name.as_str()),
                ("tags", form.tags.as_str()),
                ("description", form.description.as_str()),
            ];
            discord
                .stepping_up(|| {
                    discord.create_sticker(guild, fields, (filename, file.mime, &file.data))
                })
                .await
        }
        StickerAction::Edit { id, form } => {
            discord
                .stepping_up(|| {
                    discord.edit_sticker(guild, &id, &form.name, &form.tags, &form.description)
                })
                .await
        }
        StickerAction::Delete(id) => {
            discord
                .stepping_up(|| discord.delete_sticker(guild, &id))
                .await
        }
    };
    // Discord's client shows Discord's words.
    result.map_err(|error| {
        tracing::info!(error = format!("{error:#}"), "Discord refused a sticker");
        error.to_string()
    })
}

/// A server's emoji, as Emoji lists them.
pub(super) async fn emojis(discord: &Discord, guild: &str) -> anyhow::Result<Vec<ServerEmoji>> {
    let emojis = discord.guild_emojis(guild).await?;
    Ok(emojis.into_iter().map(server_emoji).collect())
}

pub(super) async fn stickers(discord: &Discord, guild: &str) -> anyhow::Result<Vec<ServerSticker>> {
    let stickers = discord.guild_stickers(guild).await?;
    Ok(stickers.into_iter().map(server_sticker).collect())
}

fn server_emoji(emoji: GuildEmoji) -> ServerEmoji {
    let picture = backcord_discord::ready::custom_emoji(
        &emoji.id,
        emoji.animated,
        crate::chat::EMOJI_PICTURE_SIZE,
    );
    ServerEmoji {
        picture,
        id: emoji.id,
        name: emoji.name,
        animated: emoji.animated,
        available: emoji.available,
        user: emoji.user.map(uploader),
    }
}

pub(super) fn server_sticker(sticker: GuildSticker) -> ServerSticker {
    ServerSticker {
        picture: Some(backcord_discord::ready::sticker(
            &sticker.id,
            sticker.format.into(),
        )),
        id: sticker.id,
        form: StickerForm {
            name: sticker.name,
            tags: sticker.tags,
            description: sticker.description,
        },
        format: sticker.format,
        available: sticker.available,
        user_id: sticker.user_id,
        user: sticker.user.map(uploader),
    }
}

/// Who uploaded an emoji or sticker: their name, and their username under
/// it when it differs.
fn uploader(user: BannedUser) -> RoleMember {
    let (name, username) = match user.global_name {
        Some(name) if name != user.username => (name, Some(user.username)),
        _ => (user.username, None),
    };
    RoleMember {
        id: user.id,
        name,
        username,
        avatar: user.avatar,
    }
}

fn too_big_emoji() -> String {
    format!(
        "That emoji was too big! Emoji must be under {} KB.",
        EMOJI_LIMIT / 1024
    )
}

/// The picture at `path` as a new emoji, for Emoji Studio: its middle,
/// square, 128 pixels, as the dialog first shows it, with the picture kept
/// for the cropping, zooming and turning. A moving picture (GIF, animated
/// PNG or WebP) keeps its file, whose frames are cut as it's sent.
pub(super) fn read_emoji(path: &Path) -> Result<PickedPicture, String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unreadable = || format!("BACKCORD could not read {name}.");
    let size = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or_else(unreadable)?
        .len();
    if size > backcord_discord::profile::PICTURE_LIMIT {
        return Err(format!(
            "{name} is {}; an emoji can be up to {}.",
            file_size(size),
            file_size(backcord_discord::profile::PICTURE_LIMIT)
        ));
    }
    let data = std::fs::read(path).map_err(|_| unreadable())?;
    let not_a_picture = || "Please select a different image, this one is not valid.".to_owned();
    let format = image::guess_format(&data)
        .ok()
        .filter(|format| {
            matches!(
                format,
                ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
            )
        })
        .ok_or_else(not_a_picture)?;
    let moving =
        emoji_studio::moves(&data, format).then(|| (Arc::<[u8]>::from(data.as_slice()), format));
    let limits = crate::decode_limits::sent();
    let decoded = if moving.is_some() {
        // As the file has it, like the frames cut when it's sent.
        let mut reader = image::ImageReader::with_format(std::io::Cursor::new(&data), format);
        reader.limits(limits);
        reader.decode()
    } else {
        crate::still::upright(&data, limits)
    }
    .map_err(|error| {
        tracing::info!(%error, "could not decode an emoji");
        not_a_picture()
    })?;
    let work = emoji_studio::working_copy(&decoded);
    drop(decoded);
    let source = EmojiSource::new(work, moving);
    let first = source.cut(&Framing::default());
    let (mime, file): (&'static str, Arc<[u8]>) = match &source.file {
        Some(file) => ("image/gif", file.clone()),
        None => ("image/png", emoji_studio::png(&first)?.into()),
    };
    let preview = Arc::new(Picture {
        width: first.width(),
        height: first.height(),
        rgba: Pixels::new(first.width(), first.height(), first.into_raw()),
        animation: None,
    });
    Ok(PickedPicture {
        mime,
        data: file,
        preview,
        studio: Some(Arc::new(source)),
    })
}

/// A new emoji's file as Discord takes it, once its dialog is done: a moving
/// picture is cut frame by frame into a GIF (on a thread of its own), and
/// one over the limit is refused.
async fn emoji_file(picture: PickedPicture, framing: Framing) -> Result<PickedPicture, String> {
    let picture = match picture.studio.clone().filter(|source| source.animated()) {
        Some(source) => {
            let gif = tokio::task::spawn_blocking(move || source.render_animated(&framing))
                .await
                .map_err(|_| "Failed to crop the animated image. Please try again.".to_owned())??;
            PickedPicture {
                mime: "image/gif",
                data: gif.into(),
                ..picture
            }
        }
        None => picture,
    };
    if picture.data.len() > EMOJI_LIMIT {
        return Err(too_big_emoji());
    }
    Ok(picture)
}

/// The file at `path` as a new sticker, as Discord's client prepares one:
/// a GIF or an animated PNG goes as it is; a JPEG, or a PNG over 512 KB,
/// becomes a PNG within 320 pixels, keeping its shape. Over 512 KB after
/// that, it's refused.
pub(super) fn read_sticker(path: &Path) -> Result<PickedPicture, String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unreadable = || format!("BACKCORD could not read {name}.");
    let size = std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .ok_or_else(unreadable)?
        .len();
    let too_big = || {
        format!(
            "That sticker was too big! Stickers must be under {}.",
            file_size(STICKER_LIMIT as u64)
        )
    };
    if size > STICKER_FILE {
        return Err(too_big());
    }
    let data = std::fs::read(path).map_err(|_| unreadable())?;
    let unsupported = || "Unsupported file format".to_owned();
    let format = image::guess_format(&data)
        .ok()
        .filter(|format| {
            matches!(
                format,
                ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif
            )
        })
        .ok_or_else(unsupported)?;
    let decoded = crate::still::upright(&data, crate::decode_limits::sent()).map_err(|error| {
        tracing::info!(%error, "could not decode a sticker");
        "Invalid sticker file".to_owned()
    })?;
    let small = decoded
        .thumbnail(STICKER_PREVIEW, STICKER_PREVIEW)
        .into_rgba8();
    let preview = Arc::new(Picture {
        width: small.width(),
        height: small.height(),
        rgba: Pixels::new(small.width(), small.height(), small.into_raw()),
        animation: None,
    });
    let animated = format == ImageFormat::Gif || animated_png(&data);
    let mime = if format == ImageFormat::Gif {
        "image/gif"
    } else {
        "image/png"
    };
    if animated || (format == ImageFormat::Png && data.len() <= STICKER_LIMIT) {
        if data.len() > STICKER_LIMIT {
            return Err(too_big());
        }
        return Ok(PickedPicture {
            mime,
            data: data.into(),
            preview,
            studio: None,
        });
    }
    drop(data);
    let fitted = emoji_studio::fitted(&decoded, STICKER, FilterType::Lanczos3);
    drop(decoded);
    let mut file = std::io::Cursor::new(Vec::new());
    fitted
        .write_to(&mut file, ImageFormat::Png)
        .map_err(|_| "Invalid sticker file".to_owned())?;
    let data = file.into_inner();
    if data.len() > STICKER_LIMIT {
        return Err(too_big());
    }
    Ok(PickedPicture {
        mime: "image/png",
        data: data.into(),
        preview,
        studio: None,
    })
}

/// Whether a PNG is animated: an `acTL` chunk before its first `IDAT`, as
/// Discord's client checks.
fn animated_png(data: &[u8]) -> bool {
    let mut at = 8;
    while let Some(header) = data.get(at..at + 8) {
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        match &header[4..8] {
            b"acTL" => return true,
            b"IDAT" => return false,
            _ => at += 12 + length,
        }
    }
    false
}

/// A sound as Discord takes one: MP3 or Ogg, at most 512 KiB.
const SOUND_LIMIT: u64 = 512 * 1024;

/// A sound file as the data URI Discord takes, or why it can't be one.
fn read_sound(path: &str) -> Result<String, String> {
    use base64::Engine;
    let size = std::fs::metadata(path)
        .map_err(|error| format!("Couldn't read the sound: {error}"))?
        .len();
    if size > SOUND_LIMIT {
        return Err("The sound must be 512 KB or less.".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("Couldn't read the sound: {error}"))?;
    let mime = match bytes.as_slice() {
        [b'O', b'g', b'g', b'S', ..] => "audio/ogg",
        [b'I', b'D', b'3', ..] => "audio/mpeg",
        [0xff, second, ..] if second & 0xe0 == 0xe0 => "audio/mpeg",
        _ => return Err("Discord takes MP3 or Ogg sounds.".into()),
    };
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{data}"))
}

/// Adds, changes or deletes a soundboard sound, then lists the server's
/// again.
pub(super) fn sounds(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    action: SoundsAction,
) {
    let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
        let _ = events.send(Event::SoundsLoaded {
            server,
            result: Err(NOT_DISCORD.to_owned()),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let file = match &action {
            SoundsAction::Save {
                file: Some(path), ..
            } => {
                let path = path.clone();
                match tokio::task::spawn_blocking(move || read_sound(&path)).await {
                    Ok(Ok(file)) => Some(file),
                    Ok(Err(why)) => {
                        let _ = events.send(Event::SoundsLoaded {
                            server,
                            result: Err(why),
                        });
                        return;
                    }
                    Err(_) => None,
                }
            }
            _ => None,
        };
        let done = discord
            .stepping_up(|| {
                let (discord, action, guild, file) = (&discord, &action, &guild, &file);
                async move {
                    match action {
                        SoundsAction::Save {
                            id,
                            name,
                            volume,
                            emoji,
                            emoji_id,
                            ..
                        } => discord
                            .save_guild_sound(
                                guild,
                                id.as_deref(),
                                name,
                                f32::from(*volume) / 100.0,
                                (emoji_id.as_deref(), emoji.as_deref()),
                                file.as_deref(),
                            )
                            .await
                            .map(|sound| sound.filter(|_| id.is_none())),
                        SoundsAction::Delete(id) => {
                            discord.delete_guild_sound(guild, id).await.map(|()| None)
                        }
                    }
                }
            })
            .await;
        let result = match done {
            Ok(made) => listed_after(made.map(server_sound), LIST_AGAIN, || {
                guild_sounds(&discord, &guild)
            })
            .await
            .map_err(|error| {
                tracing::info!(error = format!("{error:#}"), "could not list the sounds");
                format!("Discord didn't send the sounds: {error}")
            }),
            Err(error) => {
                tracing::info!(
                    error = format!("{error:#}"),
                    "Discord didn't change a sound"
                );
                Err(format!("Couldn't change the sounds: {error}"))
            }
        };
        let _ = events.send(match result {
            Ok(Listed::Only(sound)) => Event::Made {
                place: server,
                made: Box::new(Made::Sound(sound)),
            },
            Ok(Listed::All(sounds)) => Event::SoundsLoaded {
                server,
                result: Ok(sounds),
            },
            Err(why) => Event::SoundsLoaded {
                server,
                result: Err(why),
            },
        });
    });
}

/// A server's soundboard sounds, as Soundboard lists them.
pub(super) async fn guild_sounds(
    discord: &Discord,
    guild: &str,
) -> anyhow::Result<Vec<ServerSound>> {
    Ok(discord
        .guild_sounds(guild)
        .await?
        .into_iter()
        .map(server_sound)
        .collect())
}

/// A sound as Soundboard lists it.
fn server_sound(sound: backcord_discord::service::GuildSound) -> ServerSound {
    ServerSound {
        id: sound.id,
        name: sound.name,
        volume: (sound.volume * 100.0).round() as u8,
        emoji: sound.emoji_name,
        emoji_id: sound.emoji_id,
        user_id: sound.user_id,
        user: sound.user.map(uploader),
    }
}

/// A sound as the gateway tells of it, which names who added it by id alone.
pub(super) fn live_sound(sound: backcord_discord::soundboard::Sound) -> ServerSound {
    ServerSound {
        id: sound.id,
        name: sound.name,
        volume: (sound.volume * 100.0).round() as u8,
        emoji: sound.emoji_name,
        emoji_id: sound.emoji_id,
        user_id: sound.user,
        user: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn changes_go_in_the_order_they_were_made() {
        let turns = Turns::new();
        let (done, mut order) = tokio::sync::mpsc::unbounded_channel();
        // The first takes the longest, and the second fails outright.
        for (turn, wait) in [(1, 30), (2, 10), (3, 0)] {
            let done = done.clone();
            turns.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                let _ = done.send(turn);
                assert!(turn != 2, "the next goes all the same");
            });
        }
        for turn in [1, 2, 3] {
            assert_eq!(order.recv().await, Some(turn));
        }
    }

    #[test]
    fn a_copied_picture_is_sent_as_what_it_is() {
        let copied = |url: String, sticker, animated| {
            copied_mime(&crate::application::Copyable {
                name: "wave".into(),
                picture: url.clone(),
                url,
                sticker,
                animated,
            })
        };
        let emoji = |animated| backcord_discord::ready::custom_emoji("7", animated, 128);
        assert_eq!(copied(emoji(true), false, true), "image/webp");
        assert_eq!(copied(emoji(false), false, false), "image/png");
        let gif = "https://media.discordapp.net/stickers/7.gif?size=320";
        assert_eq!(copied(gif.into(), true, true), "image/gif");
    }

    #[test]
    fn a_sound_file_is_read_as_discord_takes_it() {
        let dir = std::env::temp_dir().join(format!("backcord-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path.to_string_lossy().into_owned()
        };
        let ogg = read_sound(&write("a.ogg", b"OggS\0\x02")).unwrap();
        assert!(ogg.starts_with("data:audio/ogg;base64,"));
        let mp3 = read_sound(&write("b.mp3", b"ID3\x04")).unwrap();
        assert!(mp3.starts_with("data:audio/mpeg;base64,"));
        assert!(read_sound(&write("c.wav", b"RIFF")).is_err());
        let large = vec![0xff; 512 * 1024 + 1];
        assert!(read_sound(&write("d.mp3", &large)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_phone_photo_makes_an_upright_emoji_and_sticker() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        std::fs::write(&path, crate::still::tests::phone_photo()).unwrap();
        for made in [read_emoji(&path).unwrap(), read_sticker(&path).unwrap()] {
            let sent = image::load_from_memory(&made.data).unwrap().into_rgb8();
            let (width, height) = sent.dimensions();
            let top = sent.get_pixel(width / 2, height / 8);
            let bottom = sent.get_pixel(width / 2, height - 1 - height / 8);
            assert!(top[0] > 200 && top[2] < 60, "{top:?}");
            assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
        }
    }

    #[test]
    fn an_animated_png_has_actl_before_idat() {
        let chunk = |kind: &[u8], body: &[u8]| {
            let mut chunk = (body.len() as u32).to_be_bytes().to_vec();
            chunk.extend_from_slice(kind);
            chunk.extend_from_slice(body);
            chunk.extend_from_slice(&[0; 4]);
            chunk
        };
        let png = |chunks: &[Vec<u8>]| {
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            for chunk in chunks {
                png.extend_from_slice(chunk);
            }
            png
        };
        let header = chunk(b"IHDR", &[0; 13]);
        let actl = chunk(b"acTL", &[0; 8]);
        let idat = chunk(b"IDAT", &[1, 2, 3]);
        assert!(animated_png(&png(&[
            header.clone(),
            actl.clone(),
            idat.clone()
        ])));
        assert!(!animated_png(&png(&[header.clone(), idat, actl])));
        assert!(!animated_png(&png(&[header])));
    }
}
