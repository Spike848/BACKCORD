//! Profiles, this account's and others': badges, frames, effects, server tags,
//! widgets and notes.

use super::*;

/// A profile fetched lately, for a user in a server.
pub(super) struct Kept {
    user: String,
    guild: String,
    at: Instant,
    /// Whether [`Discord::badge_levels`] asked for its badges' levels.
    levels_asked: bool,
    /// How they showed when it was fetched: once USER_UPDATE,
    /// GUILD_MEMBER_UPDATE, a presence or a message changes any of it, it's
    /// fetched again, with the rest of what they changed in their profile.
    member: Face,
    /// Whether [`Discord::changed_profiles`] told of it no longer being so.
    told: bool,
    profile: Profile,
}

/// How a user shows, as the gateway keeps it up to date: their server
/// nickname, avatar, display name, server tag, decoration, nameplate and
/// name style. Their bio, banner and theme come with no event, so only a
/// profile's age tells of those; this account's own do, as `own_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Face {
    nick: Option<String>,
    avatar: String,
    name: Option<String>,
    decoration: Option<u64>,
    plate: Option<crate::collectibles::Plate>,
    style: Option<crate::collectibles::Style>,
    tag: Option<crate::message::Tag>,
    own_changes: u64,
}

impl Face {
    fn of(names: &Names, guild: &str, user: &str, own: bool) -> Self {
        let place = server(guild);
        Self {
            nick: names.nickname(guild, user).map(str::to_owned),
            avatar: names.avatar(place, user),
            name: names.user_name(user).map(str::to_owned),
            decoration: names.decoration_sku(place, user),
            plate: names.plate(place, user),
            style: names.style(place, user),
            tag: names.server_tag(user).cloned(),
            own_changes: if own { names.own_changes() } else { 0 },
        }
    }
}

/// A server's profile fetched lately for a server tag's card, or none for one
/// Discord keeps private.
pub(super) struct KeptServer {
    guild: String,
    at: Instant,
    profile: Option<guild::Profile>,
}
/// A profile opened again after this long is fetched again, the kept one
/// showing meanwhile; Discord limits how often.
const PROFILE_AGE: Duration = Duration::from_secs(60);
const PROFILES: usize = 32;
/// A server tag's card asks again after this long, as Discord's client does.
const TAG_SERVER_AGE: Duration = Duration::from_secs(60);
/// Discord's code for a server's profile it shows only to its members.
const MISSING_ACCESS: u64 = 50001;

/// How many users' notes are kept before they're read afresh.
const NOTES: usize = 256;

pub(super) type Notes = Arc<Mutex<HashMap<String, String>>>;

/// Profile frames' layers by SKU, as [`Discord::kept_frame`] gives them.
pub(super) type Frames = Arc<Mutex<HashMap<String, Option<Arc<[profile::FrameLayer]>>>>>;

/// Keeps a note this account has on `user`.
pub(super) fn keep_note(notes: &Notes, user: &str, note: &str) {
    let mut notes = notes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if notes.len() >= NOTES && !notes.contains_key(user) {
        notes.clear();
    }
    notes.insert(user.to_owned(), note.to_owned());
}

impl Discord {
    /// A user's profile, in a server or with [`PRIVATE`] outside any. One
    /// fetched in the last minute is given again. Otherwise `kept` gets
    /// the one fetched last, if there's one, even before BACKCORD started,
    /// to show while Discord answers.
    pub async fn profile(
        &self,
        guild: &str,
        user: &str,
        kept: impl FnOnce(Profile),
    ) -> Result<Profile> {
        let same = |kept: &&Kept| kept.user == user && kept.guild == guild;
        let member = self.member_face(guild, user);
        let earlier = {
            let profiles = self.lock_profiles();
            let earlier = profiles.iter().find(same);
            if let Some(fresh) =
                earlier.filter(|fresh| fresh.at.elapsed() < PROFILE_AGE && fresh.member == member)
            {
                return Ok(fresh.profile.clone());
            }
            earlier.map(|earlier| earlier.profile.clone())
        };
        let earlier = match earlier {
            Some(earlier) => Some(earlier),
            None => {
                let (guild, user) = (guild.to_owned(), user.to_owned());
                tokio::task::spawn_blocking(move || cache::profile(&guild, &user))
                    .await
                    .ok()
                    .flatten()
            }
        };
        if let Some(earlier) = earlier {
            kept(earlier);
        }
        let value = self.api.profile(user, server(guild)).await?;
        self.keep_profile(guild, user, &value, member.own_changes)
    }

