//! The friends list's order and sections, as Discord's Phoenix client
//! offers them under Customize Friends List: organized by Active Now
//! (friends with live activity at the top), Alphabetical or Game (a
//! section for each game played now), friends in the same voice channel
//! grouped together, and the friend groups made on this device. Each
//! section folds away under its heading. All of it is kept in
//! `layout.json`'s `friends_list`, as Phoenix keeps its own on the device.

use std::collections::{BTreeSet, HashMap};

use backcord_core::chat::{ActivityKind, Friend};
use serde::{Deserialize, Serialize};

/// How the friends list is organized, as Phoenix's `FriendGrouping`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    /// Friends with live activity (a game, a stream, music, a voice
    /// channel) at the top.
    ActiveNow,
    #[default]
    Alphabetical,
    /// A section for each game played now, then everyone else.
    Game,
}

impl Grouping {
    pub const ALL: [Self; 3] = [Self::ActiveNow, Self::Alphabetical, Self::Game];

    /// Its name in `layout.json` and in the Customize menu's rows.
    pub fn key(self) -> &'static str {
        match self {
            Self::ActiveNow => "active_now",
            Self::Alphabetical => "alphabetical",
            Self::Game => "game",
        }
    }

    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|grouping| grouping.key() == key)
    }
}

/// The friends list's own settings: its order, whether friends in one
/// voice channel go together, the sections folded, and the friend groups.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct FriendsList {
    pub grouping: Grouping,
    pub group_voice: bool,
    /// The folded sections, by [`Section::key`].
    pub collapsed: BTreeSet<String>,
    pub groups: Vec<FriendGroup>,
}

/// A friend group made on this device, as Phoenix's `FriendGroup`: its
/// id, its name and its friends' user ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct FriendGroup {
    pub id: String,
    pub name: String,
    pub users: Vec<String>,
}

impl FriendsList {
    /// A new group's id: unused by the others.
    pub fn new_id(&self, now: u64) -> String {
        let mut id = now;
        while self.groups.iter().any(|group| group.id == id.to_string()) {
            id += 1;
        }
        id.to_string()
    }
}

/// What a section is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    /// A friend group, by its id.
    Group(&'a str),
    /// Friends in one voice channel: its room, and how many others in it
    /// aren't listed with them.
    Voice {
        room: &'a str,
        others: usize,
    },
    Game,
    ActiveNow,
    /// Everyone else, under the tab's own heading.
    Rest,
}

/// A section of the list: its heading's words and its friends in order.
#[derive(Clone, Debug)]
pub struct Section<'a> {
    pub kind: Kind<'a>,
    pub title: String,
    pub friends: Vec<&'a Friend>,
}

impl Section<'_> {
    /// Its name in [`FriendsList::collapsed`].
    pub fn key(&self) -> String {
        match &self.kind {
            Kind::Group(id) => format!("group:{id}"),
            Kind::Voice { room, .. } => format!("voice:{room}"),
            Kind::Game => format!("game:{}", self.title),
            Kind::ActiveNow => "active_now".to_owned(),
            Kind::Rest => "rest".to_owned(),
        }
    }
}

/// Where someone in a voice channel is: its room, its name, its server's.
pub type Spot<'a> = (&'a str, &'a str, &'a str);

/// What [`sections`] reads besides the friends.
pub struct Around<'a, 'b> {
    /// Where each person in a voice channel is, by their id.
    pub spots: &'b HashMap<&'a str, Spot<'a>>,
    /// How many people are in each voice channel, by its room.
    pub people: &'b HashMap<&'a str, usize>,
    /// The heading of everyone else: the tab's, "Online" or "All Friends".
    pub rest: &'a str,
    /// Something is searched for: groups with none of it hide.
    pub searching: bool,
    /// Sort Friends by Date: friends in a section go by when they became
    /// friends, the newest first (true) or the oldest; none for by name.
    pub by_date: Option<bool>,
}

