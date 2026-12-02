//! The account's Favorites, as Discord's user settings keep them: channels
//! and DMs from any server, and categories of the account's own that they
//! sit in, which Discord's client lists as its Favorites server. They're
//! `PreloadedUserSettings.favorites`, a `Favorites`, whose
//! `favorite_channels` maps each channel's or category's id to a
//! `FavoriteChannel`. BACKCORD reads them and writes them whole, as a PATCH
//! of the settings puts each top-level field in place of the old: the rest
//! of `Favorites` (muted, the auto-added threads' settings) goes back as it
//! came.

use base64::Engine;

use crate::settings::{Field, VARINT, fields, put_bytes, put_field, put_fixed64, put_varint};

/// `PreloadedUserSettings.favorites`, and its `favorite_channels`.
const FAVORITES: u64 = 15;
const FAVORITE_CHANNELS: u64 = 1;
/// A map entry's key, the id, and its value, the `FavoriteChannel`.
const KEY: u64 = 1;
const VALUE: u64 = 2;
/// `FavoriteChannel`'s fields: its nickname, its `FavoriteChannelType`,
/// its place, the category it's in, Discord's type of the channel (a
/// `UInt32Value`), and whether a category is folded.
const NICKNAME: u64 = 1;
const TYPE: u64 = 2;
const POSITION: u64 = 3;
const PARENT_ID: u64 = 4;
const CHANNEL_TYPE: u64 = 5;
const COLLAPSED: u64 = 6;
/// `FavoriteChannelType`: a channel or DM, and a category.
const REFERENCE_ORIGINAL: u64 = 1;
const CATEGORY: u64 = 2;

/// A channel, DM or thread among the Favorites, or a category of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Favorite {
    /// The channel's id, or the category's own.
    pub id: String,
    pub category: bool,
    /// A category's name; a channel's nickname, empty for none.
    pub nickname: String,
    /// The category it's in, by id.
    pub parent: Option<String>,
    /// A category folded.
    pub collapsed: bool,
    /// Discord's type of the channel, as its client wrote it.
    pub channel_type: Option<u32>,
}

/// The Favorites, as the settings hold them.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Favorites {
    /// In their order, Discord's `position`.
    pub items: Vec<Favorite>,
    /// The other fields of `Favorites`, as they came.
    pub rest: Vec<u8>,
}

/// The Favorites in base64 settings; `None` when they don't say, as a
/// partial update that leaves them as they were.
pub fn read(encoded: &str) -> Option<Favorites> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let message = crate::settings::message(&data, FAVORITES)?;
    let mut placed: Vec<(u64, Favorite)> = Vec::new();
    let mut rest = Vec::new();
    for (number, value) in fields(message) {
        match (number, &value) {
            (FAVORITE_CHANNELS, Field::Bytes(entry)) => {
                let Some((position, favorite)) = read_entry(entry) else {
                    continue;
                };
                // A key the map holds twice: the last stands.
                placed.retain(|(_, kept)| kept.id != favorite.id);
                placed.push((position, favorite));
            }
            _ => put_field(&mut rest, number, &value),
        }
    }
    let number = |id: &str| id.parse::<u64>().unwrap_or_default();
    placed.sort_by(|(a, first), (b, second)| {
        a.cmp(b)
            .then_with(|| number(&first.id).cmp(&number(&second.id)))
    });
    Some(Favorites {
        items: placed.into_iter().map(|(_, favorite)| favorite).collect(),
        rest,
    })
}

/// One entry of `favorite_channels`, with its position.
fn read_entry(entry: &[u8]) -> Option<(u64, Favorite)> {
    let mut id = None;
    let mut value = None;
    for (number, field) in fields(entry) {
        match (number, field) {
            (KEY, Field::Fixed64(key)) => id = Some(key),
            (VALUE, Field::Bytes(bytes)) => value = Some(bytes),
            _ => {}
        }
    }
    let mut favorite = Favorite {
        id: id.filter(|id| *id != 0)?.to_string(),
        ..Favorite::default()
    };
    let mut position = 0;
    for (number, field) in fields(value.unwrap_or_default()) {
        match (number, field) {
            (NICKNAME, Field::Bytes(text)) => {
                favorite.nickname = String::from_utf8_lossy(text).into_owned();
            }
            (TYPE, Field::Varint(kind)) => favorite.category = kind == CATEGORY,
            (POSITION, Field::Varint(at)) => position = at,
            (PARENT_ID, Field::Fixed64(parent)) if parent != 0 => {
                favorite.parent = Some(parent.to_string());
            }
            (CHANNEL_TYPE, Field::Bytes(wrapper)) => {
                favorite.channel_type = fields(wrapper).find_map(|(number, field)| match field {
                    Field::Varint(kind) if number == 1 => u32::try_from(kind).ok(),
                    _ => None,
                });
            }
            (COLLAPSED, Field::Varint(folded)) => favorite.collapsed = folded != 0,
            _ => {}
        }
    }
    // A category holds channels, never another category.
    if favorite.category {
        favorite.parent = None;
    }
    Some((position, favorite))
}