    /// Learns what a profile Discord sent says of names and roles, and keeps
    /// it, in memory and on disk, as [`Self::profile`] gives it again.
    /// `own_changes` is [`Names::own_changes`] as it was asked for: this
    /// account changed since makes the answer out of date already.
    fn keep_profile(
        &self,
        guild: &str,
        user: &str,
        value: &Value,
        own_changes: u64,
    ) -> Result<Profile> {
        let same = |kept: &&Kept| kept.user == user && kept.guild == guild;
        let learned = {
            let mut names = self.write_names();
            let before = names.version();
            names.learn_user(&value["user"]);
            // The profile carries the member's roles, which messages colour
            // names by: messages fetched over HTTP left them unknown.
            if let Some(guild) = server(guild)
                && let Value::Object(member) = &value["guild_member"]
            {
                let mut member = member.clone();
                member.insert("user_id".into(), user.into());
                names.learn_member(guild, &Value::Object(member));
            }
            names.version() != before
        };
        if learned {
            let _ = self.live.send(Live::Names);
        }
        let profile = profile::parse(value, server(guild))
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        {
            let mut profiles = self.lock_profiles();
            profiles.retain(|old| !same(&old));
            profiles.push(Kept {
                user: user.to_owned(),
                guild: guild.to_owned(),
                at: Instant::now(),
                member: {
                    let mut member = self.member_face(guild, user);
                    // 0 for anyone else, and before any change.
                    member.own_changes = member.own_changes.min(own_changes);
                    member
                },
                told: false,
                levels_asked: false,
                profile: profile.clone(),
            });
            if profiles.len() > PROFILES {
                profiles.remove(0);
            }
        }
        let (guild, user, saving) = (guild.to_owned(), user.to_owned(), profile.clone());
        tokio::task::spawn_blocking(move || cache::save_profile(&guild, &user, &saving));
        Ok(profile)
    }

    /// Adds the levels of a profile's badges, the details its tooltips show,
    /// to `badges` and to the copy kept of the profile. They come from a request
    /// of their own, which Discord answers more slowly than the profile, so the
    /// card doesn't wait for it: this runs once it is on screen. It asks once
    /// for each kept profile, which then has the levels. Whether any badge has
    /// a level now.
    pub async fn badge_levels(&self, guild: &str, user: &str, badges: &mut [Badge]) -> bool {
        if !badges
            .iter()
            .any(|badge| badge.level_icon.is_some() || badge.link.is_some())
        {
            return false;
        }
        let same = |kept: &&mut Kept| kept.user == user && kept.guild == guild;
        if let Some(kept) = self.lock_profiles().iter_mut().find(same) {
            if kept.levels_asked {
                return false;
            }
            kept.levels_asked = true;
        }
        match self.api.badges(user).await {
            Ok(levels) => profile::with_levels(badges, &levels),
            Err(error) => {
                tracing::debug!(%error, user, "could not fetch badge levels");
                return false;
            }
        }
        if !badges.iter().any(|badge| badge.level.is_some()) {
            return false;
        }
        let saving = self.lock_profiles().iter_mut().find(same).map(|kept| {
            kept.profile.badges = badges.to_vec();
            kept.profile.clone()
        });
        if let Some(saving) = saving {
            let (guild, user) = (guild.to_owned(), user.to_owned());
            tokio::task::spawn_blocking(move || cache::save_profile(&guild, &user, &saving));
        }
        true
    }

    /// What Names knows of how a user shows in a server, or outside any:
    /// a kept profile no longer like it is fetched again.
    fn member_face(&self, guild: &str, user: &str) -> Face {
        let own = self.snapshots.borrow().user_id.as_deref() == Some(user);
        Face::of(&self.read_names(), guild, user, own)
    }

