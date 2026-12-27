//! The people plug-ins kept on this PC (`backcord_discord::people_plus`):
//! what people's menus offer for them, and what they keep of what's written
//! there. Without Discord there's nothing to offer.

use crate::application::MenuChoice;

/// A look of someone's this account gives them, only here: User PFP's and
/// Edit Users' avatar, Edit Users' banner, Disguise's other person, Friend
/// Tags' tags, and Birthdays' day, which the bookmarks' shelf keeps
/// (`application/birthdays.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalLook {
    Avatar,
    Banner,
    Disguise,
    Tags,
    Birthday,
}

/// The local looks people's menus offer, as the plug-ins turned on say.
pub fn menu_choices() -> Vec<MenuChoice> {
    #[cfg(feature = "discord")]
    {
        use backcord_discord::people_plus as plus;
        [
            (plus::avatars_on(), LocalLook::Avatar),
            (plus::banners_on(), LocalLook::Banner),
            (plus::disguise_on(), LocalLook::Disguise),
            (plus::tags_on(), LocalLook::Tags),
            (plus::birthdays_on(), LocalLook::Birthday),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, look)| MenuChoice::LocalLook(look))
        .collect()
    }
    #[cfg(not(feature = "discord"))]
    Vec::new()
}

/// What's kept of `look` for `user`, as its dialog starts.
pub fn kept(look: LocalLook, user: &str) -> String {
    #[cfg(feature = "discord")]
    {
        store(look)
            .and_then(|kept| kept.of(user))
            .unwrap_or_default()
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = (look, user);
        String::new()
    }
}

/// Keeps `text` as `user`'s `look`, or forgets it with an empty one.
pub fn keep(look: LocalLook, user: &str, text: &str) {
    #[cfg(feature = "discord")]
    if let Some(kept) = store(look) {
        kept.set(user, text);
    }
    #[cfg(not(feature = "discord"))]
    let _ = (look, user, text);
}

/// Where `look` is kept here; none for a birthday, which the shelf keeps.
#[cfg(feature = "discord")]
fn store(look: LocalLook) -> Option<&'static backcord_discord::people_plus::Texts> {
    use backcord_discord::people_plus as plus;
    match look {
        LocalLook::Avatar => Some(&plus::AVATARS),
        LocalLook::Banner => Some(&plus::BANNERS),
        LocalLook::Disguise => Some(&plus::DISGUISES),
        LocalLook::Tags => Some(&plus::TAGS),
        LocalLook::Birthday => None,
    }
}

/// I Remember You: notes the friends, the people of the one-to-one DMs
/// and the servers a Discord snapshot has.
#[cfg(feature = "discord")]
pub fn remember(snapshot: &backcord_discord::service::Snapshot) {
    use std::hash::{Hash, Hasher};
    if !backcord_discord::people_plus::remember_on() {
        return;
    }
    // Snapshots share what didn't change: the same friends, DMs and servers
    // are the same allocations, and nothing new is noted. This runs on
    // every snapshot.
    static NOTED: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::ptr::hash(snapshot.friend_list.as_ptr(), &mut hasher);
    snapshot.friend_list.len().hash(&mut hasher);
    for dm in &snapshot.conversations {
        std::ptr::hash(std::sync::Arc::as_ptr(dm), &mut hasher);
    }
    for marked in &snapshot.servers {
        std::ptr::hash(std::sync::Arc::as_ptr(&marked.server), &mut hasher);
    }
    let seen = hasher.finish();
    {
        let mut noted = NOTED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *noted == seen {
            return;
        }
        *noted = seen;
    }
    let mut people: Vec<(String, String, Option<String>, bool)> = snapshot
        .friend_list
        .iter()
        .map(|friend| (friend.user_id.clone(), friend.name.clone(), None, true))
        .collect();
    let mut known: std::collections::HashSet<String> =
        people.iter().map(|(id, ..)| id.clone()).collect();
    for dm in snapshot
        .conversations
        .iter()
        .filter(|dm| !dm.request && !dm.group)
    {
        if let Some(person) = &dm.person
            && known.insert(person.clone())
        {
            people.push((person.clone(), dm.name.clone(), None, false));
        }
    }
    let servers: Vec<(String, String)> = snapshot
        .servers
        .iter()
        .map(|marked| (marked.server.id.clone(), marked.server.name.clone()))
        .collect();
    backcord_discord::people_plus::note(&people, &servers);
}
