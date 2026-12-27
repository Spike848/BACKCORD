//! The media wall's pages: Discord's search for a conversation's files,
//! with the addresses of the small copies its tiles show. None is
//! downloaded here: the window asks for those near its view. A person's
//! links come from `wall_links.rs`.

use super::{commands::NOT_DISCORD, render::hits_in, *};
use crate::chat::{VIEW_PICTURE, WALL_TILE, WallFound, WallItem, wall_thumb};

/// The wall's search on its way, if any: another takes its place, and it
/// stops with the wall or the account.
#[derive(Default)]
pub(super) struct Looking(Option<JoinHandle<()>>);

impl Looking {
    /// Follows `task` instead of the one before, which stops.
    pub(super) fn follow(&mut self, task: Option<JoinHandle<()>>) {
        self.stop();
        self.0 = task;
    }

    pub(super) fn stop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Looks for the files `query` finds in `place`, a DM or a server, from the
/// `offset`th message; [`Event::MediaWall`] says what came. Returns the task
/// that looks, if there's Discord to ask.
pub(super) fn look(
    discord: Result<&Discord, &str>,
    place: String,
    query: String,
    offset: u32,
    events: &UnboundedSender<Event>,
) -> Option<JoinHandle<()>> {
    let scope = discord::parse_room(&place)
        .map(|(guild, channel)| (guild.to_owned(), Some(channel.to_owned())))
        .or_else(|| discord::parse_server(&place).map(|guild| (guild.to_owned(), None)));
    let found = {
        let query = query.clone();
        move |result| Event::MediaWall {
            place: place.clone(),
            query: query.clone(),
            offset,
            result,
        }
    };
    let (discord, (guild, channel)) = match (discord, scope) {
        (Ok(discord), Some(scope)) => (discord.clone(), scope),
        (discord, _) => {
            let _ = events.send(found(Err(discord.err().unwrap_or(NOT_DISCORD).into())));
            return None;
        }
    };
    let events = events.clone();
    Some(tokio::spawn(async move {
        let indexing = || {
            let _ = events.send(found(Ok(WallFound::Indexing { again: true })));
        };
        let searched = discord
            .search(
                &guild,
                channel.as_deref(),
                &query,
                backcord_discord::search::Sort::Newest,
                offset,
                &indexing,
            )
            .await;
        let result = match searched {
            Ok(backcord_discord::service::Searched::Found(page)) => {
                let links = super::wall_links::asked(&query);
                let me = discord.snapshots().borrow().user_id.clone();
                let hits = hits_in(&discord, &guild, &page.messages, &page.threads);
                let items = page
                    .messages
                    .iter()
                    .zip(hits)
                    .flat_map(|(message, hit)| {
                        let own = me.as_deref() == Some(message.author_id.as_str());
                        if links {
                            super::wall_links::links_of(message, hit, own)
                        } else {
                            items_of(message, hit, own)
                        }
                    })
                    .collect();
                Ok(WallFound::Page {
                    total: page.total,
                    items,
                    indexing_older: page.indexing_older,
                })
            }
            Ok(backcord_discord::service::Searched::Indexing) => {
                Ok(WallFound::Indexing { again: false })
            }
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not look for a conversation's files"
                );
                Err(error.to_string())
            }
        };
        let _ = events.send(found(result));
    }))
}

