//! Profile cards, the profile beside a DM, and role cards.

use super::*;
use crate::chat::{ProfileWidget, Wishlist};
use std::time::{Duration, Instant};

/// A profile that stays on screen, as the one beside a DM does, is asked for
/// again after this long while the window is in front: Discord sends no
/// event for someone's new banner, bio or theme.
pub(super) const REFRESH_AFTER: Duration = Duration::from_secs(5 * 60);
/// The same as the window comes back in front. Longer than the minute a
/// fetched profile is given again for.
pub(super) const REFRESH_ON_RETURN: Duration = Duration::from_secs(75);
/// The least between two asks for a profile whose person keeps changing.
const REFRESH_GAP: Duration = Duration::from_secs(10);

/// Where asking for this account's own profile again stands.
#[derive(Default)]
pub(super) struct OwnAsks {
    /// It changed since it was last asked for.
    changed: bool,
    asked: Option<Instant>,
}

impl Application {
    /// Shows someone in the open conversation, or else a Discord friend.
    pub(super) fn show_profile(&mut self, user: String, large: bool) -> Vec<Effect> {
        let (Some(room), Some(member)) = (self.state.selected_room(), self.state.person(&user))
        else {
            let effects = self.show_friend_profile(user.clone(), large);
            if self
                .state
                .profile
                .as_ref()
                .is_some_and(|view| view.profile.id == user)
            {
                return effects;
            }
            return self.show_linked_discord_profile(user, large);
        };
        let member = &member;
        let discord = room.network == Network::Discord;
        let role = match member.role {
            Role::Admin => Some("Admin"),
            Role::Moderator => Some("Moderator"),
            Role::Member => None,
        };
        let profile = Profile {
            id: member.id.clone(),
            name: member.name.clone(),
            // A Discord username comes with the profile.
            handle: if discord {
                String::new()
            } else {
                member.id.clone()
            },
            avatar: member.avatar.clone(),
            decoration: member.decoration.clone(),
            style: member.style.clone(),
            presence: member.presence,
            activity: member.activity.clone(),
            activities: member.activities.clone(),
            // Discord's roles come with the profile too.
            roles: role
                .filter(|_| !discord)
                .map(|name| ProfileRole {
                    id: String::new(),
                    name: name.into(),
                    color: None,
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        let room = room.id.clone();
        self.open_profile(room, profile, large)
    }

    /// Opens a Discord profile named only by its user id, as behind a
    /// `/users/{id}` link. The id stands in as the name until the fetch
    /// fills the card; the open room when it is Discord's is the context
    /// for a server profile, and a DM makes Discord answer with their
    /// main profile when there is no such room.
    fn show_linked_discord_profile(&mut self, user: String, large: bool) -> Vec<Effect> {
        if !self.state.discord_online
            || user.is_empty()
            || !user.bytes().all(|byte| byte.is_ascii_digit())
        {
            return vec![];
        }
        let room = self
            .state
            .selected_room()
            .filter(|room| room.network == Network::Discord)
            .map(|room| room.id.clone())
            .or_else(|| {
                self.state
                    .rooms
                    .iter()
                    .find(|room| room.network == Network::Discord && room.direct)
                    .map(|room| room.id.clone())
            })
            .or_else(|| {
                self.state
                    .rooms
                    .iter()
                    .find(|room| room.network == Network::Discord)
                    .map(|room| room.id.clone())
            });
        let Some(room) = room else {
            return vec![];
        };
        self.open_profile(
            room,
            Profile {
                id: user.clone(),
                name: user,
                ..Default::default()
            },
            large,
        )
    }

    pub(super) fn show_dm_profile(&mut self, id: String) -> Vec<Effect> {
        let Some((room, person)) = self
            .state
            .rooms
            .iter()
            .filter(|room| room.id == id)
            .find_map(|room| Some((room, room.person.clone()?)))
        else {
            return vec![];
        };
        let profile = dm_profile(room, person);
        self.open_profile(id, profile, true)
    }

    pub(super) fn show_friend_profile(&mut self, user: String, large: bool) -> Vec<Effect> {
        let listed = self
            .state
            .profile
            .iter()
            .chain(&self.state.panel_profile)
            .flat_map(|view| &view.profile.friends)
            .find(|friend| friend.id == user);
        let friend = self.state.friends.iter().find(|friend| friend.id == user);
        let Some(name) = friend
            .map(|friend| &friend.name)
            .or(listed.map(|listed| &listed.name))
        else {
            return vec![];
        };
        let profile = Profile {
            id: user.clone(),
            name: name.clone(),
            avatar: friend
                .and_then(|friend| friend.avatar.clone())
                .or_else(|| listed.and_then(|listed| listed.avatar.clone())),
            presence: friend.and_then(|friend| friend.presence),
            activity: friend.and_then(|friend| friend.activity.clone()),
            activities: friend
                .map(|friend| friend.activities.clone())
                .unwrap_or_default(),
            ..Default::default()
        };
        // Their DM's profile is their own; elsewhere, the open
        // server's, as Discord shows someone clicked there.
        let room = self
            .state
            .rooms
            .iter()
            .find(|room| room.direct && room.person.as_ref() == Some(&user))
            .map(|room| room.id.clone())
            .or_else(|| self.state.selected.clone());
        let Some(room) = room else {
            return vec![];
        };
        self.open_profile(room, profile, large)
    }

    pub(super) fn show_role(&mut self, role: String) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        // Named as the message shows it, until the backend answers.
        let name = self
            .state
            .messages
            .iter()
            .flat_map(|message| &message.mentions)
            .find(|mention| mention.target == Target::Role(role.clone()))
            .map(|mention| mention.text.trim_start_matches('@').to_owned())
            .unwrap_or_default();
        self.state.role = Some(RoleView {
            id: role.clone(),
            name,
            color: None,
            members: None,
        });
        if self.state.preview || Network::of(&room) != Network::Discord {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RoleMembers { room, role },
        ))]
    }

