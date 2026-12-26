//! Friends, who people are and what they're up to.

use super::*;

/// Someone a search for people found: a friend, someone known already, or
/// a member of a server in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPerson {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub avatar: String,
    pub friend: bool,
    /// A server they share with this account, by name, where the search
    /// found them.
    pub server: Option<String>,
    /// The server tag they wear beside their name.
    pub tag: Option<crate::message::Tag>,
}

/// Discord allows starting 10 new DMs with people in 10 minutes, and treats
/// many more as spam; BACKCORD keeps a margin.
pub(super) const NEW_DMS: usize = 8;
pub(super) const NEW_DM_SPAN: Duration = Duration::from_secs(10 * 60);

impl Discord {
    /// Accepts a message request, or ignores it. The DM list changes when
    /// Discord confirms it.
    pub async fn answer_request(&self, channel: &str, accept: bool) -> Result<()> {
        if accept {
            self.api.accept_request(channel).await
        } else {
            self.api.ignore_request(channel).await
        }
    }

    /// Sends a friend request to whoever has this username.
    pub async fn add_friend_by_username(&self, username: &str) -> Result<()> {
        self.api.add_friend_by_username(username).await
    }

    /// Sends someone a friend request from their profile, or accepts theirs.
    /// The lists change when Discord confirms it.
    pub async fn befriend(&self, user: &str) -> Result<()> {
        let incoming = self
            .snapshots
            .borrow()
            .friend_requests
            .iter()
            .any(|request| request.user_id == user && request.incoming);
        // Discord's client accepts from its friends list and sends from a profile.
        if incoming {
            self.api.accept_friend(user, "Friends").await
        } else {
            self.api.add_friend(user, "User Profile").await
        }
    }

    /// Ignores a friend request to this account, or cancels one it sent.
    pub async fn remove_friend_request(&self, user: &str) -> Result<()> {
        self.api.remove_relationship(user, "Friends").await
    }

    /// Ends a friendship. The lists change when Discord confirms it.
    /// `location` is where in Discord's client it happens, such as
    /// "ContextMenu".
    pub async fn unfriend(&self, user: &str, location: &str) -> Result<()> {
        self.api.remove_relationship(user, location).await
    }

    /// Blocks someone, or unblocks them, from `location` in Discord's client.
    pub async fn block(&self, user: &str, block: bool, location: &str) -> Result<()> {
        if block {
            self.api.block(user, location).await
        } else {
            self.api.remove_relationship(user, location).await
        }
    }

    /// Ignores someone, or stops ignoring them.
    pub async fn ignore(&self, user: &str, ignore: bool) -> Result<()> {
        self.api.ignore(user, ignore).await
    }

    /// Sets the nickname this account gives a friend; empty clears it.
    pub async fn set_friend_nickname(&self, user: &str, nickname: &str) -> Result<()> {
        self.api.set_friend_nickname(user, nickname).await
    }

    /// Closes a DM; the DM list changes when Discord confirms it.
    pub async fn close_dm(&self, channel: &str) -> Result<()> {
        self.api.close_dm(channel).await
    }

    /// The Activity panel's feed, asked from where the last answer left off.
    pub async fn activity_feed(&self) -> Result<activity_feed::Feed> {
        let token = self.lock_feed_place().token.clone();
        let value = self.api.activity_feed(token.as_deref()).await?;
        let feed = activity_feed::parse(&value);
        *self.lock_feed_place() = FeedPlace {
            token: feed.refresh_token.clone(),
            stale_after_ms: feed.stale_after_ms,
        };
        Ok(feed)
    }

    /// How long to wait before asking again once Discord says the feed went
    /// stale: as it says then, else as the feed said.
    pub fn activity_feed_stale_wait(&self, refresh_after_ms: Option<u64>) -> Duration {
        Duration::from_millis(
            refresh_after_ms
                .or(self.lock_feed_place().stale_after_ms)
                .unwrap_or(0),
        )
    }

    /// Who of `users` a channel's Activity panel may show, with the name and
    /// picture it shows them by: those in its server who can see it, as
    /// Discord's client filters its feed. None for a server that doesn't
    /// show the panel.
    /// Where someone's Rich Presence button `at` leads: a web address only.
    pub async fn activity_button(
        &self,
        user: &str,
        session: &str,
        application: &str,
        at: usize,
    ) -> Result<Option<String>> {
        let url = self
            .api
            .activity_button(user, session, application, at)
            .await?;
        Ok(url.filter(|url| url.starts_with("https://") || url.starts_with("http://")))
    }

