//! What the rail holds, worked out from the core's state: the DM home, the
//! DMs with unread messages, each server and folder, and the marks on them.

use super::*;

/// The DM home's marks, from the core's state: only whether it's selected.
pub fn home(state: &AppState) -> Home {
    // The home carries no unread mark and no count: BACKCORD's logo only.
    Home {
        selected: state.navigation == Navigation::DirectMessages,
        unread: false,
        badge: String::new(),
    }
}

/// The id of Hide Servers' folder at the rail's end.
pub const HIDDEN: &str = "hidden-servers";
/// Its colour: Discord's grey.
const HIDDEN_TINT: u32 = 0x0080_848E;

/// What the window keeps of the rail, apart from Discord's order: the
/// folders open, and the servers Hide Servers hides and Server Pinner
/// pins, while each is on, and whether the hidden ones show in a folder
/// of their own at the rail's end.
#[derive(Clone, Copy)]
pub struct Local<'a> {
    pub open_folders: &'a BTreeSet<String>,
    pub hidden: &'a [String],
    pub pinned: &'a [String],
    pub hidden_folder: bool,
    /// Muted Badges' choices (`view_extras.rs`).
    pub muted: crate::view_extras::MutedBadges,
    /// What Workspaces and Server Hours leave out is worked out from.
    pub prefs: &'a crate::layout::Prefs,
}

impl<'a> Local<'a> {
    pub fn of(layout: &'a crate::layout::Layout) -> Self {
        Self {
            open_folders: &layout.open_folders,
            hidden: hidden_servers(&layout.prefs),
            pinned: pinned_servers(&layout.prefs),
            hidden_folder: layout.prefs.hidden_servers_folder.unwrap_or(false),
            muted: crate::view_extras::MutedBadges::of(&layout.prefs),
            prefs: &layout.prefs,
        }
    }

    /// A row BACKCORD places, not Discord's order: a server pinned or
    /// hidden, or the hidden ones' folder. It neither drags nor takes a
    /// drop.
    pub fn placed(&self, id: &str) -> bool {
        id == HIDDEN
            || self.hidden.iter().any(|one| one == id)
            || self.pinned.iter().any(|one| one == id)
    }
}

/// The servers Hide Servers hides, by id: none while it's off.
pub fn hidden_servers(prefs: &crate::layout::Prefs) -> &[String] {
    if prefs.hide_servers.unwrap_or(false) {
        &prefs.hidden_servers
    } else {
        &[]
    }
}

/// The servers Server Pinner keeps at the rail's top, by id, the first
/// pinned first: none while it's off.
pub fn pinned_servers(prefs: &crate::layout::Prefs) -> &[String] {
    if prefs.server_pinner.unwrap_or(false) {
        &prefs.pinned_servers
    } else {
        &[]
    }
}