    /// Opens a profile card with what BACKCORD knows, and fetches the rest of a
    /// Discord profile.
    pub(super) fn open_profile(
        &mut self,
        room: String,
        profile: Profile,
        large: bool,
    ) -> Vec<Effect> {
        let fetch = Network::of(&room) == Network::Discord && !self.state.preview;
        // Always Expand Profiles: the full profile, never the card.
        let large = large || crate::extras::always_expand_profiles();
        let user = profile.id.clone();
        self.state.profile = Some(Arc::new(ProfileView {
            profile,
            room: Some(room.clone()),
            large,
            loading: fetch,
            asked: fetch.then(Instant::now),
            kept: false,
            note: None,
            note_load: if fetch {
                NoteLoad::Loading
            } else {
                NoteLoad::Came
            },
            ..Default::default()
        }));
        if fetch {
            // Live in a call: its preview, fresh, as Discord's card shows it.
            let live = self
                .state
                .rooms
                .iter()
                .find(|room| {
                    room.people
                        .iter()
                        .any(|person| person.id == user && person.streaming)
                })
                .map(|room| room.id.clone());
            let mut effects = vec![Effect::Backend(Command::Discord(DiscordCommand::Profile {
                room,
                user: user.clone(),
                effect: self.state.cosmetics.effects,
                frame: self.state.cosmetics.frames,
            }))];
            if let Some(room) = live {
                effects.push(Effect::Backend(Command::Discord(
                    DiscordCommand::StreamPreview { room, user },
                )));
            }
            effects
        } else {
            vec![]
        }
    }

    /// Asks again for a profile whose rest didn't come.
    pub(super) fn retry_profile(&mut self, panel: bool) -> Vec<Effect> {
        let view = if panel {
            &mut self.state.panel_profile
        } else {
            &mut self.state.profile
        };
        let Some(view) = view
            .as_mut()
            .filter(|view| view.note.is_some() && !view.loading)
        else {
            return vec![];
        };
        let Some(room) = view.room.clone() else {
            return vec![];
        };
        let view = Arc::make_mut(view);
        view.note = None;
        view.loading = true;
        // The note comes after the profile.
        if view.note_load == NoteLoad::Failed {
            view.note_load = NoteLoad::Loading;
        }
        view.asked = Some(Instant::now());
        vec![Effect::Backend(Command::Discord(DiscordCommand::Profile {
            room,
            user: view.profile.id.clone(),
            effect: self.state.cosmetics.effects,
            frame: self.state.cosmetics.frames,
        }))]
    }

