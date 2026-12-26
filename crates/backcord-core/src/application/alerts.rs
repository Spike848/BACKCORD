//! Who is told of a new message: keyword hits, alerts and their pictures.

use super::*;

impl Application {
    /// A notification titled with who wrote where: the person alone in a DM, else with
    /// the group, the Matrix room, or the Discord channel and its server.
    /// Lists a message Keyword Notify found a word in, first in the inbox's
    /// Keywords, as its notification `alert` tells of it; the oldest go
    /// past [`KEYWORD_HITS`].
    fn keep_keyword_hit(&mut self, alert: &chat::Alert, item: String, avatar: Option<String>) {
        let hits = &mut self.state.keyword_hits;
        if hits.iter().any(|hit| hit.item == item) {
            return;
        }
        hits.truncate(KEYWORD_HITS - 1);
        hits.insert(
            0,
            chat::KeywordHit {
                room: alert.room.clone(),
                item,
                title: alert.title.clone(),
                body: alert.body.clone(),
                avatar,
                at: crate::clock::now_ms(),
            },
        );
    }

    pub(super) fn alert(&self, notification: chat::Notification) -> chat::Alert {
        let chat::Notification {
            room,
            author,
            body,
            avatar,
            mention,
            english_body,
            told: _,
        } = notification;
        let place = self.state.rooms.iter().find(|known| known.id == room);
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.channels.contains(&room));
        let title = match (place, server) {
            (Some(place), _) if place.direct && place.person.is_some() => author,
            (Some(place), Some(server)) if server.discord => {
                format!("{author} in #{} ({})", place.name, server.name)
            }
            (Some(place), _) => format!("{author} in {}", place.name),
            (None, _) => author,
        };
        let picture = avatar.and_then(|avatar| self.state.pictures.get(&avatar).cloned());
        chat::Alert {
            room,
            title,
            body,
            picture,
            call: false,
            mention,
            relationship: false,
            friend: None,
            event: false,
            notice: None,
            english_body,
        }
    }

    /// Do Not Disturb holds back message notifications, as in Discord, but
    /// those Bypass Do Not Disturb lets through. Keyword Notify's go to its
    /// list first, those only for it too.
    pub(super) fn notify(&mut self, notification: chat::Notification) -> Vec<Effect> {
        let chat::Told {
            bypass,
            keyword,
            quiet,
        } = notification.told.clone();
        if quiet && keyword.is_none() {
            return vec![];
        }
        let avatar = keyword.as_ref().and(notification.avatar.clone());
        let alert = self.alert(notification);
        if let Some(item) = keyword {
            self.keep_keyword_hit(&alert, item, avatar);
        }
        if !quiet && (bypass || !self.state.do_not_disturb()) {
            return vec![Effect::Notify(alert)];
        }
        vec![]
    }

    /// A notification with the picture at `avatar` comes next: one BACKCORD
    /// hasn't got is asked for, and the notification waits for it, unless it
    /// didn't come in time before.
    pub(super) fn notice_picture(&mut self, avatar: String) -> Vec<Effect> {
        if self.state.preview
            || self.state.do_not_disturb()
            || self.state.pictures.contains_key(&avatar)
        {
            return vec![];
        }
        if !self.late_pictures.contains(&avatar) && !self.notice_pictures.contains(&avatar) {
            self.notice_pictures.push(avatar.clone());
        }
        self.wanted_pictures(vec![avatar])
    }

    /// The picture at `avatar` came, or its time is up: the notifications
    /// that waited for it go.
    pub(super) fn release_notices(&mut self, avatar: &str) -> Vec<Effect> {
        self.notice_pictures.retain(|waited| waited != avatar);
        let (due, held) = std::mem::take(&mut self.held_notices)
            .into_iter()
            .partition::<Vec<_>, _>(|notice| notice.avatar.as_deref() == Some(avatar));
        self.held_notices = held;
        due.into_iter()
            .flat_map(|notice| self.notify(notice))
            .collect()
    }
}
