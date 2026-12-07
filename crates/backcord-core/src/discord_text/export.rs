//! Export Chat: fetches a Discord channel's, DM's or group's history a
//! page at a time, telling the app how many came after each, then writes
//! the file [`crate::chat_export::render`] makes of it; see "Export Chat"
//! in docs/discord/messages.md. One runs at a time, and the dialog stops
//! it.

use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use crate::chat_export::{ChatExport, ExportEnd, ExportRange};

use super::{commands::NOT_DISCORD, *};

/// An export going on: its room, with its stop.
type Running = Option<(String, Arc<AtomicBool>)>;

/// The export going on.
fn running() -> std::sync::MutexGuard<'static, Running> {
    static RUNNING: OnceLock<Mutex<Running>> = OnceLock::new();
    RUNNING
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts or stops an export, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::ExportChat(export)) => {
            start(*export, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopExport { room }) => {
            if let Some((going, stop)) = running().as_ref()
                && *going == room
            {
                stop.store(true, Ordering::Relaxed);
            }
            None
        }
        command => Some(command),
    }
}

fn start(export: ChatExport, discord: Result<&Discord, &str>, events: &UnboundedSender<Event>) {
    let ended = |end: ExportEnd| Event::ChatExported {
        room: export.room.clone(),
        messages: 0,
        end: Some(end),
    };
    let channel = discord::parse_room(&export.room).map(|(_, channel)| channel.to_owned());
    let (discord, channel) = match (discord, channel) {
        (Ok(discord), Some(channel)) => (discord.clone(), channel),
        (Err(why), _) => {
            let _ = events.send(ended(ExportEnd::Failed(why.to_owned())));
            return;
        }
        (Ok(_), None) => {
            let _ = events.send(ended(ExportEnd::Failed(NOT_DISCORD.to_owned())));
            return;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut running = running();
        if running.is_some() {
            let _ = events.send(ended(ExportEnd::Failed(
                "Another chat is being exported.".to_owned(),
            )));
            return;
        }
        *running = Some((export.room.clone(), stop.clone()));
    }
    let events = events.clone();
    tokio::spawn(async move {
        let room = export.room.clone();
        let progress = {
            let (events, room) = (events.clone(), room.clone());
            move |count: usize| {
                let _ = events.send(Event::ChatExported {
                    room: room.clone(),
                    messages: u32::try_from(count).unwrap_or(u32::MAX),
                    end: None,
                });
            }
        };
        let (most, since) = match export.range {
            ExportRange::All => (None, None),
            ExportRange::Last(count) => (Some(count as usize), None),
            ExportRange::Since(ms) => (None, Some(backcord_discord::message::snowflake_at(ms))),
        };
        let fetched = discord
            .export_history(&channel, most, since, &stop, &progress)
            .await;
        *running() = None;
        let (count, end) = match fetched {
            Ok(None) => (0, ExportEnd::Stopped),
            Ok(Some(messages)) => {
                let count = messages.len();
                let media = if export.save_files {
                    crate::chat_export::media(&messages)
                } else {
                    Vec::new()
                };
                // A long history takes a while to write out, off the runtime.
                let (title, format, attachments) =
                    (export.title.clone(), export.format, export.attachments);
                let contents = tokio::task::spawn_blocking(move || {
                    crate::chat_export::render(&messages, &title, format, attachments)
                })
                .await
                .unwrap_or_default();
                match tokio::fs::write(&export.path, contents).await {
                    Ok(()) => {
                        tracing::info!(messages = count, "exported a chat");
                        if !media.is_empty() {
                            save_media(&discord, &export.path, media, &stop).await;
                        }
                        (count, ExportEnd::Saved(export.path.clone()))
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not write an exported chat");
                        (
                            count,
                            ExportEnd::Failed(format!("Couldn't save the file: {error}")),
                        )
                    }
                }
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "Export Chat stopped");
                (0, ExportEnd::Failed(error.to_string()))
            }
        };
        let _ = events.send(Event::ChatExported {
            room,
            messages: u32::try_from(count).unwrap_or(u32::MAX),
            end: Some(end),
        });
    });
}

/// The most a downloaded file may take: Discord's largest upload.
const LARGEST_FILE: u64 = 500 << 20;

/// Downloads the chat's files and pictures into the folder beside the
/// exported file, one at a time, skipping those already there; one that
/// fails is left out. The dialog's stop ends it after the file going on.
async fn save_media(
    discord: &Discord,
    path: &std::path::Path,
    media: Vec<(String, String)>,
    stop: &AtomicBool,
) {
    let folder = crate::chat_export::files_folder(path);
    if let Err(error) = tokio::fs::create_dir_all(&folder).await {
        tracing::warn!(%error, "could not make the exported chat's files folder");
        return;
    }
    let (mut saved, mut failed) = (0usize, 0usize);
    for (name, url) in media {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let target = folder.join(&name);
        if target.exists() {
            continue;
        }
        let partial = folder.join(format!("{name}.part"));
        let fetched = async {
            let mut file = std::fs::File::create(&partial)?;
            discord.download_into(&url, &mut file, LARGEST_FILE).await?;
            drop(file);
            std::fs::rename(&partial, &target)?;
            anyhow::Ok(())
        }
        .await;
        match fetched {
            Ok(()) => saved += 1,
            Err(error) => {
                failed += 1;
                let _ = std::fs::remove_file(&partial);
                tracing::warn!(
                    error = format!("{error:#}"),
                    file = name,
                    "could not download an exported chat's file"
                );
            }
        }
    }
    tracing::info!(saved, failed, "downloaded an exported chat's files");
}