/// The files of a message found, `hit` being how it shows: only what the
/// wall needs of it is kept.
fn items_of(message: &Message, hit: SearchHit, own: bool) -> Vec<WallItem> {
    // As the hit was made: Fake Nitro shows links to emoji as emoji.
    let fake = crate::fake_nitro::shown_message(message);
    let message = fake.as_ref().unwrap_or(message);
    let side = (f64::from(WALL_TILE) * backcord_discord::message::picture_scale()).round() as u32;
    let addresses = message
        .attachments
        .iter()
        .filter(|file| file.shown == Shown::Message)
        .map(|file| {
            if !file.image && file.video_url.is_none() {
                return (None, None);
            }
            // A GIF's preview may be a video: its first frame then.
            let still = file.still_url.as_ref().or(file.preview_url.as_ref());
            let view = (file.image && file.video_url.is_none())
                .then(|| file.view_url.as_ref().or(file.preview_url.as_ref()))
                .flatten()
                .map(|url| format!("{url}{VIEW_PICTURE}"));
            (
                still.and_then(|url| wall_thumb(url, file.dimensions, side)),
                view,
            )
        });
    let SearchHit {
        room,
        message: shown,
        thread,
    } = hit;
    let above = thread.and_then(|(_, channel)| channel);
    let kept = Arc::new(ChatMessage {
        id: shown.id,
        item: shown.item,
        sender: shown.sender,
        author: shown.author,
        timestamp: shown.timestamp,
        attachments: shown.attachments,
        // What Content Warning and Mass Mention Shield cover it by, which
        // they never do one's own.
        body: if own { String::new() } else { shown.body },
        mentions: if own { vec![] } else { shown.mentions },
        own,
        ..ChatMessage::default()
    });
    addresses
        .take(kept.attachments.len())
        .enumerate()
        .map(|(index, (thumb, view))| WallItem {
            room: room.clone(),
            message: kept.clone(),
            index,
            thumb,
            view,
            link: None,
            above: above.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A search left behind asks Discord no more, however long it waits.
    #[tokio::test]
    async fn a_new_search_or_closing_the_wall_stops_the_one_before() {
        use tokio::sync::oneshot::{channel, error::TryRecvError};
        // Each holds its sender for as long as it goes on.
        let search = || {
            let (alive, gone) = channel::<()>();
            let task = tokio::spawn(async move {
                let _alive = alive;
                std::future::pending::<()>().await;
            });
            (Some(task), gone)
        };
        let mut looking = Looking::default();
        let (task, first) = search();
        looking.follow(task);
        let (task, mut second) = search();
        looking.follow(task);
        assert!(first.await.is_err(), "replaced");
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty), "goes on");
        looking.stop();
        assert!(second.await.is_err(), "the wall closed");
        let (task, third) = search();
        looking.follow(task);
        drop(looking);
        assert!(third.await.is_err(), "the account left");
    }

    #[test]
    fn a_messages_files_become_tiles_without_the_rest_of_it() {
        let file = |name: &str, image: bool, video: bool| backcord_discord::message::Attachment {
            name: name.into(),
            image,
            dimensions: (image || video).then_some((800, 400)),
            preview_url: (image || video)
                .then(|| format!("https://media.discordapp.net/attachments/1/2/{name}?ex=1")),
            view_url: image.then(|| {
                format!("https://media.discordapp.net/attachments/1/2/{name}?ex=1&width=800")
            }),
            video_url: video.then(|| format!("https://cdn.discordapp.com/attachments/1/2/{name}")),
            ..Default::default()
        };
        let message = Message {
            id: "5".into(),
            attachments: vec![
                file("a.png", true, false),
                file("b.mp4", false, true),
                file("c.zip", false, false),
            ],
            ..Default::default()
        };
        let hit = SearchHit {
            room: "discord:@me:1".into(),
            message: ChatMessage {
                item: "d:5".into(),
                body: "a long text".into(),
                attachments: vec![Attachment::default(); 3],
                ..Default::default()
            },
            thread: None,
        };
        let others = items_of(&message, hit.clone(), false);
        assert_eq!(others[0].message.body, "a long text", "to cover it by");
        let items = items_of(&message, hit, true);
        assert_eq!(items.len(), 3);
        assert!(
            items[0]
                .thumb
                .as_deref()
                .is_some_and(|url| url.ends_with(crate::chat::WALL_PICTURE))
        );
        assert!(
            items[0]
                .view
                .as_deref()
                .is_some_and(|url| url.ends_with("width=800#view"))
        );
        assert!(items[1].thumb.is_some(), "a video's first frame");
        assert_eq!(items[1].view, None, "a video plays in its message");
        assert_eq!((&items[2].thumb, &items[2].view), (&None, &None));
        assert!(items[0].message.own && items[0].message.body.is_empty());
        assert_eq!(items[2].message.item, "d:5");
    }
}
