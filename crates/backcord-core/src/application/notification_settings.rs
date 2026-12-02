//! A Discord server's Notification Settings, as Discord's client opens them
//! from the server's menu: its mute, its level ("@mentions + Unreads"
//! among them), its switches, and Notification Overrides, the channels and
//! categories with a level or mute of their own, each changed or taken off
//! there, and any other added. What each shows is the latest snapshot's;
//! each change goes to Discord as the menus' do
//! ([`Action::ChangeNotifications`]).

use super::*;
use crate::chat::Notifications;

/// A channel or category as Notification Overrides lists it, or offers it
/// to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationPlace {
    /// Its room id, and its name.
    pub room: String,
    pub name: String,
    pub category: bool,
    pub voice: bool,
    /// A channel's category's name; none for one outside any.
    pub under: Option<String>,
    /// How many channels a category holds.
    pub channels: usize,
    pub settings: Notifications,
    /// It has a level or a mute of its own.
    pub overridden: bool,
}

impl Application {
    /// A Discord server's channels and categories as Notification Settings
    /// lists them, by its server id: the channels outside any category,
    /// then each category followed by its channels, as the channel list
    /// orders them.
    pub fn notification_places(&self, server: &str) -> Vec<NotificationPlace> {
        let Some(listed) = self
            .state
            .servers
            .iter()
            .find(|known| known.discord && known.id == server)
        else {
            return vec![];
        };
        let place = |room: &str, under: Option<String>, channels: Option<usize>| {
            let settings = self.notifications(room)?;
            Some(NotificationPlace {
                room: room.to_owned(),
                name: self.channel_title(room),
                category: channels.is_some(),
                voice: self.channel_kind(room) == crate::chat::ChannelKind::Voice,
                under,
                channels: channels.unwrap_or_default(),
                overridden: settings.muted || settings.level.is_some(),
                settings,
            })
        };
        let parents: Vec<(&String, Option<String>)> = listed
            .channels
            .iter()
            .map(|room| (room, self.category_of(room)))
            .collect();
        let mut places: Vec<NotificationPlace> = parents
            .iter()
            .filter(|(_, parent)| parent.is_none())
            .filter_map(|(room, _)| place(room, None, None))
            .collect();
        for category in self.categories(server) {
            let inside: Vec<&String> = parents
                .iter()
                .filter(|(_, parent)| parent.as_deref() == Some(category.id.as_str()))
                .map(|(room, _)| *room)
                .collect();
            places.extend(place(&category.id, None, Some(inside.len())));
            places.extend(
                inside
                    .into_iter()
                    .filter_map(|room| place(room, Some(category.name.clone()), None)),
            );
        }
        places
    }

    /// Opens a Discord server's Notification Settings, by its server id,
    /// while Discord is connected to take changes.
    pub(super) fn open_notification_settings(&mut self, server: String) -> Vec<Effect> {
        if self.state.discord_online && self.server_notifications(&server).is_some() {
            self.state.notification_settings = Some(server);
        }
        vec![]
    }
}
