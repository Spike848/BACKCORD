//! The people plug-ins kept on this PC (`backcord_discord::people_plus`):
//! what people's menus offer for them, and what they keep of what's written
//! there. Without Discord there's nothing to offer.

use crate::application::MenuChoice;

/// A look of someone's this account gives them, only here: User PFP's and
/// Edit Users' avatar, Edit Users' banner, Disguise's other person, and
/// Friend Tags' tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalLook {
    Avatar,
    Banner,
    Disguise,
    Tags,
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
        store(look).of(user).unwrap_or_default()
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
    store(look).set(user, text);
    #[cfg(not(feature = "discord"))]
    let _ = (look, user, text);
}

#[cfg(feature = "discord")]
fn store(look: LocalLook) -> &'static backcord_discord::people_plus::Texts {
    use backcord_discord::people_plus as plus;
    match look {
        LocalLook::Avatar => &plus::AVATARS,
        LocalLook::Banner => &plus::BANNERS,
        LocalLook::Disguise => &plus::DISGUISES,
        LocalLook::Tags => &plus::TAGS,
    }
}

/// I Remember You: notes the friends, the people of the one-to-one DMs
/// and the servers a Discord snapshot has.
#[cfg(feature = "discord")]
pub fn remember(snapshot: &backcord_discord::service::Snapshot) {
    if !backcord_discord::people_plus::remember_on() {
        return;
    }
    let mut people: Vec<(String, String, Option<String>, bool)> = snapshot
        .friend_list
        .iter()
        .map(|friend| (friend.user_id.clone(), friend.name.clone(), None, true))
        .collect();
    for dm in snapshot
        .conversations
        .iter()
        .filter(|dm| !dm.request && !dm.group)
    {
        if let Some(person) = &dm.person
            && !people.iter().any(|(id, ..)| id == person)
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