    /// Someone changed: their profiles on screen are asked for again, and
    /// this account's own for its card.
    pub(super) fn profile_changed(&mut self, user: &str) -> Vec<Effect> {
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.profile.id == user)
        {
            Arc::make_mut(view).changed = true;
        }
        // In a call, their tile's colours too.
        if let Some((_, changed)) = self.state.call_profiles_asked.get_mut(user) {
            *changed = true;
        }
        if self.state.discord_user.as_deref() == Some(user) {
            self.own_profile_asks.changed = self.state.account_profile.is_some();
        }
        vec![]
    }

    /// This account wears something else, which no event says: its card's
    /// profile is asked for again, if there's one.
    pub(super) fn own_look_changed(&mut self) -> Vec<Effect> {
        self.own_profile_asks.changed |= self.state.account_profile.is_some();
        self.refresh_own_profile()
    }

    /// Asks again for this account's own profile once it changed, for its
    /// card. A save of the editor's reads it back itself.
    fn refresh_own_profile(&mut self) -> Vec<Effect> {
        let asks = &self.own_profile_asks;
        let saving = self
            .state
            .profile_editor
            .as_ref()
            .is_some_and(|editor| editor.saving || editor.refreshing);
        if !asks.changed || saving || asks.asked.is_some_and(|at| at.elapsed() < REFRESH_GAP) {
            return vec![];
        }
        self.own_profile_asks = OwnAsks {
            changed: false,
            asked: Some(Instant::now()),
        };
        self.load_own_profile()
    }

    /// Asks again for the profiles on screen whose person changed, or that
    /// were asked for `age` ago with the window in front. What shows stays
    /// until the new one comes, and if it doesn't.
    pub(super) fn refresh_profiles(&mut self, age: Duration) -> Vec<Effect> {
        if self.state.preview || !self.state.discord_online {
            return vec![];
        }
        let looked_at = self.looked_at();
        let (effect, frame) = (self.state.cosmetics.effects, self.state.cosmetics.frames);
        let mut effects = self.refresh_own_profile();
        let saving = self.board_move.is_some();
        let me = self.state.discord_user.as_ref();
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
        {
            // One waiting, or that failed and offers Try Again, stays.
            if view.loading || view.refreshing || view.note.is_some() {
                continue;
            }
            let Some((since, room)) = view.asked.map(|at| at.elapsed()).zip(view.room.clone())
            else {
                continue;
            };
            let due = (looked_at && since >= age) || (view.changed && since >= REFRESH_GAP);
            if !due {
                continue;
            }
            let view = Arc::make_mut(view);
            view.refreshing = true;
            view.changed = false;
            // Its board on its way to Discord, the answer may be from before.
            view.board_moved = saving && view.large && Some(&view.profile.id) == me;
            view.asked = Some(Instant::now());
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Profile {
                room,
                user: view.profile.id.clone(),
                effect,
                frame,
            })));
        }
        effects
    }

    /// Fills in a profile on screen with the rest Discord sent, or says it
    /// didn't, unless it shows the one kept from before. One asked for in
    /// another room, so maybe another server's, isn't the one on screen.
    pub(super) fn show_fetched_profile(
        &mut self,
        room: Option<&str>,
        user: String,
        result: Result<Profile, String>,
    ) -> Vec<Effect> {
        if let Ok(profile) = &result {
            self.keep_own_profile(&user, profile);
            self.keep_theme(&user, profile);
            #[cfg(feature = "discord")]
            learn_mutuals(&user, profile);
        }
        let elsewhere = |view: &ProfileView| {
            room.is_some() && view.room.is_some() && view.room.as_deref() != room
        };
        for view in self.loading_profiles(&user) {
            if elsewhere(view) {
                continue;
            }
            let refreshed = std::mem::take(&mut view.refreshing);
            let first = std::mem::take(&mut view.loading);
            // The note is only asked for once the profile came.
            if first && result.is_err() && view.note_load == NoteLoad::Loading {
                view.note_load = NoteLoad::Failed;
            }
            match &result {
                Ok(profile) => fill_profile(view, profile),
                Err(_) if view.kept || refreshed => {}
                Err(_) => {
                    view.note = Some("Discord didn't share the rest of this profile.".into());
                }
            }
            view.kept = false;
        }
        self.ask_open_tabs()
    }

    /// Fills in a profile on screen with the one kept from before, until
    /// Discord's comes.
    pub(super) fn show_kept_profile(&mut self, user: String, profile: Profile) -> Vec<Effect> {
        self.keep_own_profile(&user, &profile);
        self.keep_theme(&user, &profile);
        #[cfg(feature = "discord")]
        learn_mutuals(&user, &profile);
        // One asked for again already shows that one, or a newer.
        for view in self.loading_profiles(&user).filter(|view| view.loading) {
            fill_profile(view, &profile);
            view.kept = true;
        }
        self.ask_open_tabs()
    }

    /// Asks for the account's own profile, which its card draws from: the
    /// main one, outside any server.
    pub(super) fn load_own_profile(&self) -> Vec<Effect> {
        let Some(user) = self
            .state
            .discord_user
            .clone()
            .filter(|_| !self.state.preview)
        else {
            return vec![];
        };
        let room = crate::discord::room_id(crate::discord::DM_GUILD, "0");
        vec![Effect::Backend(Command::Discord(DiscordCommand::Profile {
            room,
            user,
            effect: self.state.cosmetics.effects,
            frame: self.state.cosmetics.frames,
        }))]
    }

    /// Keeps a profile that's the account's own for its card: the main one.
    /// A server's says when they joined it, and its banner, bio and theme
    /// win over the main profile's, so a card opened in a server is left out.
    fn keep_own_profile(&mut self, user: &str, profile: &Profile) {
        if self.state.discord_user.as_deref() == Some(user) && profile.joined.is_none() {
            self.state.account_profile = Some(Arc::new(profile.clone()));
        }
    }

    /// Keeps a fetched profile's theme for the person's call tile, or
    /// forgets one they took off.
    fn keep_theme(&mut self, user: &str, profile: &Profile) {
        self.keep_colours(user, profile.theme, profile.accent);
    }

    /// Keeps the colours of someone's profile for their call tile: its
    /// theme's two, or else its own one.
    pub(super) fn keep_colours(
        &mut self,
        user: &str,
        theme: Option<[u32; 2]>,
        accent: Option<u32>,
    ) {
        match theme {
            Some(theme) => {
                self.state.profile_themes.insert(user.to_owned(), theme);
            }
            None => {
                self.state.profile_themes.remove(user);
            }
        }
        match accent.filter(|_| theme.is_none()) {
            Some(accent) => {
                self.state.profile_accents.insert(user.to_owned(), accent);
            }
            None => {
                self.state.profile_accents.remove(user);
            }
        }
    }

    /// The people in a call, a server's or a DM's, whose profiles haven't been asked for
    /// yet: asked for now, for their tiles' colours, as Phoenix's tiles
    /// show them. Each is asked once in a call, and again as they change, at
    /// least [`REFRESH_GAP`] apart: a new avatar of this account's comes as
    /// an event for each of its servers.
    pub(super) fn ask_call_profiles(&mut self) -> Vec<Effect> {
        let Some(room) = self.state.voice.room.clone() else {
            self.state.call_profiles_asked.clear();
            return Vec::new();
        };
        // A Discord call. In a DM's their main profile is asked for, as its
        // card does, with no server's own.
        if crate::discord::parse_room(&room).is_none() {
            return Vec::new();
        }
        let asked = &mut self.state.call_profiles_asked;
        let users: Vec<String> = self
            .state
            .voice
            .participants
            .iter()
            .filter(|person| !person.person.is_empty())
            .filter(|person| match asked.get(&person.person) {
                Some((at, changed)) if !*changed || at.elapsed() < REFRESH_GAP => false,
                _ => {
                    asked.insert(person.person.clone(), (Instant::now(), false));
                    true
                }
            })
            .map(|person| person.person.clone())
            .collect();
        if users.is_empty() {
            return Vec::new();
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CallProfiles { room, users },
        ))]
    }

    /// A tab of the full profile opened: it asks Discord once for what it
    /// shows, and only for the full profile, never for a card.
    pub(super) fn open_profile_tab(&mut self, tab: ProfileTab) -> Vec<Effect> {
        let Some(view) = self
            .state
            .profile
            .as_mut()
            .filter(|view| view.large)
            .map(Arc::make_mut)
        else {
            return vec![];
        };
        match tab {
            ProfileTab::Board => view.board_open = true,
            ProfileTab::Activity => view.activity_open = true,
            ProfileTab::Wishlist => view.wishlist_open = true,
        }
        self.ask_open_tabs()
    }

    /// What the full profile's open tabs still want from Discord. A wishlist
    /// that failed is asked for again when the tab or the profile comes back.
    fn ask_open_tabs(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(view) = self
            .state
            .profile
            .as_mut()
            .filter(|view| view.large)
            .map(Arc::make_mut)
        else {
            return vec![];
        };
        let mut effects = vec![];
        let profile = &mut view.profile;
        if preview && view.wishlist_open && profile.wishlist == Wishlist::Unasked {
            profile.wishlist = Wishlist::Loaded(super::shop::preview_wishlist());
        }
        // Matrix IDs start with `@`; only Discord has these.
        if preview || profile.id.starts_with('@') {
            return effects;
        }
        if view.activity_open && !profile.recent_asked && !view.loading {
            profile.recent_asked = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ProfileRecent {
                    user: profile.id.clone(),
                },
            )));
        }
        if view.board_open && !profile.board_asked && names_games(&profile.widgets) {
            profile.board_asked = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ProfileBoard {
                    user: profile.id.clone(),
                    widgets: profile.widgets.clone(),
                },
            )));
        }
        if view.wishlist_open && matches!(profile.wishlist, Wishlist::Unasked | Wishlist::Failed) {
            match &profile.wishlist_place {
                Some(place) => {
                    let id = place.id.clone();
                    profile.wishlist = Wishlist::Loading;
                    effects.push(Effect::Backend(Command::Discord(
                        DiscordCommand::Wishlist { id },
                    )));
                }
                // The profile on its way may yet say where it is.
                None if view.loading => {}
                None => profile.wishlist = Wishlist::Loaded(Vec::new()),
            }
        }
        effects
    }

    /// A wishlist came, for the full profile if it's the one it asked for.
    pub(super) fn profile_wishlist_loaded(&mut self, id: &str, wishlist: &Wishlist) {
        if let Some(view) = self.state.profile.as_mut().map(Arc::make_mut)
            && view
                .profile
                .wishlist_place
                .as_ref()
                .is_some_and(|place| place.id == id)
            && view.profile.wishlist == Wishlist::Loading
        {
            view.profile.wishlist = wishlist.clone();
        }
    }

    pub(super) fn profile_recent_came(&mut self, user: &str, recent: Vec<chat::RecentActivity>) {
        if let Some(view) = self
            .state
            .profile
            .as_mut()
            .filter(|view| view.profile.id == user)
            .map(Arc::make_mut)
        {
            view.profile.recent = recent;
            view.profile.recent_came = true;
        }
    }

    pub(super) fn profile_board_named(&mut self, user: &str, widgets: Vec<ProfileWidget>) {
        self.state.profile_editor_changed();
        let editor = self
            .state
            .profile_editor
            .as_mut()
            .and_then(|editor| editor.profile.as_mut())
            .map(|profile| &mut profile.fallback);
        let view = self
            .state
            .profile
            .as_mut()
            .filter(|view| view.profile.id == user && view.profile.board_asked)
            .map(|view| &mut Arc::make_mut(view).profile);
        for profile in [view, editor]
            .into_iter()
            .flatten()
            .filter(|profile| profile.id == user && profile.board_asked)
        {
            profile.widgets.clone_from(&widgets);
            profile.board_named = true;
        }
    }

    /// Gives the profiles on screen of `user` the levels of their badges, which
    /// come after the rest.
    pub(super) fn show_badge_levels(&mut self, user: &str, badges: Vec<crate::chat::ProfileBadge>) {
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .filter_map(Option::as_mut)
            .filter(|view| view.profile.id == user && !view.loading)
            .map(Arc::make_mut)
        {
            view.profile.badges.clone_from(&badges);
        }
        if let Some(own) = self.own_card(user) {
            own.badges = badges;
        }
    }

    /// The profile this account's own card shows, when `user` is it.
    fn own_card(&mut self, user: &str) -> Option<&mut Profile> {
        let own = self.state.discord_user.as_deref() == Some(user);
        let card = self.state.account_profile.as_mut().filter(|_| own)?;
        Some(Arc::make_mut(card))
    }

    /// Puts the frame the shop described on the profiles of `user` on screen.
    pub(super) fn show_profile_frame(
        &mut self,
        user: &str,
        frame: &Arc<[crate::chat::ProfileFrameLayer]>,
    ) {
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .filter_map(Option::as_mut)
            .filter(|view| view.profile.id == user && !view.loading)
            .map(Arc::make_mut)
        {
            view.profile.frame = frame.clone();
        }
        if let Some(own) = self.own_card(user) {
            own.frame = frame.clone();
        }
    }

    /// Discord told this account's note on someone, or with none it didn't
    /// come: the profiles on screen show it, or offer to ask again.
    pub(super) fn note_came(&mut self, user: &str, note: Option<&str>) {
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.profile.id == user)
        {
            match note {
                Some(note) if view.note_load != NoteLoad::Came || view.profile.note != note => {
                    let view = Arc::make_mut(view);
                    view.note_load = NoteLoad::Came;
                    note.clone_into(&mut view.profile.note);
                }
                // One that came before stays.
                None if view.note_load == NoteLoad::Loading => {
                    Arc::make_mut(view).note_load = NoteLoad::Failed;
                }
                _ => {}
            }
        }
    }

    /// Asks again for this account's note on someone, once it didn't come.
    pub(super) fn load_note(&mut self, user: String) -> Vec<Effect> {
        let mut asks = false;
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.profile.id == user && view.note_load == NoteLoad::Failed)
            .map(Arc::make_mut)
        {
            view.note_load = NoteLoad::Loading;
            asks = true;
        }
        if !asks {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Note {
            user,
        }))]
    }

    /// Saves this account's note on a Discord user, which the profiles on
    /// screen show at once; Discord keeps no empty notes. Never over one
    /// Discord hasn't told yet, which it would erase unseen.
    pub(super) fn save_note(&mut self, user: String, note: String) -> Vec<Effect> {
        let known = [&self.state.profile, &self.state.panel_profile]
            .into_iter()
            .flatten()
            .any(|view| view.profile.id == user && view.note_load == NoteLoad::Came);
        if !known || self.state.discord_user.is_none() || user.starts_with('@') {
            return vec![];
        }
        let note = note.trim().to_owned();
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.profile.id == user && view.profile.note != note)
            .map(Arc::make_mut)
        {
            view.profile.note.clone_from(&note);
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::SetNote {
            user,
            note,
        }))]
    }

    /// The profiles on screen of `user` waiting for Discord's.
    fn loading_profiles(&mut self, user: &str) -> impl Iterator<Item = &mut ProfileView> {
        [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .filter_map(Option::as_mut)
            .filter(move |view| view.profile.id == user && (view.loading || view.refreshing))
            .map(Arc::make_mut)
    }
}