/// The game a friend is playing now, if any.
fn game(friend: &Friend) -> Option<&str> {
    friend
        .activities
        .iter()
        .find(|activity| activity.kind == ActivityKind::Playing)
        .map(|activity| &*activity.name)
}

/// The sections `shown` (the friends the tab and search leave) fall into:
/// the friend groups first, in the order made, each friend there taken out
/// of the rest; then, while grouped, a section for each voice channel
/// friends are in; then as organized: Active Now's live ones, or each
/// game's players by the game's name; then everyone else. Friends in a
/// section go by name. A section with no friends shows only for a group
/// (unless searching), or for everyone else when nothing else shows.
pub fn sections<'a>(
    shown: &[&'a Friend],
    list: &'a FriendsList,
    around: &Around<'a, '_>,
) -> Vec<Section<'a>> {
    let by_name = |friends: &mut Vec<&'a Friend>| {
        friends.sort_by_cached_key(|friend| (friend.name.to_lowercase(), friend.id.as_str()));
        if let Some(newest) = around.by_date {
            // Those with no date last, by name as they are.
            friends.sort_by_key(|friend| match friend.since {
                Some(since) if newest => (0, u64::MAX - since),
                Some(since) => (0, since),
                None => (1, 0),
            });
        }
    };
    let mut sections = Vec::new();
    let mut placed: BTreeSet<&str> = BTreeSet::new();
    for group in &list.groups {
        let mut friends: Vec<&'a Friend> = shown
            .iter()
            .copied()
            .filter(|friend| group.users.contains(&friend.id))
            .collect();
        placed.extend(friends.iter().map(|friend| friend.id.as_str()));
        if friends.is_empty() && around.searching {
            continue;
        }
        by_name(&mut friends);
        sections.push(Section {
            kind: Kind::Group(&group.id),
            title: group.name.clone(),
            friends,
        });
    }
    let mut rest: Vec<&'a Friend> = shown
        .iter()
        .copied()
        .filter(|friend| !placed.contains(friend.id.as_str()))
        .collect();
    by_name(&mut rest);
    if list.group_voice {
        // Each channel once, by its name then its server's.
        let mut rooms: Vec<Spot<'a>> = Vec::new();
        for friend in &rest {
            if let Some(&spot) = around.spots.get(friend.id.as_str())
                && !rooms.iter().any(|room| room.0 == spot.0)
            {
                rooms.push(spot);
            }
        }
        rooms.sort_by_key(|(room, channel, server)| {
            (channel.to_lowercase(), server.to_lowercase(), *room)
        });
        for (room, channel, server) in rooms {
            let friends: Vec<&'a Friend> = rest
                .iter()
                .copied()
                .filter(|friend| {
                    around
                        .spots
                        .get(friend.id.as_str())
                        .is_some_and(|spot| spot.0 == room)
                })
                .collect();
            let inside = around.people.get(room).copied().unwrap_or(0);
            sections.push(Section {
                kind: Kind::Voice {
                    room,
                    others: inside.saturating_sub(friends.len()),
                },
                title: if server.is_empty() {
                    channel.to_owned()
                } else {
                    format!("{channel} \u{2014} {server}")
                },
                friends,
            });
        }
        rest.retain(|friend| !around.spots.contains_key(friend.id.as_str()));
    }
    match list.grouping {
        Grouping::Alphabetical => {}
        Grouping::ActiveNow => {
            let (live, others): (Vec<&'a Friend>, Vec<&'a Friend>) =
                rest.into_iter().partition(|friend| {
                    !friend.activities.is_empty() || around.spots.contains_key(friend.id.as_str())
                });
            if !live.is_empty() {
                sections.push(Section {
                    kind: Kind::ActiveNow,
                    title: backcord_iced_kit::i18n::tr("Active Now").to_owned(),
                    friends: live,
                });
            }
            rest = others;
        }
        Grouping::Game => {
            let mut games: Vec<&'a str> = rest.iter().filter_map(|friend| game(friend)).collect();
            // One section a game, whatever the case its name is in.
            let same = |one: &str, other: &str| one.to_lowercase() == other.to_lowercase();
            games.sort_by_cached_key(|name| name.to_lowercase());
            games.dedup_by(|one, other| same(one, other));
            for name in games {
                sections.push(Section {
                    kind: Kind::Game,
                    title: name.to_owned(),
                    friends: rest
                        .iter()
                        .copied()
                        .filter(|friend| game(friend).is_some_and(|played| same(played, name)))
                        .collect(),
                });
            }
            rest.retain(|friend| game(friend).is_none());
        }
    }
    let others_show = sections.iter().any(|section| !section.friends.is_empty());
    if !rest.is_empty() || !others_show {
        sections.push(Section {
            kind: Kind::Rest,
            title: around.rest.to_owned(),
            friends: rest,
        });
    }
    sections
}

