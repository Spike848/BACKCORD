//! Send Trail's recording (`crate::send_trail`): while Backy Scanner
//! records, each message this account sends, as its own MESSAGE_CREATE
//! comes, is kept with where it went; a message deleted, alone or in a
//! bulk delete, leaves the trail. Other people's messages are never
//! recorded.

use std::sync::{Mutex, PoisonError};

use backcord_discord::service::{Discord, Live, Snapshot};

use crate::send_trail::{self, Record, Trail};

/// The account whose trail was asked to be read.
static ASKED: Mutex<Option<String>> = Mutex::new(None);

/// Records or forgets what a gateway event did to this account's sent
/// messages.
pub(super) fn observe(event: &Live, discord: &Discord) {
    match event {
        Live::Created(_) if send_trail::recording() => {
            let snapshot = discord.snapshots().borrow().clone();
            if let Some(me) = snapshot.user_id.as_deref() {
                read(me);
            }
            if let Some(record) = record_of(event, &snapshot) {
                send_trail::record(record);
            }
        }
        Live::Deleted { id, .. } => send_trail::remove(id),
        _ => {}
    }
}

/// What `event` does to `trail`, as [`observe`] does it to the one
/// kept: whether it changed it.
#[cfg_attr(not(test), allow(dead_code, reason = "the tests' trail"))]
fn apply(trail: &mut Trail, event: &Live, snapshot: &Snapshot) -> bool {
    match event {
        Live::Deleted { id, .. } => trail.remove(id),
        _ => record_of(event, snapshot).is_some_and(|record| trail.add(record)),
    }
}

/// The record of a message this account sent that `event` brings: none
/// for another's, or for an app's answer only this account sees.
fn record_of(event: &Live, snapshot: &Snapshot) -> Option<Record> {
    let Live::Created(message) = event else {
        return None;
    };
    let me = snapshot.user_id.as_deref()?;
    if message.author_id != me || message.ephemeral {
        return None;
    }
    let (guild, server, place) = super::logger::whereabouts(snapshot, &message.channel_id);
    let recipients = snapshot
        .conversations
        .iter()
        .find(|dm| dm.id == message.channel_id)
        .map(|dm| {
            dm.person
                .iter()
                .chain(&dm.recipients)
                .filter(|user| *user != me)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    Some(Record::of(message, guild, server, place, recipients))
}

/// Reads the trail kept for `me` once, off the async threads.
fn read(me: &str) {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_deref() == Some(me) || !backcord_discord::cache::keeps_files() {
        return;
    }
    *asked = Some(me.to_owned());
    let me = me.to_owned();
    tokio::task::spawn_blocking(move || send_trail::load(&me));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use backcord_discord::{message::Message, service::Conversation};

    use super::*;

    const ME: &str = "880000000000000001";
    const THEM: &str = "880000000000000002";

    fn sent(id: &str, author: &str, channel: &str) -> Live {
        Live::Created(Message {
            id: id.into(),
            channel_id: channel.into(),
            author_id: author.into(),
            content: "hi".into(),
            ..Default::default()
        })
    }

    #[test]
    fn records_own_messages_only_and_forgets_deleted_ones() {
        let snapshot = Snapshot {
            user_id: Some(ME.into()),
            conversations: vec![Arc::new(Conversation {
                id: "21".into(),
                name: "Sam".into(),
                person: Some(THEM.into()),
                ..Default::default()
            })],
            ..Default::default()
        };
        let mut trail = Trail::default();
        assert!(apply(&mut trail, &sent("1", ME, "21"), &snapshot));
        assert!(
            !apply(&mut trail, &sent("2", THEM, "21"), &snapshot),
            "another's message isn't recorded"
        );
        assert_eq!(trail.records.len(), 1);
        let record = &trail.records[0];
        assert_eq!(record.place, "Sam");
        assert_eq!(record.recipients, [THEM]);
        assert!(record.dm());
        assert_eq!(record.link, "https://discord.com/channels/@me/21/1");
        let deleted = Live::Deleted {
            channel: "21".into(),
            id: "1".into(),
        };
        assert!(apply(&mut trail, &deleted, &snapshot));
        assert!(trail.records.is_empty(), "a delete takes it out");
    }
}