/// Whether a board has games or applications to name.
pub(super) fn names_games(widgets: &[ProfileWidget]) -> bool {
    widgets
        .iter()
        .any(|widget| !widget.games.is_empty() || widget.application.is_some())
}

/// Puts `profile` on screen in `view`. Presence and activities come from the
/// member list; the profile doesn't carry them.
impl Application {
    /// Mutual Group DMs: the Discord group DMs this account shares with
    /// `user`, by room id and name, as the DM list names them.
    pub fn mutual_groups(&self, user: &str) -> Vec<(String, String)> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_ref() {
            if snapshot.user_id.as_deref() == Some(user) {
                return Vec::new();
            }
            return snapshot
                .conversations
                .iter()
                .filter(|dm| dm.group && !dm.request)
                .filter(|dm| dm.recipients.iter().any(|known| known == user))
                .map(|dm| {
                    let room = discord::room_id(backcord_discord::ready::PRIVATE, &dm.id);
                    let name = self
                        .state
                        .rooms
                        .iter()
                        .find(|known| known.id == room)
                        .map_or_else(|| dm.name.clone(), |known| known.name.clone());
                    (room, name)
                })
                .collect();
        }
        let _ = user;
        Vec::new()
    }
}

fn fill_profile(view: &mut ProfileView, profile: &Profile) {
    let note = std::mem::take(&mut view.profile.note);
    // What a tab already asked for stays, as long as it's the same list.
    let same_place = view.profile.wishlist_place == profile.wishlist_place;
    // Nor does an answer from before this account moved its games undo that.
    let moved = std::mem::take(&mut view.board_moved);
    let same_board = moved || same_board(&view.profile, profile);
    let mut filled = Profile {
        note: if profile.note.is_empty() {
            note
        } else {
            profile.note.clone()
        },
        presence: profile.presence.or(view.profile.presence),
        activity: profile.activity.clone().or(view.profile.activity.take()),
        activities: match std::mem::take(&mut view.profile.activities) {
            // Nothing from the lists: what the answer was given.
            kept if kept.is_empty() => profile.activities.clone(),
            kept => kept,
        },
        ..profile.clone()
    };
    filled.recent = std::mem::take(&mut view.profile.recent);
    filled.recent_asked = view.profile.recent_asked;
    filled.recent_came = view.profile.recent_came;
    if same_place {
        filled.wishlist = std::mem::take(&mut view.profile.wishlist);
    }
    if same_board {
        keep_board(&mut filled, &mut view.profile);
    }
    // Their badges' levels come after the rest, and stay meanwhile.
    for badge in filled
        .badges
        .iter_mut()
        .filter(|badge| badge.level.is_none())
    {
        badge.level = view
            .profile
            .badges
            .iter()
            .find(|old| old.id == badge.id && old.icon == badge.icon)
            .and_then(|old| old.level.clone());
    }
    view.profile = filled;
}