/// What a line of the list shows.
#[derive(Clone, Debug)]
pub enum Entry<'a> {
    /// A section's heading: the section, and whether it's folded.
    Head(Section<'a>, bool),
    Friend(&'a Friend),
}

/// A line of the list, where it sits and how tall it is.
#[derive(Clone, Debug)]
pub struct Placed<'a> {
    pub top: f32,
    pub height: f32,
    pub entry: Entry<'a>,
}

/// The list's lines, top to bottom: each section's heading `head` tall,
/// then its friends `row` tall each unless it's folded; and their height
/// in all.
pub fn place<'a>(
    sections: Vec<Section<'a>>,
    collapsed: &BTreeSet<String>,
    head: f32,
    row: f32,
) -> (Vec<Placed<'a>>, f32) {
    let mut lines = Vec::new();
    let mut top = 0.0;
    for section in sections {
        let folded = collapsed.contains(&section.key());
        let friends = if folded {
            Vec::new()
        } else {
            section.friends.clone()
        };
        lines.push(Placed {
            top,
            height: head,
            entry: Entry::Head(section, folded),
        });
        top += head;
        for friend in friends {
            lines.push(Placed {
                top,
                height: row,
                entry: Entry::Friend(friend),
            });
            top += row;
        }
    }
    (lines, top)
}