    /// Joins the game `user` invited this account to in `channel`'s
    /// `message`, as Discord's client does: the session showing their
    /// game, as their presence says, gives the invite's join secret (Get
    /// Activity Secret), which goes over RPC to this computer's game,
    /// subscribed to ACTIVITY_JOIN.
    pub async fn join_game(
        &self,
        user: &str,
        channel: &str,
        message: &str,
        application: &str,
    ) -> Result<GameJoin> {
        let session = crate::sightings::of(user).and_then(|(_, activities)| {
            activities
                .iter()
                .find(|activity| activity.application_id.as_deref() == Some(application))
                .and_then(|activity| activity.session_id.as_deref().map(str::to_owned))
        });
        let Some(session) = session else {
            return Ok(GameJoin::Ended);
        };
        if !self.rpc.joinable(application) {
            return Ok(GameJoin::NotRunning);
        }
        let secret = self
            .api
            .activity_secret(user, &session, application, channel, message)
            .await?;
        Ok(if self.rpc.join(application, secret) {
            GameJoin::Joined
        } else {
            GameJoin::NotRunning
        })
    }

    /// Asks `user` to be invited to the party `party` of `application`'s
    /// game they play, as Discord's Ask to Join does: a Rich Presence invite
    /// of type 5 (JOIN_REQUEST) in their DM, naming this gateway session.
    pub async fn ask_to_join(
        &self,
        user: &str,
        application: &str,
        party: Option<&str>,
    ) -> Result<()> {
        let session = self.session().await?;
        let channel = self.api.open_dm(user).await?;
        self.api
            .send_activity_invite(&channel, 5, Some(application), &session, party)
            .await
    }

    /// Listens along with `user`, as Discord's client does: the linked
    /// Spotify plays the song their Spotify activity says, from where their
    /// player is. They must be seen listening, and not be this account.
    pub async fn listen_along(&self, user: &str) -> Result<crate::ListenAlong> {
        if self.snapshots.borrow().user_id.as_deref() == Some(user) {
            return Ok(crate::ListenAlong::Yourself);
        }
        let now = now_ms();
        let song = crate::sightings::of(user).and_then(|(_, activities)| {
            activities
                .iter()
                .find(|activity| activity.spotify())
                .and_then(|activity| {
                    let over = activity.end.is_some_and(|end| end < now);
                    (!over).then_some((activity.spotify_uri()?, activity.start?))
                })
        });
        let Some((uri, started)) = song else {
            return Ok(crate::ListenAlong::Ended);
        };
        Ok(crate::spotify::Along::ask(&self.spotify_along, uri, started).await)
    }

    /// Invites the people of `channel` to listen along with this account's
    /// Spotify, as Discord's "Invite to Listen Along" does: a message with an
    /// `activity` of type 3 (LISTEN) naming this gateway session and the
    /// party `spotify:{user id}` its Spotify activity has.
    pub async fn invite_to_listen_along(&self, channel: &str) -> Result<()> {
        let me = self
            .snapshots
            .borrow()
            .user_id
            .clone()
            .context("Discord isn't connected yet. Try again in a moment.")?;
        let session = self.session().await?;
        self.api
            .send_activity_invite(channel, 3, None, &session, Some(&format!("spotify:{me}")))
            .await
    }

    pub async fn activity_people(
        &self,
        guild: &str,
        channel: &str,
        users: &[Arc<str>],
    ) -> Vec<activity_feed::Person> {
        let shown = {
            let snapshot = self.snapshots.borrow();
            snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .is_some_and(|server| {
                    activity_feed::shown_in(server.activity_feed, server.member_count)
                })
        };
        if !shown {
            return Vec::new();
        }
        self.ask_members(guild, users.iter().map(|user| &**user))
            .await;
        let snapshot = self.snapshots.borrow().clone();
        let Some(server) = snapshot.servers.iter().find(|server| server.id == guild) else {
            return Vec::new();
        };
        let Some(open) = server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .find(|found| found.id == channel)
        else {
            return Vec::new();
        };
        let names = self.read_names();
        users
            .iter()
            .filter(|user| names.knows_member(guild, user))
            .filter(|user| {
                server.channel_permissions(open, user, names.roles(guild, user))
                    & ready::permission::VIEW_CHANNEL
                    != 0
            })
            .filter_map(|user| {
                Some(activity_feed::Person {
                    id: user.clone(),
                    name: names.name(guild, user)?.into(),
                    avatar: names.avatar(Some(guild), user).into(),
                })
            })
            .collect()
    }

    /// Learns the names of these members of a server, asking the gateway
    /// for those BACKCORD doesn't know yet.
    pub async fn learn_members(&self, guild: &str, users: &[String]) {
        self.ask_members(guild, users.iter().map(String::as_str))
            .await;
    }