/// Whether `new` has the board `old` already asked Discord to name.
pub(super) fn same_board(old: &Profile, new: &Profile) -> bool {
    // Their names aside, which come after: a game's, and an application's,
    // which becomes its widget's title.
    fn same(old: &ProfileWidget, new: &ProfileWidget) -> bool {
        old.application == new.application
            && (old.application.is_some() || old.title == new.title)
            && old.games.len() == new.games.len()
            && old.games.iter().zip(&new.games).all(|(old, new)| {
                old.id == new.id && old.comment == new.comment && old.tags == new.tags
            })
    }
    old.board_asked
        && old.widgets.len() == new.widgets.len()
        && old
            .widgets
            .iter()
            .zip(&new.widgets)
            .all(|(old, new)| same(old, new))
}

/// Moves the board `old` asked to name, and its names, to `new`.
pub(super) fn keep_board(new: &mut Profile, old: &mut Profile) {
    new.widgets = std::mem::take(&mut old.widgets);
    new.board_asked = old.board_asked;
    new.board_named = old.board_named;
}

/// What a one-to-one DM knows of its other person's profile.
pub(super) fn dm_profile(room: &ChatRoom, person: String) -> Profile {
    Profile {
        name: room.name.clone(),
        // A Discord username comes with the profile.
        handle: if room.network == Network::Discord {
            String::new()
        } else {
            person.clone()
        },
        avatar: room.avatar.clone(),
        decoration: room.decoration.clone(),
        style: room.style.clone(),
        presence: room.presence,
        activity: room.activity.clone(),
        activities: room.activities.clone(),
        id: person,
        ..Default::default()
    }
}

