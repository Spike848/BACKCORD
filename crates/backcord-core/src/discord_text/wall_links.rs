//! The links on the media wall of one person's (`media_wall.rs`): those
//! written in a message found and those of its cards, each once. No page a
//! link goes to is asked for.

use super::*;
use crate::{
    chat::{WallItem, WallLink},
    links, spoiler,
};

/// Whether `query` is the one that looks for links
/// (`application/media_wall.rs`).
pub(super) fn asked(query: &str) -> bool {
    query.ends_with("has: link")
}

/// The links of a message found, `hit` being how it shows: only what the
/// wall needs of it is kept.
pub(super) fn links_of(message: &Message, hit: SearchHit, own: bool) -> Vec<WallItem> {
    // As the hit was made: Fake Nitro's links to emoji show as emoji.
    let fake = crate::fake_nitro::shown_message(message);
    let found = links_in(fake.as_ref().unwrap_or(message));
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
        scam_links: shown.scam_links,
        // What Content Warning and Mass Mention Shield cover it by, which
        // they never do one's own.
        body: if own { String::new() } else { shown.body },
        mentions: if own { vec![] } else { shown.mentions },
        own,
        ..ChatMessage::default()
    });
    found
        .into_iter()
        .enumerate()
        .map(|(index, link)| WallItem {
            room: room.clone(),
            message: kept.clone(),
            index,
            thumb: None,
            view: None,
            link: Some(link),
            above: above.clone(),
        })
        .collect()
}

/// The web addresses of `message`'s text, then of its cards.
fn links_in(message: &Message) -> Vec<WallLink> {
    let mut found = Vec::new();
    // A card doesn't say whether its link was in a spoiler: with one in the
    // text, a card that isn't of a link shown there is taken to be.
    let mut covered = false;
    for (url, spoiler) in written(&message.content) {
        covered |= spoiler;
        add(&mut found, url, "", spoiler);
    }
    for embed in &message.embeds {
        if let Some(url) = &embed.url {
            let title = embed.title.as_deref().unwrap_or_default();
            add(&mut found, url, title, covered);
        }
        let texts = embed
            .description
            .iter()
            .chain(embed.fields.iter().map(|field| &field.value));
        for (url, spoiler) in texts.flat_map(|text| written(text)) {
            add(&mut found, url, "", covered || spoiler);
        }
    }
    found
}

/// The web addresses written in `text`, and whether each is in a spoiler.
fn written(text: &str) -> Vec<(&str, bool)> {
    let mut found = Vec::new();
    let mut from = 0;
    for span in spoiler::spans(text) {
        found.extend(addresses(&text[from..span.start], false));
        // Without its pair of `||`.
        found.extend(addresses(&text[span.start + 2..span.end - 2], true));
        from = span.end;
    }
    found.extend(addresses(&text[from..], false));
    found
}

fn addresses(text: &str, spoiler: bool) -> impl Iterator<Item = (&str, bool)> {
    let urls = links::web_addresses(text).into_iter();
    urls.map(move |url| (url, spoiler))
}

/// Adds a link, once whether it ends in a slash or not: shown anywhere, it
/// isn't covered.
fn add(found: &mut Vec<WallLink>, url: &str, title: &str, spoiler: bool) {
    if !links::web(url) {
        return;
    }
    let plain = url.trim_end_matches('/');
    let known = found
        .iter_mut()
        .find(|link| link.url.trim_end_matches('/') == plain);
    match known {
        Some(known) => {
            known.spoiler &= spoiler;
            if known.title.is_empty() {
                title.clone_into(&mut known.title);
            }
        }
        None => found.push(WallLink {
            url: url.to_owned(),
            title: title.to_owned(),
            spoiler,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_discord::embed::Embed;

    fn card(url: &str, title: &str, description: &str) -> Embed {
        Embed {
            url: Some(url.into()),
            title: Some(title.into()),
            description: Some(description.into()),
            ..Default::default()
        }
    }

    fn link(url: &str, title: &str, spoiler: bool) -> WallLink {
        WallLink {
            url: url.into(),
            title: title.into(),
            spoiler,
        }
    }

    #[test]
    fn links_come_once_from_the_text_and_the_cards() {
        let message = Message {
            content: "see https://a.example/x and https://b.example, `https://code.example` \
                      again https://a.example/x"
                .into(),
            embeds: vec![
                card("https://b.example/", "The B", "more on https://c.example/y"),
                card("https://a.example/x", "The A", ""),
            ],
            ..Default::default()
        };
        assert_eq!(
            links_in(&message),
            [
                link("https://a.example/x", "The A", false),
                link("https://b.example", "The B", false),
                link("https://c.example/y", "", false),
            ]
        );
        assert!(links_in(&Message::default()).is_empty());
    }

    #[test]
    fn a_spoilers_link_stays_one_and_so_does_its_card() {
        let message = Message {
            content: "https://a.example ||https://s.example/end|| ||https://a.example||".into(),
            embeds: vec![
                card("https://a.example", "Open", ""),
                card("https://s.example/end", "The end", ""),
                card("https://other.example", "Moved", ""),
            ],
            ..Default::default()
        };
        assert_eq!(
            links_in(&message),
            [
                link("https://a.example", "Open", false),
                link("https://s.example/end", "The end", true),
                link("https://other.example", "Moved", true),
            ]
        );
    }

    #[test]
    fn a_messages_links_become_items_without_the_rest_of_it() {
        let message = Message {
            content: "https://a.example https://b.example".into(),
            ..Default::default()
        };
        let hit = SearchHit {
            room: "discord:10:50".into(),
            message: ChatMessage {
                item: "d:5".into(),
                body: "https://a.example https://b.example".into(),
                attachments: vec![Attachment::default()],
                ..Default::default()
            },
            thread: Some(("a thread".into(), Some("discord:10:11".into()))),
        };
        let items = links_of(&message, hit.clone(), false);
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].index, items[1].index), (0, 1));
        assert!(items[0].attachment().is_none() && items[0].message.attachments.is_empty());
        assert_eq!(items[0].above.as_deref(), Some("discord:10:11"));
        assert!(!items[0].message.body.is_empty(), "to cover it by");
        assert!(links_of(&message, hit, true)[0].message.body.is_empty());
        assert!(asked("from:4 has: link") && !asked("from:4 has: file"));
    }
}