/// The lines within `scroll`'s view and its margin. A list grown short
/// enough to fit, as one of its sections folds, reports nothing, so one
/// scrolled further than its lines reach is at their end.
pub fn in_view<'a, 'b>(
    lines: &'b [Placed<'a>],
    scroll: crate::sync::Scroll,
) -> impl Iterator<Item = &'b Placed<'a>> {
    let end = lines.last().map_or(0.0, |line| line.top + line.height);
    let offset = scroll.offset.min((end - scroll.height).max(0.0));
    let (from, to) = (
        offset - crate::sync::MARGIN,
        offset + scroll.height + crate::sync::MARGIN,
    );
    lines
        .iter()
        .filter(move |line| line.top + line.height >= from && line.top <= to)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use backcord_core::chat::{Activity, ActivityKind, Friend, Presence};

    use super::*;

    fn friend(id: &str, name: &str) -> Friend {
        Friend {
            id: id.into(),
            name: name.into(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: Some(Presence::Online),
            activity: None,
            activities: Default::default(),
            since: None,
        }
    }

    fn playing(id: &str, name: &str, game: &str) -> Friend {
        Friend {
            activities: Arc::from([Activity {
                kind: ActivityKind::Playing,
                name: game.into(),
                details: None,
                state: None,
                party: None,
                party_id: None,
                application_id: None,
                start: None,
                end: None,
                large_image: None,
                large_text: None,
                small_image: None,
                small_text: None,
                url: None,
                link: None,
                emoji: None,
                buttons: Box::new([]),
                session_id: None,
                joinable: false,
            }]),
            ..friend(id, name)
        }
    }

    /// Each section's title and its friends' names.
    fn shown(sections: &[Section<'_>]) -> Vec<(String, Vec<String>)> {
        sections
            .iter()
            .map(|section| {
                (
                    section.title.clone(),
                    section
                        .friends
                        .iter()
                        .map(|friend| friend.name.clone())
                        .collect(),
                )
            })
            .collect()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_list_grown_short_shows_wherever_it_was_scrolled() {
        fn section(friends: &[Friend]) -> Section<'_> {
            Section {
                kind: Kind::Rest,
                title: "Online".into(),
                friends: friends.iter().collect(),
            }
        }
        let friends: Vec<Friend> = (0..40)
            .map(|index| friend(&index.to_string(), "someone"))
            .collect();
        let scroll = crate::sync::Scroll {
            offset: 2_000.0,
            height: 600.0,
        };
        let (long, _) = place(vec![section(&friends)], &BTreeSet::new(), 40.0, 60.0);
        assert!(in_view(&long, scroll).all(|line| line.top > 0.0));
        // Most of them went: what's left fits, and shows whole.
        let (short, _) = place(vec![section(&friends[..3])], &BTreeSet::new(), 40.0, 60.0);
        assert_eq!(in_view(&short, scroll).count(), 4, "a heading and three");
    }

    #[test]
    fn sort_friends_by_date_orders_each_section_by_when_they_became_friends() {
        let since = |id: &str, name: &str, since| Friend {
            since,
            ..friend(id, name)
        };
        let friends = [
            since("1", "zed", Some(300)),
            since("2", "Bea", None),
            since("3", "amy", Some(100)),
            since("4", "Carl", Some(200)),
            since("5", "abe", None),
        ];
        let shown_friends: Vec<&Friend> = friends.iter().collect();
        let (spots, people) = (HashMap::new(), HashMap::new());
        let around = |by_date| Around {
            spots: &spots,
            people: &people,
            rest: "Online",
            searching: false,
            by_date,
        };
        let list = FriendsList::default();
        let listed = |by_date| {
            shown(&sections(&shown_friends, &list, &around(by_date)))[0]
                .1
                .clone()
        };
        assert_eq!(
            listed(Some(true)),
            names(&["zed", "Carl", "amy", "abe", "Bea"])
        );
        assert_eq!(
            listed(Some(false)),
            names(&["amy", "Carl", "zed", "abe", "Bea"])
        );
        assert_eq!(listed(None), names(&["abe", "amy", "Bea", "Carl", "zed"]));
    }

    #[test]
    fn friends_sort_by_name_activity_or_game() {
        let friends = [
            friend("1", "zed"),
            playing("2", "Bea", "Factorio"),
            playing("3", "amy", "Celeste"),
            friend("4", "Carl"),
            playing("5", "Dan", "Factorio"),
        ];
        let shown_friends: Vec<&Friend> = friends.iter().collect();
        let (spots, people) = (HashMap::new(), HashMap::new());
        let around = Around {
            spots: &spots,
            people: &people,
            rest: "Online",
            searching: false,
            by_date: None,
        };
        let mut list = FriendsList::default();
        assert_eq!(
            shown(&sections(&shown_friends, &list, &around)),
            [(
                "Online".to_owned(),
                names(&["amy", "Bea", "Carl", "Dan", "zed"])
            )],
            "alphabetical, whatever the case"
        );
        list.grouping = Grouping::ActiveNow;
        assert_eq!(
            shown(&sections(&shown_friends, &list, &around)),
            [
                ("Active Now".to_owned(), names(&["amy", "Bea", "Dan"])),
                ("Online".to_owned(), names(&["Carl", "zed"])),
            ]
        );
        list.grouping = Grouping::Game;
        assert_eq!(
            shown(&sections(&shown_friends, &list, &around)),
            [
                ("Celeste".to_owned(), names(&["amy"])),
                ("Factorio".to_owned(), names(&["Bea", "Dan"])),
                ("Online".to_owned(), names(&["Carl", "zed"])),
            ]
        );
        // A game's name in another case is the same game: one section.
        let cased = [
            playing("1", "Ann", "Minecraft"),
            playing("2", "Bob", "minecraft"),
            playing("3", "Cy", "Minecraft"),
        ];
        let cased: Vec<&Friend> = cased.iter().collect();
        assert_eq!(
            shown(&sections(&cased, &list, &around)),
            [("Minecraft".to_owned(), names(&["Ann", "Bob", "Cy"]))]
        );
    }

    #[test]
    fn groups_come_first_and_voice_channels_hold_their_friends_together() {
        let friends = [
            friend("1", "Ann"),
            friend("2", "Bob"),
            friend("3", "Cy"),
            friend("4", "Di"),
        ];
        let shown_friends: Vec<&Friend> = friends.iter().collect();
        let spots = HashMap::from([
            ("2", ("room-a", "Lounge", "Home")),
            ("3", ("room-a", "Lounge", "Home")),
            ("4", ("room-b", "Games", "Home")),
            // Someone not among the friends shown.
            ("9", ("room-a", "Lounge", "Home")),
        ]);
        let people = HashMap::from([("room-a", 3), ("room-b", 1)]);
        let around = Around {
            spots: &spots,
            people: &people,
            rest: "All Friends",
            searching: false,
            by_date: None,
        };
        let list = FriendsList {
            group_voice: true,
            groups: vec![
                FriendGroup {
                    id: "g1".into(),
                    name: "Raid".into(),
                    users: vec!["4".into(), "1".into()],
                },
                FriendGroup {
                    id: "g2".into(),
                    name: "Empty".into(),
                    users: Vec::new(),
                },
            ],
            ..FriendsList::default()
        };
        let made = sections(&shown_friends, &list, &around);
        assert_eq!(
            shown(&made),
            [
                ("Raid".to_owned(), names(&["Ann", "Di"])),
                ("Empty".to_owned(), Vec::new()),
                ("Lounge \u{2014} Home".to_owned(), names(&["Bob", "Cy"])),
            ],
            "the group's friends go no further, and nobody else is left"
        );
        assert_eq!(
            made[2].kind,
            Kind::Voice {
                room: "room-a",
                others: 1
            }
        );
        // A search hides a group with none of it.
        let searching = Around {
            searching: true,
            by_date: None,
            ..around
        };
        let made = sections(&shown_friends[..2], &list, &searching);
        assert_eq!(
            shown(&made),
            [
                ("Raid".to_owned(), names(&["Ann"])),
                ("Lounge \u{2014} Home".to_owned(), names(&["Bob"])),
            ]
        );
    }

    #[test]
    fn a_folded_section_keeps_only_its_heading() {
        let friends = [friend("1", "Ann"), friend("2", "Bob")];
        let shown_friends: Vec<&Friend> = friends.iter().collect();
        let (spots, people) = (HashMap::new(), HashMap::new());
        let around = Around {
            spots: &spots,
            people: &people,
            rest: "Online",
            searching: false,
            by_date: None,
        };
        let list = FriendsList {
            groups: vec![FriendGroup {
                id: "g".into(),
                name: "Close".into(),
                users: vec!["1".into()],
            }],
            collapsed: BTreeSet::from(["group:g".to_owned()]),
            ..FriendsList::default()
        };
        let (lines, total) = place(
            sections(&shown_friends, &list, &around),
            &list.collapsed,
            40.0,
            60.0,
        );
        let tops: Vec<(f32, bool)> = lines
            .iter()
            .map(|line| (line.top, matches!(line.entry, Entry::Head(..))))
            .collect();
        assert_eq!(tops, [(0.0, true), (40.0, true), (80.0, false)]);
        assert_eq!(total, 140.0);
        assert!(matches!(&lines[0].entry, Entry::Head(_, true)));
        // Kept and read back as Phoenix names the orders.
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json["grouping"], "alphabetical");
        let back: FriendsList = serde_json::from_value(json).unwrap();
        assert_eq!(back, list);
        let old: FriendsList = serde_json::from_str("{}").unwrap();
        assert_eq!(old, FriendsList::default());
    }
}