/// Discord's Quest badge ("Completed a Quest") and Orbs badge, by their
/// ids, which Questify may hide.
const QUEST_BADGES: [&str; 2] = ["quest_completed", "orb_profile_badge"];

impl AppState {
    /// The badges `profile` shows: its own, but on this account's own
    /// Discord profile those Badge Spoofer chose, as
    /// [`crate::badge_spoofer::shown`] puts them together.
    pub fn shown_badges<'a>(
        &self,
        profile: &'a Profile,
    ) -> std::borrow::Cow<'a, [crate::chat::ProfileBadge]> {
        use crate::badge_spoofer;
        let shown = if self.badge_spoofer.on
            && badge_spoofer::is_own(profile, self.discord_user.as_deref())
        {
            std::borrow::Cow::Owned(badge_spoofer::shown(&profile.badges, &self.badge_spoofer))
        } else {
            std::borrow::Cow::Borrowed(&profile.badges[..])
        };
        // Questify: the Quest badge ("Completed a Quest") hidden.
        let hide_quest = self
            .quests
            .questify
            .as_ref()
            .is_some_and(|questify| questify.off || questify.hide_badge);
        if hide_quest
            && shown
                .iter()
                .any(|badge| QUEST_BADGES.contains(&badge.id.as_str()))
        {
            return std::borrow::Cow::Owned(
                shown
                    .iter()
                    .filter(|badge| !QUEST_BADGES.contains(&badge.id.as_str()))
                    .cloned()
                    .collect(),
            );
        }
        shown
    }
}

/// Mutual Scanner: what a profile opened says this account shares with
/// them, while it's on.
#[cfg(feature = "discord")]
fn learn_mutuals(user: &str, profile: &Profile) {
    if !crate::mutual_scanner::on() {
        return;
    }
    crate::mutual_scanner::learn(
        user,
        profile
            .servers
            .iter()
            .map(|server| {
                let id = discord::parse_server(&server.id).unwrap_or(&server.id);
                (id.to_owned(), server.name.clone())
            })
            .collect(),
        profile
            .friends
            .iter()
            .map(|friend| (friend.id.clone(), friend.name.clone()))
            .collect(),
    );
}