    /// Asks Discord for the server profiles of those of `people` BACKCORD
    /// doesn't know there, waiting a while for them.
    pub(super) async fn ask_members<'a>(&self, guild: &str, people: impl Iterator<Item = &'a str>) {
        let unknown: HashSet<String> = {
            let names = self.read_names();
            people
                .filter(|person| !names.knows_member(guild, person))
                .map(str::to_owned)
                .collect()
        };
        if unknown.is_empty() {
            return;
        }
        let (reply, arrived) = oneshot::channel();
        let _ = self.requests.send(Request::Members {
            guild: guild.into(),
            users: unknown.into_iter().collect(),
            reply: Some(reply),
        });
        let _ = tokio::time::timeout(SEARCH_TIMEOUT, arrived).await;
    }

    /// The threads of a page Discord gave, this account's thread members
    /// in them and its access set, without those it may not see; kept to
    /// open from while the list is open.
    pub(super) fn listed_page(
        &self,
        guild: &str,
        answer: &Value,
        found: &[Value],
    ) -> Vec<ready::Channel> {
        let snapshot = self.snapshots.borrow().clone();
        let server = snapshot.servers.iter().find(|server| server.id == guild);
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let members = answer["members"].as_array();
        let mut threads = Vec::with_capacity(found.len());
        let mut listed = self.lock_listed();
        for value in found {
            let Some(mut thread) = ready::parse_thread(value) else {
                continue;
            };
            if let Some(member) = members
                .into_iter()
                .flatten()
                .find(|member| member["id"].as_str() == Some(thread.id.as_str()))
                && let Some(details) = thread.thread.as_deref_mut()
            {
                details.join(member);
            }
            if let Some(server) = server
                && server.access(&thread, me, &server.marks.roles) == ready::Access::Hidden
            {
                continue;
            }
            listed.insert(thread.id.clone(), value.clone());
            threads.push(thread);
        }
        threads
    }

    /// Leaves a group DM, `silent`ly or not; see [`Api::leave_group`].
    /// Snapshots drop it once its CHANNEL_DELETE comes.
    pub async fn leave_group(&self, channel: &str, silent: bool) -> Result<()> {
        self.api.leave_group(channel, silent).await
    }

    /// Leaves group DMs silently, as Clean Up Inactive Group DMs does, a
    /// thousand at most at a time; see [`Api::bulk_leave_groups`].
    /// Snapshots drop each once its CHANNEL_DELETE comes.
    pub async fn bulk_leave_groups(&self, channels: &[String]) -> Result<()> {
        for batch in channels.chunks(crate::api::BULK_LEAVE_MOST) {
            self.api.bulk_leave_groups(batch).await?;
        }
        Ok(())
    }

    /// Makes an invite link to a group DM; its code. See
    /// [`Api::create_group_invite`].
    pub async fn create_group_invite(&self, channel: &str) -> Result<String> {
        self.api.create_group_invite(channel).await
    }

    /// Removes someone from a group DM this account owns; see
    /// [`Api::remove_recipient`]. Snapshots drop them once its
    /// CHANNEL_RECIPIENT_REMOVE comes.
    pub async fn remove_from_group(&self, channel: &str, user: &str) -> Result<()> {
        self.api.remove_recipient(channel, user).await
    }

    /// Makes someone else the owner of a group DM this account owns; see
    /// [`Api::set_group_owner`]. Snapshots crown them once its
    /// CHANNEL_UPDATE comes.
    pub async fn make_group_owner(&self, channel: &str, user: &str) -> Result<()> {
        self.api.set_group_owner(channel, user).await
    }

    /// Declines a call ringing this account; the call goes on without it.
    pub async fn decline(&self, channel: &str) -> Result<()> {
        let me = self.snapshots.borrow().user_id.clone().unwrap_or_default();
        self.api.stop_ringing(channel, &me).await
    }

    /// The ids of up to ten server members whose names start with `query`, whose
    /// names, avatars and roles are known once it answers.
    pub async fn search_members(&self, guild: &str, query: &str) -> Result<Vec<String>> {
        let (reply, found) = oneshot::channel();
        self.requests
            .send(Request::Search {
                guild: guild.into(),
                query: query.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord is offline."))?;
        tokio::time::timeout(SEARCH_TIMEOUT, found)
            .await
            .map_err(|_| anyhow!("Discord didn't answer the search."))?
            .map_err(|_| anyhow!("Discord disconnected during the search."))
    }

    /// Opens the DM with `user`, or finds the one already open; returns its channel
    /// id. The DM list has it once Discord's CHANNEL_CREATE arrives.
    pub async fn open_dm(&self, user: &str) -> Result<String> {
        self.dm_with(user).await
    }

    /// The DM with `user`: the one already listed, or one Discord opens,
    /// which may be new. Discord limits how many new DMs with people (not
    /// bots) an account starts, and flags one that starts many as a spammer.
    pub(super) async fn dm_with(&self, user: &str) -> Result<String> {
        if let Some(dm) = self.listed_dm(user) {
            return Ok(dm);
        }
        let person = !self.read_names().is_bot(user);
        if person && let Some(wait) = self.lock_new_dms().full(Instant::now()) {
            bail!(
                "You started {NEW_DMS} new DMs in the last few minutes, and Discord treats more as spam. Try again in {} min.",
                wait.as_secs().div_ceil(60)
            );
        }
        let channel = self.api.open_dm_channel(user).await?;
        let dm = channel["id"].as_str().unwrap_or_default().to_owned();
        if person {
            self.lock_new_dms().push(Instant::now());
        }
        // DM by User ID: a bot gets no CHANNEL_CREATE for the DM it opens.
        if crate::botlogin::lists_dms() {
            let _ = self.requests.send(Request::PutDm { channel });
        }
        Ok(dm)
    }

    /// The DM with `user` the DM list has, if it's open.
    pub(super) fn listed_dm(&self, user: &str) -> Option<String> {
        self.snapshots
            .borrow()
            .conversations
            .iter()
            .find(|conversation| {
                !conversation.group && conversation.person.as_deref() == Some(user)
            })
            .map(|conversation| conversation.id.clone())
    }

    pub(super) fn lock_new_dms(&self) -> std::sync::MutexGuard<'_, limits::Window> {
        self.new_dms
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// People whose names start with `query`, as Discord's quick switcher
    /// finds them: friends, those known already, and the members of every
    /// server in common that match, whom Discord is asked for, with a
    /// server each shares with this account.
    pub async fn search_people(&self, query: &str) -> Result<Vec<FoundPerson>> {
        let (reply, mut found) = tokio::sync::mpsc::unbounded_channel();
        self.requests
            .send(Request::SearchPeople {
                query: query.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord is offline."))?;
        let mut members: Vec<(String, String)> = Vec::new();
        let deadline = tokio::time::Instant::now() + SEARCH_TIMEOUT;
        while let Ok(Some(chunk)) = tokio::time::timeout_at(deadline, found.recv()).await {
            members.extend(chunk);
        }
        let mut people: Vec<FoundPerson> = self
            .find_people(query)
            .into_iter()
            .map(|person| FoundPerson {
                username: self.username(&person.id),
                tag: self.server_tag(&person.id),
                id: person.id,
                name: person.name,
                avatar: person.avatar,
                friend: person.friend,
                server: None,
            })
            .collect();
        let snapshot = self.snapshots.borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let server_name = |guild: &str| {
            snapshot
                .servers
                .iter()
                .find(|marked| marked.server.id == guild)
                .map(|marked| marked.server.name.clone())
        };
        for (guild, user) in members {
            if user == me {
                continue;
            }
            if let Some(person) = people.iter_mut().find(|person| person.id == user) {
                if person.server.is_none() {
                    person.server = server_name(&guild);
                }
                continue;
            }
            let names = self.read_names();
            let name = names
                .user_name(&user)
                .or_else(|| names.name(&guild, &user))
                .unwrap_or("Discord user")
                .to_owned();
            let avatar = names.avatar(None, &user);
            drop(names);
            people.push(FoundPerson {
                username: self.username(&user),
                tag: self.server_tag(&user),
                name,
                avatar,
                friend: false,
                server: server_name(&guild),
                id: user,
            });
        }
        Ok(people)
    }

    /// People to start a DM with whose names start with `query`, friends first; with
    /// an empty query, the friends alone.
    pub fn find_people(&self, query: &str) -> Vec<Person> {
        let snapshot = self.snapshots.borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let names = self.read_names();
        let person = |id: &String, friend: bool| Person {
            id: id.clone(),
            name: names.user_name(id).unwrap_or("Discord user").to_owned(),
            avatar: names.avatar(None, id),
            friend,
        };
        let matches = |name: &str| {
            let (name, query) = (name.to_lowercase(), query.to_lowercase());
            name.starts_with(&query) || name.split_whitespace().any(|word| word.starts_with(&query))
        };
        // By their name or their username, as Discord's searches.
        let mut people: Vec<Person> = snapshot
            .friends
            .iter()
            .map(|id| person(id, true))
            .filter(|person| {
                matches(&person.name) || names.username(&person.id).is_some_and(matches)
            })
            .collect();
        people.sort_by_key(|person| person.name.to_lowercase());
        if !query.is_empty() {
            for id in names
                .find_users(query)
                .into_iter()
                .chain(names.find_usernames(query))
            {
                if id != me
                    && !snapshot.friends.contains(&id)
                    && !people.iter().any(|known| known.id == id)
                {
                    people.push(person(&id, false));
                }
            }
        }
        people
    }

    /// The RGB colour of a member's name in a server: their highest coloured
    /// role's, once their roles are known.
    pub fn color(&self, server: &Server, user: &str) -> Option<u32> {
        server.color(self.read_names().roles(&server.id, user))
    }
}
