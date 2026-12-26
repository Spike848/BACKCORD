//! Export Chat: fetches a Discord channel's, DM's or group's history a
//! page at a time into a [`Spool`], telling the app how many came after
//! each, then writes the file from it; see "Export Chat" in
//! docs/discord/messages.md. One runs at a time, and the dialog stops it.

use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

use crate::chat_export::{ChatExport, ExportEnd, ExportRange, Spool};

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
    let snapshot = discord.snapshots().borrow().clone();
    let server = render::server_of(&snapshot, &export.room).cloned();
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
        let fetched = async {
            let mut spool = Spool::new(export.path.parent().unwrap_or(&export.path))?;
            if let Some(server) = &server {
                spool.know(server);
            }
            let came = discord
                .export_history(&channel, most, since, &stop, &mut |page| {
                    spool.add(page)?;
                    progress(spool.count());
                    Ok(())
                })
                .await?;
            anyhow::Ok(came.map(|_| spool))
        }
        .await;
        let (count, end) = match fetched {
            Ok(None) => (0, ExportEnd::Stopped),
            Ok(Some(spool)) => {
                let count = spool.count();
                // A long history takes a while to write out, off the runtime.
                let asked = export.clone();
                let written = tokio::task::spawn_blocking(move || write(spool, &asked))
                    .await
                    .unwrap_or_else(|error| Err(std::io::Error::other(error)));
                match written {
                    Ok(media) => {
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
                let why = if error.is::<std::io::Error>() {
                    format!("Couldn't save the file: {error}")
                } else {
                    error.to_string()
                };
                (0, ExportEnd::Failed(why))
            }
        };
        // Until here, the dialog's stop finds the run, its downloads too.
        *running() = None;
        let _ = events.send(Event::ChatExported {
            room,
            messages: u32::try_from(count).unwrap_or(u32::MAX),
            end: Some(end),
        });
    });
}

/// Writes the export's file whole or not at all, and gives the files and
/// pictures to save beside it.
fn write(mut spool: Spool, export: &ChatExport) -> std::io::Result<Vec<(String, String)>> {
    let partial = super::link::partial(&export.path);
    let written = fill(&mut spool, export, &partial).and_then(|media| {
        std::fs::rename(&partial, &export.path)?;
        Ok(media)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// Writes the export into a new file at `path`.
fn fill(
    spool: &mut Spool,
    export: &ChatExport,
    path: &std::path::Path,
) -> std::io::Result<Vec<(String, String)>> {
    use std::io::Write;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let media = spool.write(export, &mut out)?;
    out.flush()?;
    Ok(media)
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
            super::link::download_into(discord, &url, &partial, LARGEST_FILE).await?;
            // Before its name, so it's never there without the mark.
            crate::saved_files::mark(&partial);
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
                // The rest would be downloaded for nothing.
                if backcord_discord::kept_file::is_full(&error) {
                    break;
                }
            }
        }
    }
    tracing::info!(saved, failed, "downloaded an exported chat's files");
}