/// The rail's rows, from the core's state: the unread DMs (in the core's
/// order, latest first), a line, then the servers pinned, each server, and
/// each folder with its servers after it while it's open, then the hidden
/// servers' folder. Hidden servers show only there, and pinned ones only
/// at the top, out of their folders. Those Workspaces or Server Hours leave
/// out show nowhere.
pub fn rail(state: &AppState, local: Local<'_>) -> Vec<RailItem> {
    let Local {
        open_folders,
        hidden,
        pinned,
        hidden_folder,
        muted,
        prefs,
    } = local;
    let out = crate::place_tools::Out::of(prefs, state);
    let is_hidden = |server: &ChatServer| hidden.contains(&server.id);
    let is_pinned = |server: &ChatServer| pinned.contains(&server.id);
    let is_gone = |server: &ChatServer| is_hidden(server) || out.leaves(state, server);
    // Every room by id, looked up for each server's channels: FxHash, as
    // SipHash took most of the rail's time with thousands of channels.
    let rooms: rustc_hash::FxHashMap<&str, &Arc<ChatRoom>> = state
        .rooms
        .iter()
        .map(|room| (room.id.as_str(), room))
        .collect();
    let mut items: Vec<RailItem> = state
        .rooms
        .iter()
        .filter(|room| {
            room.direct
                && !room.request
                && room.category != discord::SPAM
                && (room.unread > 0 || room.mentions > 0)
        })
        .map(|room| RailItem {
            id: room.id.clone(),
            name: room.name.clone(),
            icon: room.avatar.clone(),
            kind: Kind::Dm,
            selected: false,
            unread: true,
            // Discord counts each of a DM's messages; Matrix counts its
            // unread messages apart from its mentions.
            badge: count_badge(room.mentions.max(room.unread)),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        })
        .collect();
    // Add a server, Quests and Explore servers, under the DMs and above the
    // servers.
    // Bot Accounts: joining servers, Quests and Explore are a person's.
    if (state.discord_online || state.preview) && !backcord_core::botlogin::active() {
        items.push(RailItem {
            id: ADD.into(),
            name: backcord_iced_kit::i18n::tr("Add a server").into(),
            icon: None,
            kind: Kind::Add,
            selected: false,
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        items.push(RailItem {
            id: QUESTS.into(),
            name: backcord_iced_kit::i18n::tr("Quests").into(),
            icon: None,
            kind: Kind::Quests,
            selected: state.quests.open,
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        items.push(RailItem {
            id: EXPLORE.into(),
            name: backcord_iced_kit::i18n::tr("Explore servers").into(),
            icon: None,
            kind: Kind::Explore,
            selected: state.explore.is_some(),
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
    }
    items.push(RailItem {
        id: "divider".into(),
        name: String::new(),
        icon: None,
        kind: Kind::Divider,
        selected: false,
        unread: false,
        badge: String::new(),
        call: false,
        media: None,
        busy: Busy::default(),
        unavailable: false,
    });
    // The Favorites, first of the servers while they hold anything or
    // show: unread while any of theirs is, with all their mentions.
    if !state.favorites.is_empty() || state.navigation == Navigation::Favorites {
        let ids = state.favorite_ids();
        let (mut unread, mut mentions) = (false, 0);
        for room in state
            .rooms
            .iter()
            .filter(|room| ids.contains(network_id(&room.id)))
        {
            unread |= room.mentions > 0 || (room.unread > 0 && !room.muted);
            mentions += room.mentions;
        }
        items.push(RailItem {
            id: FAVORITES.into(),
            name: backcord_iced_kit::i18n::tr("Favorites").into(),
            icon: None,
            kind: Kind::Favorites,
            selected: state.navigation == Navigation::Favorites,
            unread,
            badge: count_badge(mentions),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
    }
    let call = state
        .voice
        .active()
        .then_some(state.voice.room.as_deref())
        .flatten();
    let in_call = |server: &ChatServer| {
        call.is_some_and(|room| server.channels.iter().any(|channel| channel == room))
    };
    // The speaker of the call this account is in, as Discord's
    // GuildMediaStateStore has it: its own screen shared, else anyone on
    // camera in its channel.
    let call_media = || {
        if state.voice.sharing.is_some() {
            Media::Screen
        } else if call
            .and_then(|room| rooms.get(room))
            .is_some_and(|room| room.people.iter().any(|person| person.video))
        {
            Media::Video
        } else {
            Media::Voice
        }
    };
    let hidden = hidden_people(state);
    // A server's channels in one pass: whether any is unread, and its
    // mentions; one its channel list leaves out, or a Discord voice
    // channel's chat, marks it only by mentions, as in Discord's client
    // (GuildReadStateStore). And who is in its voice channels, which a
    // muted server's speaker leaves out unless this account is in a call
    // there.
    let marks = |server: &ChatServer| {
        let mut marks = ServerMarks::default();
        let voice = server.discord && !server.unavailable;
        for room in server
            .channels
            .iter()
            .filter_map(|channel| rooms.get(channel.as_str()))
            .filter(|room| !room.direct)
        {
            // Muted Badges: a muted channel's or server's mentions left
            // out, and a muted server's unread channels marking it.
            let mentions = if muted.quiet(server.muted, room.muted) {
                0
            } else {
                room.mentions
            };
            marks.unread = marks.unread
                || mentions > 0
                || (room.unread > 0
                    && (!server.muted || muted.server_unread)
                    && !room.unlisted
                    && !(server.discord && room.voice));
            marks.mentions += mentions;
            if voice && let Some(media) = room_media(room, &hidden) {
                if counted(server, room) {
                    marks.media = marks.media.max(Some(media));
                }
                // The card lists everyone the channel list shows in voice:
                // muted channels' and Stages' too, not the inactive one's.
                if carded(server, room) {
                    marks.busy.0.push(Arc::clone(room));
                }
            }
        }
        if in_call(server) {
            marks.media = Some(call_media());
        } else if server.muted && !muted.server_voice {
            marks.media = None;
        }
        marks
    };
    let selected = |server: &ChatServer| state.navigation == Navigation::Server(server.id.clone());
    // Server Pinner's, in the order pinned, out of their folders.
    for id in pinned {
        if let Some(server) = state
            .servers
            .iter()
            .find(|server| server.id == *id && !is_gone(server))
        {
            items.push(RailItem {
                call: in_call(server),
                ..RailItem::server(server, selected(server), marks(server))
            });
        }
    }
    // A folder's servers needn't sit side by side in the list: the folder
    // takes the place of its first, with all of them.
    let mut folders_done: HashSet<&str> = HashSet::new();
    for server in &state.servers {
        if is_gone(server) || is_pinned(server) {
            continue;
        }
        let Some(folder) = &server.folder else {
            items.push(RailItem {
                call: in_call(server),
                ..RailItem::server(server, selected(server), marks(server))
            });
            continue;
        };
        if !folders_done.insert(folder.id.as_str()) {
            continue;
        }
        let inside: Vec<&Arc<ChatServer>> = state
            .servers
            .iter()
            .filter(|other| {
                other
                    .folder
                    .as_ref()
                    .is_some_and(|other| other.id == folder.id)
                    && !is_gone(other)
                    && !is_pinned(other)
            })
            .collect();
        let open = open_folders.contains(&folder.id);
        let tint = folder.color.unwrap_or(FOLDER_COLOR);
        let (unread, mentions) = inside
            .iter()
            .map(|server| marks(server))
            .fold((false, 0), |(unread, mentions), one| {
                (unread || one.unread, mentions + one.mentions)
            });
        // A closed folder's speaker is only for the call this account is
        // in, as Discord's is, never for others in its servers' channels.
        let call = inside.iter().any(|server| in_call(server));
        let name = folder.name.clone().unwrap_or_else(|| {
            let mut names: Vec<_> = inside
                .iter()
                .take(3)
                .map(|server| server.name.as_str())
                .collect();
            if inside.len() > 3 {
                names.push("…");
            }
            names.join(", ")
        });
        items.push(RailItem {
            id: folder.id.clone(),
            name,
            icon: None,
            kind: Kind::Folder {
                open,
                tint,
                preview: inside
                    .iter()
                    .take(4)
                    .map(|server| (server_initials(&server.name), server.icon.clone()))
                    .collect(),
            },
            selected: inside.iter().any(|server| selected(server)),
            unread,
            badge: count_badge(mentions),
            call,
            media: call.then(call_media),
            busy: Busy::default(),
            unavailable: false,
        });
        if open {
            let last = inside.len() - 1;
            for (index, server) in inside.into_iter().enumerate() {
                items.push(RailItem {
                    kind: Kind::Nested {
                        tint,
                        last: index == last,
                    },
                    call: in_call(server),
                    ..RailItem::server(server, selected(server), marks(server))
                });
            }
        }
    }
    // Hide Servers' folder, at the end: quiet, as its servers are meant
    // to be, unless opened.
    let hidden: Vec<&Arc<ChatServer>> = if hidden_folder {
        state
            .servers
            .iter()
            .filter(|server| is_hidden(server))
            .collect()
    } else {
        Vec::new()
    };
    if !hidden.is_empty() {
        let open = open_folders.contains(HIDDEN);
        items.push(RailItem {
            id: HIDDEN.into(),
            name: backcord_iced_kit::i18n::tr("Hidden servers").into(),
            icon: None,
            kind: Kind::Folder {
                open,
                tint: HIDDEN_TINT,
                preview: hidden
                    .iter()
                    .take(4)
                    .map(|server| (server_initials(&server.name), server.icon.clone()))
                    .collect(),
            },
            selected: hidden.iter().any(|server| selected(server)),
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        if open {
            let last = hidden.len() - 1;
            for (index, server) in hidden.into_iter().enumerate() {
                items.push(RailItem {
                    kind: Kind::Nested {
                        tint: HIDDEN_TINT,
                        last: index == last,
                    },
                    call: in_call(server),
                    ..RailItem::server(server, selected(server), marks(server))
                });
            }
        }
    }
    items
}

/// The people the rail leaves out of who is in voice: those this Discord
/// account blocked or ignored, as Discord's server list does.
pub(crate) fn hidden_people(state: &AppState) -> HashSet<&str> {
    state
        .discord_blocked
        .iter()
        .map(|blocked| blocked.id.as_str())
        .chain(state.discord_ignored.iter().map(String::as_str))
        .collect()
}

/// A voice channel whose people count on its server's speaker and
/// tooltip, as Discord's: one this account may see, not a Stage, not the
/// inactive channel, not muted.
fn counted(server: &ChatServer, room: &ChatRoom) -> bool {
    room.voice
        && !room.locked
        && !room.muted
        && room.mark.kind != MarkKind::Stage
        && server.afk_channel.as_deref() != Some(room.id.as_str())
}

/// A voice channel whose people a server's card lists: one this account
/// may see, but the inactive channel.
fn carded(server: &ChatServer, room: &ChatRoom) -> bool {
    room.voice && !room.locked && server.afk_channel.as_deref() != Some(room.id.as_str())
}

/// Everyone a server's voice card counts, in its channels' order.
pub(super) fn card_people<'a>(
    busy: &'a [Arc<ChatRoom>],
    hidden: &HashSet<&str>,
) -> impl Iterator<Item = &'a VoicePerson> {
    busy.iter()
        .flat_map(|room| room.people.iter())
        .filter(move |person| !hidden.contains(person.id.as_str()))
}

/// The avatars a server's voice card shows, and no others: a large
/// server's hundreds in voice aren't fetched for the few faces it has.
pub(crate) fn card_pictures<'a>(
    busy: &'a Busy,
    hidden: &HashSet<&str>,
) -> impl Iterator<Item = &'a str> {
    let sharing = card_people(&busy.0, hidden)
        .filter(|person| person.streaming)
        .take(CARD_FACES);
    card_people(&busy.0, hidden)
        .take(CARD_FACES)
        .chain(sharing)
        .filter_map(|person| person.avatar.as_deref())
}

/// What a voice channel's people show on its server's speaker, if anyone
/// shown is in it.
fn room_media(room: &ChatRoom, hidden: &HashSet<&str>) -> Option<Media> {
    room.people
        .iter()
        .filter(|person| !hidden.contains(person.id.as_str()))
        .map(|person| {
            if person.streaming {
                Media::Screen
            } else if person.video {
                Media::Video
            } else {
                Media::Voice
            }
        })
        .max()
}

/// A server's letters without its icon: the first letter of up to three
/// words, as "Co-op crew" makes "CC".
pub fn server_initials(name: &str) -> String {
    let shown: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(3)
        .flat_map(char::to_uppercase)
        .collect();
    if shown.is_empty() { "?".into() } else { shown }
}

/// A tile's letters: a server's initials, a DM's first letter.
pub(super) fn tile_initials(item: &RailItem) -> String {
    match item.kind {
        Kind::Dm => initials(&item.name),
        _ => server_initials(&item.name),
    }
}