    /// Whose kept profiles, of those fetched lately, no longer show them as
    /// Names does now, each told once, and this account whenever it changed:
    /// their open profiles are asked for again. Cheap while Names learned
    /// nothing since it was last asked.
    pub fn changed_profiles(&self) -> Vec<String> {
        use std::sync::atomic::Ordering;
        let version = self.read_names().version();
        if self.profiles_version.swap(version, Ordering::Relaxed) == version {
            return Vec::new();
        }
        let me = self.snapshots.borrow().user_id.clone();
        let mut profiles = self.lock_profiles();
        let names = self.read_names();
        let mut changed = Vec::new();
        let own_changes = names.own_changes();
        if self.own_changes_told.swap(own_changes, Ordering::Relaxed) != own_changes {
            changed.extend(me.clone());
        }
        for kept in profiles.iter_mut().filter(|kept| !kept.told) {
            let own = me.as_deref() == Some(kept.user.as_str());
            if Face::of(&names, &kept.guild, &kept.user, own) != kept.member {
                kept.told = true;
                if !changed.contains(&kept.user) {
                    changed.push(kept.user.clone());
                }
            }
        }
        changed
    }

    /// This account's own profile, for its editor, fetched afresh: in
    /// `guild`, or its main one.
    pub async fn own_profile(&self, guild: Option<&str>) -> Result<profile::OwnProfile> {
        Ok(self.own_profile_and_card(guild).await?.0)
    }

    /// [`Self::own_profile`], and for the main profile also the profile the
    /// account's card shows, from the same answer, kept as [`Self::profile`]
    /// keeps it: after a save, the card shows what was saved without asking
    /// Discord a second time.
    pub async fn own_profile_and_card(
        &self,
        guild: Option<&str>,
    ) -> Result<(profile::OwnProfile, Option<Profile>)> {
        let me = self.snapshots.borrow().user_id.clone();
        let me = me.ok_or_else(|| anyhow!("Discord hasn't said who this account is yet"))?;
        let own_changes = self.read_names().own_changes();
        let value = self.api.profile(&me, guild).await?;
        let own = match guild {
            Some(guild) => profile::parse_server(&value, guild),
            None => profile::parse_main(&value),
        }
        .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        let card = match guild {
            Some(_) => None,
            None => self.keep_profile(PRIVATE, &me, &value, own_changes).ok(),
        };
        Ok((own, card))
    }

    /// Changes this account's profile in a server as Discord's client
    /// does: `member`'s fields, its nickname and avatar, go to its member
    /// object, then `profile`'s, its banner, bio and pronouns, to its
    /// server profile, each only when it has any. GUILD_MEMBER_UPDATE
    /// brings the member's change back; the rest has no gateway event.
    pub async fn save_server_profile(
        &self,
        guild: &str,
        member: &Value,
        profile: &Value,
    ) -> Result<()> {
        // As for the main profile, what went through is kept no longer.
        let saved = async {
            if some(member) {
                if let Some(nick) = member.get("nick") {
                    keep_nick::expect(guild, nick.as_str());
                }
                if let Err(error) = self.api.modify_member_me(guild, member).await {
                    keep_nick::forget(guild);
                    return Err(error);
                }
            }
            if some(profile) {
                self.api.modify_guild_profile(guild, profile).await?;
            }
            Ok(())
        }
        .await;
        self.forget_own_profile(Some(guild));
        saved
    }

    /// A server's profile, for its settings' Server Profile page.
    pub async fn guild_profile(&self, guild: &str) -> Result<server_settings::ServerProfile> {
        let profile = self.api.server_profile(guild).await?;
        Ok(server_settings::parse_profile(guild, &profile))
    }