/// Base64 settings holding only the Favorites, whole: each item at its
/// place in `items`, and the rest of them as they came.
pub fn write(favorites: &Favorites) -> String {
    let mut message = favorites.rest.clone();
    for (position, favorite) in favorites.items.iter().enumerate() {
        let Ok(id) = favorite.id.parse::<u64>() else {
            continue;
        };
        let mut value = Vec::new();
        if !favorite.nickname.is_empty() {
            put_bytes(&mut value, NICKNAME, favorite.nickname.as_bytes());
        }
        put_varint(&mut value, TYPE << 3 | VARINT);
        put_varint(
            &mut value,
            if favorite.category {
                CATEGORY
            } else {
                REFERENCE_ORIGINAL
            },
        );
        if position > 0 {
            put_varint(&mut value, POSITION << 3 | VARINT);
            put_varint(&mut value, position as u64);
        }
        if let Some(parent) = favorite
            .parent
            .as_deref()
            .and_then(|parent| parent.parse::<u64>().ok())
        {
            put_fixed64(&mut value, PARENT_ID, parent);
        }
        if let Some(kind) = favorite.channel_type {
            let mut wrapper = Vec::new();
            put_varint(&mut wrapper, 1 << 3 | VARINT);
            put_varint(&mut wrapper, u64::from(kind));
            put_bytes(&mut value, CHANNEL_TYPE, &wrapper);
        }
        if favorite.collapsed {
            put_varint(&mut value, COLLAPSED << 3 | VARINT);
            put_varint(&mut value, 1);
        }
        let mut entry = Vec::new();
        put_fixed64(&mut entry, KEY, id);
        put_bytes(&mut entry, VALUE, &value);
        put_bytes(&mut message, FAVORITE_CHANNELS, &entry);
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, FAVORITES, &message);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, parent: Option<&str>) -> Favorite {
        Favorite {
            id: id.into(),
            parent: parent.map(str::to_owned),
            ..Favorite::default()
        }
    }

    #[test]
    fn favorites_go_to_discord_and_back_as_they_were() {
        let favorites = Favorites {
            items: vec![
                channel("300", None),
                Favorite {
                    id: "900".into(),
                    category: true,
                    nickname: "Games".into(),
                    collapsed: true,
                    ..Favorite::default()
                },
                Favorite {
                    nickname: "lobby".into(),
                    channel_type: Some(2),
                    ..channel("200", Some("900"))
                },
                channel("100", Some("900")),
            ],
            // `muted`, set, which BACKCORD keeps as it came.
            rest: vec![2 << 3, 1],
        };
        let written = write(&favorites);
        assert_eq!(read(&written), Some(favorites));
    }

    #[test]
    fn discords_own_favorites_read_in_their_order() {
        // As Discord's client writes them: the map's entries in any
        // order, each with its position, a channel's type wrapped.
        let entry = |id: u64, value: &[u8]| {
            let mut entry = Vec::new();
            put_fixed64(&mut entry, KEY, id);
            put_bytes(&mut entry, VALUE, value);
            entry
        };
        let placed = |position: u64| {
            let mut value = Vec::new();
            for (number, held) in [(TYPE, REFERENCE_ORIGINAL), (POSITION, position)] {
                put_varint(&mut value, number << 3 | VARINT);
                put_varint(&mut value, held);
            }
            value
        };
        let mut second = placed(2);
        put_bytes(&mut second, CHANNEL_TYPE, &[1 << 3, 0]);
        let first = placed(1);
        let mut message = Vec::new();
        put_bytes(&mut message, FAVORITE_CHANNELS, &entry(22, &second));
        put_bytes(&mut message, FAVORITE_CHANNELS, &entry(11, &first));
        let mut settings = Vec::new();
        // Another field before them, which isn't theirs.
        put_bytes(&mut settings, 11, &[]);
        put_bytes(&mut settings, FAVORITES, &message);
        let read = read(&base64::engine::general_purpose::STANDARD.encode(settings)).unwrap();
        let ids: Vec<&str> = read.items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["11", "22"]);
        assert_eq!(read.items[1].channel_type, Some(0));
        assert!(read.rest.is_empty());
    }

    #[test]
    fn settings_without_favorites_say_nothing_of_them() {
        assert_eq!(read(&crate::settings::write_server_order(&[&[1]])), None);
    }
}