    /// What a server tag's card shows of the server it's from, from the
    /// server's profile, which Discord shows to its members and to anyone for
    /// a server it lists publicly; none for a server it keeps private. An
    /// answer, or that refusal, from the last minute is given again rather
    /// than asked for, as Discord's client does; a failure is not kept.
    pub async fn tag_server(&self, guild: &str) -> Result<Option<guild::Profile>> {
        let kept = {
            let servers = self.lock_tag_servers();
            servers
                .iter()
                .find(|kept| kept.guild == guild && kept.at.elapsed() < TAG_SERVER_AGE)
                .map(|kept| kept.profile.clone())
        };
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let profile = match self.api.server_profile(guild).await {
            Ok(answer) => Some(
                guild::Profile::of(guild, &answer)
                    .ok_or_else(|| anyhow!("could not understand Discord's answer"))?,
            ),
            // Missing Access: the server shows its profile only to its
            // members, as Discord's client says on the card.
            Err(error) if api::code(&error) == Some(MISSING_ACCESS) => None,
            Err(error) => return Err(error),
        };
        let mut servers = self.lock_tag_servers();
        servers.retain(|kept| kept.guild != guild);
        servers.push(KeptServer {
            guild: guild.to_owned(),
            at: Instant::now(),
            profile: profile.clone(),
        });
        if servers.len() > PROFILES {
            servers.remove(0);
        }
        Ok(profile)
    }

    /// Changes a server's profile with `body`'s fields, as Server Profile's
    /// Save Changes does, giving it as it now stands; GUILD_UPDATE follows.
    pub async fn save_guild_profile(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::ServerProfile> {
        let _changing = self.kept_settings.changing(guild);
        let profile = self.api.modify_server_profile(guild, body).await?;
        Ok(server_settings::parse_profile(guild, &profile))
    }

    /// A server's tag, for its settings' Server Tag page, from its profile.
    pub async fn guild_tag(&self, guild: &str) -> Result<server_settings::ServerTag> {
        let profile = self.api.server_profile(guild).await?;
        Ok(server_settings::parse_tag(guild, &profile))
    }

    /// Changes a server's tag with `body`'s fields, as Server Tag's Save
    /// Changes does, giving it as it now stands.
    pub async fn save_guild_tag(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::ServerTag> {
        let _changing = self.kept_settings.changing(guild);
        let profile = self.api.modify_server_profile(guild, body).await?;
        Ok(server_settings::parse_tag(guild, &profile))
    }

    /// Changes this account's main profile as Discord's client does:
    /// `user`'s fields, its display name, avatar and name style, go to the
    /// user, then `profile`'s, its bio, pronouns, banner, colour and theme,
    /// to its profile, each only when it has any, then the server whose tag
    /// it wears, when that changed, to its own endpoint. USER_UPDATE follows.
    /// The kept profiles go even when a request fails, as those before it
    /// changed what Discord has.
    pub async fn save_main_profile(
        &self,
        user: &Value,
        profile: &Value,
        server_tag: Option<Option<&str>>,
    ) -> Result<()> {
        let saved = async {
            if some(user) {
                self.api.modify_me(user).await?;
            }
            if some(profile) {
                self.api.modify_profile_me(profile).await?;
            }
            if let Some(server) = server_tag {
                self.api.set_server_tag(server).await?;
            }
            Ok(())
        }
        .await;
        self.forget_own_profile(None);
        saved
    }

    /// Drops this account's kept profiles, so they're fetched afresh: in
    /// `guild`, or everywhere once the main profile changed.
    pub(super) fn forget_own_profile(&self, guild: Option<&str>) {
        let me = self.snapshots.borrow().user_id.clone();
        self.lock_profiles().retain(|kept| {
            Some(&kept.user) != me.as_ref() || guild.is_some_and(|guild| kept.guild != guild)
        });
    }

    /// The layers of the profile frame sold as `sku`, if they were asked
    /// for already: `Some(None)` for a SKU that isn't a frame.
    pub fn kept_frame(&self, sku: &str) -> Option<Option<Arc<[profile::FrameLayer]>>> {
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(sku)
            .cloned()
    }

    /// The layers of the profile frame sold as `sku`, from the shop's
    /// `GET /collectibles-products/{sku}`, asked for once and kept. None for
    /// a SKU that isn't one.
    pub async fn profile_frame(&self, sku: &str) -> Result<Option<Arc<[profile::FrameLayer]>>> {
        if let Some(kept) = self.kept_frame(sku) {
            return Ok(kept);
        }
        let product = self.api.collectibles_product(sku).await?;
        let frame = profile::frame(&product).map(Arc::from);
        if frame.is_none() {
            tracing::info!(sku, "the shop has no profile frame with this SKU");
        }
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(sku.to_owned(), frame.clone());
        self.keep_frames().await;
        Ok(frame)
    }

    /// Reads the profile frames kept on disk, so the cards show theirs at
    /// once, and asks the shop's catalog for every frame and profile effect
    /// it sells once what is kept is a day old, keeping what came for the
    /// next start: the effects in a file of their own, read one at a time
    /// by [`Self::profile_effect`].
    pub async fn load_profile_frames(&self) {
        use std::sync::atomic::Ordering;
        let kept = tokio::task::spawn_blocking(cache::profile_frames)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        self.frames_fetched.store(kept.fetched, Ordering::Relaxed);
        {
            let mut frames = self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (sku, layers) in kept.frames {
                frames.entry(sku).or_insert_with(|| layers.map(Arc::from));
            }
        }
        let effects_kept = tokio::task::spawn_blocking(cache::profile_effects_kept)
            .await
            .unwrap_or(false);
        if cache::profile_frames_are_fresh(kept.fetched) && effects_kept {
            return;
        }
        tokio::time::sleep(frames_wait(kept.fetched, effects_kept)).await;
        let answer = match self.api.collectibles_categories().await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::warn!(%error, "could not fetch the shop's profile frames");
                return;
            }
        };
        let found = match profile::shop_collectibles(&answer) {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "could not read the shop's profile frames");
                return;
            }
        };
        drop(answer);
        tracing::info!(
            frames = found.frames.len(),
            effects = found.effects.len(),
            "fetched the shop's profile frames and effects"
        );
        // A catalog without frames was read wrong, or came short: the next
        // start asks again.
        if found.frames.is_empty() {
            return;
        }
        let effects = found.effects;
        if !effects.is_empty() {
            let _ =
                tokio::task::spawn_blocking(move || cache::keep_profile_effects(&effects)).await;
        }
        {
            let mut frames = self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (sku, layers) in found.frames {
                frames.insert(sku, Some(Arc::from(layers)));
            }
        }
        self.frames_fetched
            .store(cache::now_millis(), Ordering::Relaxed);
        self.keep_frames().await;
    }

    /// Whether the profile frames were asked for this session, as they are at
    /// the start while Show profile frames is on.
    pub fn frames_loaded(&self) -> bool {
        self.frames_fetched
            .load(std::sync::atomic::Ordering::Relaxed)
            != u64::MAX
    }

    /// Writes the profile frames known to disk, once those kept there were
    /// read.
    async fn keep_frames(&self) {
        let fetched = self
            .frames_fetched
            .load(std::sync::atomic::Ordering::Relaxed);
        if fetched == u64::MAX {
            return;
        }
        let kept = cache::KeptFrames {
            fetched,
            frames: self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .map(|(sku, layers)| (sku.clone(), layers.as_deref().map(<[_]>::to_vec)))
                .collect(),
        };
        let _ = tokio::task::spawn_blocking(move || cache::keep_profile_frames(&kept)).await;
    }

    /// The profile effect sold as `sku`: its layers, from the shop's catalog
    /// kept on disk, else from the shop's product, kept for the next few
    /// cards. None for a SKU that isn't one.
    pub async fn profile_effect(&self, sku: &str) -> Result<Option<Arc<profile_effect::Effect>>> {
        let lock = || {
            self.effects
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        };
        if let Some(kept) = lock().iter().find(|effect| effect.sku == sku) {
            return Ok(Some(kept.clone()));
        }
        let pick = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos() as usize);
        let asked = sku.to_owned();
        let kept = tokio::task::spawn_blocking(move || cache::profile_effect(&asked))
            .await
            .ok()
            .flatten();
        let effect = match kept {
            Some(kept) => kept.effect(sku, pick),
            None => {
                let asked = Instant::now();
                let product = self.api.collectibles_product(sku).await?;
                let Some(effect) = profile_effect::parse(sku, &product, pick) else {
                    tracing::info!(sku, "the shop has no profile effect with this SKU");
                    return Ok(None);
                };
                tracing::info!(
                    sku,
                    layers = effect.layers.len(),
                    ms = asked.elapsed().as_millis() as u64,
                    "fetched a profile effect"
                );
                effect
            }
        };
        let effect = Arc::new(effect);
        let mut kept = lock();
        kept.retain(|old| old.sku != sku);
        kept.push(effect.clone());
        if kept.len() > EFFECTS {
            kept.remove(0);
        }
        Ok(Some(effect))
    }

    pub(super) fn lock_feed_place(&self) -> std::sync::MutexGuard<'_, FeedPlace> {
        self.feed_place
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_profiles(&self) -> std::sync::MutexGuard<'_, Vec<Kept>> {
        self.profiles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_tag_servers(&self) -> std::sync::MutexGuard<'_, Vec<KeptServer>> {
        self.tag_servers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What someone did lately, for their full profile's Activity tab.
    pub async fn recent_activity(&self, user: &str) -> Result<Vec<profile::RecentEntry>> {
        Ok(profile::recent_entries(&self.api.outbox(user).await?))
    }

    /// Names a board's games and applications. What Discord doesn't say
    /// stays as it is, and the board shows without it.
    pub async fn name_widgets(&self, widgets: &mut [crate::widgets::Widget]) {
        let mut games: Vec<&str> = widgets
            .iter()
            .flat_map(|widget| &widget.games)
            .map(|game| game.id.as_str())
            .collect();
        games.sort_unstable();
        games.dedup();
        let mut known = Vec::new();
        for ids in games.chunks(crate::widgets::GAMES_AT_ONCE) {
            match self.api.games(ids).await {
                Ok(answer) => known.extend(crate::widgets::parse_games(&answer)),
                Err(error) => tracing::debug!(%error, "could not get a board's games"),
            }
        }
        crate::widgets::name_games(widgets, &known);
        let applications: Vec<String> = widgets
            .iter()
            .filter_map(|widget| widget.application.clone())
            .collect();
        if applications.is_empty() {
            return;
        }
        let ids: Vec<&str> = applications.iter().map(String::as_str).collect();
        match self.api.public_applications(&ids).await {
            Ok(answer) => crate::widgets::name_applications(widgets, &answer),
            Err(error) => tracing::debug!(%error, "could not get a board's applications"),
        }
    }

    /// The collectibles the shop sells now, for the profile editor's choices,
    /// after `owned` has taken those this account owns: a small answer, which
    /// doesn't wait for the shop's catalog. Without what's owned the catalog
    /// isn't waited for either.
    pub async fn wardrobe(
        &self,
        owned: impl FnOnce(Vec<crate::wardrobe::Item>),
    ) -> Result<Vec<crate::wardrobe::Item>> {
        let mine = async {
            let answer = self.api.collectibles_purchases().await?;
            owned(crate::wardrobe::owned(&answer));
            anyhow::Ok(())
        };
        let shop = async { anyhow::Ok(self.wardrobe_shop().await) };
        let ((), shop) = tokio::try_join!(mine, shop)?;
        Ok(shop)
    }

    /// The collectibles the shop sells now; none when it doesn't answer.
    async fn wardrobe_shop(&self) -> Vec<crate::wardrobe::Item> {
        let shop = self.api.collectibles_categories().await;
        match shop.map(|answer| serde_json::from_slice::<Value>(&answer)) {
            Ok(Ok(answer)) => crate::wardrobe::shop(&answer, now_ms()),
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not read the shop's collectibles");
                Vec::new()
            }
            Err(error) => {
                tracing::warn!(%error, "could not fetch the shop's collectibles");
                Vec::new()
            }
        }
    }

    /// This account's badges, every one Discord has, those owned in the
    /// order the profile shows them.
    pub async fn own_badges(&self) -> Result<Vec<crate::badges::Badge>> {
        crate::badges::parse(&self.api.my_badges().await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Someone's badges as Discord's badge directory shows them: those they
    /// own, each with when it was unlocked and its tiers.
    pub async fn badges_of(&self, user: &str) -> Result<Vec<crate::badges::Badge>> {
        let badges = crate::badges::parse(&self.api.badges(user).await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        Ok(badges.into_iter().filter(|badge| badge.owned).collect())
    }

    /// Shows this account's badges in `order`, with `hidden` hidden.
    pub async fn arrange_badges(&self, order: &[u32], hidden: &[u32]) -> Result<()> {
        self.api
            .badge_settings(&crate::badges::settings(order, hidden))
            .await?;
        // Every card of this account shows the badges afresh.
        self.forget_own_profile(None);
        Ok(())
    }

    /// Wears the collectible `sku` of `kind`, or with none takes that kind
    /// off, as Discord's profile editor saves it: a decoration and a
    /// nameplate on the user, `PATCH /users/@me`, an effect and a frame on
    /// the profile, `PATCH /users/@me/profile`; refused there, the other.
    /// USER_UPDATE brings a decoration and nameplate everywhere; this
    /// account's kept profiles go, so each card shows what it now wears.
    pub async fn wear(&self, kind: crate::wardrobe::Kind, sku: Option<&str>) -> Result<()> {
        let body = kind.wear(sku);
        let worn = if kind.on_user() {
            match self.api.modify_me(&body).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::info!(%error, ?kind, "the user wouldn't wear it; trying the profile");
                    self.api.modify_profile_me(&body).await.map(drop)
                }
            }
        } else {
            match self.api.modify_profile_me(&body).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::info!(%error, ?kind, "the profile wouldn't wear it; trying the user");
                    self.api.modify_me(&body).await.map(drop)
                }
            }
        };
        self.forget_own_profile(None);
        worn
    }

    /// The items on a wishlist, by the id a profile gave, as Discord's client
    /// fetches them for either its own account or someone else.
    pub async fn wishlist(&self, id: &str) -> Result<Vec<crate::wishlist::Item>> {
        crate::wishlist::parse(&self.api.wishlist(id).await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// This account's note on someone; empty when it has none. Discord is
    /// asked once for each user, as its client does.
    pub async fn note(&self, user: &str) -> Result<String> {
        let kept = self
            .notes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(user)
            .cloned();
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let note = self.api.note(user).await?;
        keep_note(&self.notes, user, &note);
        Ok(note)
    }

    /// Sets this account's note on someone; empty removes it.
    pub async fn set_note(&self, user: &str, note: &str) -> Result<()> {
        self.api.set_note(user, note).await?;
        keep_note(&self.notes, user, note);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The day's catalog came down as the first channel loaded.
    #[test]
    fn kept_frames_let_the_first_channel_load_before_the_catalog() {
        assert!(frames_wait(1, true) >= Duration::from_secs(5));
        assert_eq!(frames_wait(0, true), Duration::ZERO, "none to show");
        assert_eq!(frames_wait(1, false), Duration::ZERO, "no effects kept");
    }

    /// A new server tag makes a kept profile out of date, as a new avatar
    /// does; and so does any change of this account's own, whose banner and
    /// bio Names doesn't hold.
    #[test]
    fn a_new_tag_or_an_own_change_makes_a_kept_profile_old() {
        let user = |tag: Value| serde_json::json!({"id": "7", "username": "ann", "avatar": null, "primary_guild": tag});
        let mut names = Names::default();
        names.learn_user(&user(Value::Null));
        let before = Face::of(&names, PRIVATE, "7", false);
        names.learn_user(&user(serde_json::json!({
            "identity_guild_id": "9", "identity_enabled": true, "tag": "CREW", "badge": "b",
        })));
        let tagged = Face::of(&names, PRIVATE, "7", false);
        assert_ne!(before, tagged);

        let own = Face::of(&names, PRIVATE, "7", true);
        let version = names.version();
        names.own_changed();
        assert_ne!(names.version(), version);
        assert_ne!(Face::of(&names, PRIVATE, "7", true), own);
        assert_eq!(Face::of(&names, PRIVATE, "7", false), tagged, "others stay");
    }
}
