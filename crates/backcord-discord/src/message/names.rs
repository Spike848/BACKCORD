//! The names, avatars and roles BACKCORD knows people by, and the mentions
//! rendered with them.

use super::*;

/// The name a message shows for its author: the server nickname it carries,
/// else the display name or username.
pub(super) fn author_name(message: &Value) -> &str {
    ready::member_name(&message["member"], &message["author"]).unwrap_or("Discord user")
}

/// Whether a user object is one of Discord's own accounts: the `system` user,
/// or one with the SYSTEM public flag (1 << 12).
pub fn is_official(user: &Value) -> bool {
    user["system"].as_bool() == Some(true)
        || user["public_flags"]
            .as_u64()
            .is_some_and(|flags| flags & (1 << 12) != 0)
}

/// The server tag someone wears beside their name, as Discord's `primary_guild`
/// gives it: up to four characters from a server they chose to represent,
/// with that server's badge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Tag {
    pub text: Arc<str>,
    /// The address of the picture of the server's tag badge, when it has one.
    pub badge: Option<Arc<str>>,
    /// The server it's from, by its id, which its card opens; none in a
    /// profile saved before BACKCORD kept it.
    #[serde(default)]
    pub guild: Option<NonZeroU64>,
}

impl Tag {
    /// A user object's `primary_guild`; none for a person who doesn't wear
    /// it, who turned it off, whose server has no tag, or who hasn't taken up
    /// their server's changed tag yet, for whom `identity_enabled` is null.
    pub fn parse(primary: &Value) -> Option<Self> {
        if primary["identity_enabled"].as_bool() != Some(true) {
            return None;
        }
        let guild = primary["identity_guild_id"].as_str()?;
        let guild_id = guild.parse::<NonZeroU64>().ok()?;
        let text = primary["tag"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())?;
        Some(Self {
            text: text.into(),
            badge: primary["badge"]
                .as_str()
                .filter(|hash| !hash.is_empty())
                .map(|hash| ready::guild_tag_badge(guild, hash).into()),
            guild: Some(guild_id),
        })
    }
}

/// A person's tag as saved: their user id, its server's id, text and badge
/// address.
type SavedTag = (String, Option<String>, Arc<str>, Option<Arc<str>>);

/// [`Names`] as saved to disk, where maps keyed by server and user become
/// lists.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SavedNames {
    users: Vec<(String, String)>,
    nicknames: Vec<(String, String, String)>,
    members: Vec<(String, String)>,
    avatars: Vec<(String, String)>,
    member_avatars: Vec<(String, String, String)>,
    roles: Vec<(String, String, Vec<String>)>,
    #[serde(default)]
    usernames: Vec<(String, String)>,
    #[serde(default)]
    bots: Vec<String>,
    /// Each person's tag, as saved before its server was kept: user id, text
    /// and badge address. Only read, for tags that show until their server
    /// comes with the next user objects.
    #[serde(default, skip_serializing)]
    tags: Vec<(String, Arc<str>, Option<Arc<str>>)>,
    /// Each person's tag.
    #[serde(default)]
    server_tags: Vec<SavedTag>,
    /// Avatar decorations' SKUs by user id.
    #[serde(default)]
    decorations: Vec<(String, String)>,
    /// Nameplates by user id: their SKU and palette.
    #[serde(default)]
    nameplates: Vec<(String, String, String)>,
    /// The same as members of a server, by server and user id.
    #[serde(default)]
    member_decorations: Vec<(String, String, String)>,
    #[serde(default)]
    member_nameplates: Vec<(String, String, String, String)>,
    /// Display name styles, by user id and by server and user id.
    #[serde(default)]
    styles: Vec<(String, Style)>,
    #[serde(default)]
    member_styles: Vec<(String, String, Style)>,
}

impl SavedNames {
    /// Puts what `latest` says of `people`, all that's known of them by
    /// then, in place of what's here of them.
    pub(crate) fn renew(&mut self, people: &[u64], latest: Self) {
        let people: HashSet<String> = people.iter().map(u64::to_string).collect();
        let stays = |user: &String| !people.contains(user);
        // Every field is named, so a new one has to be renewed too.
        let Self {
            users,
            nicknames,
            members,
            avatars,
            member_avatars,
            roles,
            usernames,
            bots,
            tags,
            server_tags,
            decorations,
            nameplates,
            member_decorations,
            member_nameplates,
            styles,
            member_styles,
        } = self;
        users.retain(|(user, _)| stays(user));
        users.extend(latest.users);
        nicknames.retain(|(_, user, _)| stays(user));
        nicknames.extend(latest.nicknames);
        members.retain(|(_, user)| stays(user));
        members.extend(latest.members);
        avatars.retain(|(user, _)| stays(user));
        avatars.extend(latest.avatars);
        member_avatars.retain(|(_, user, _)| stays(user));
        member_avatars.extend(latest.member_avatars);
        roles.retain(|(_, user, _)| stays(user));
        roles.extend(latest.roles);
        usernames.retain(|(user, _)| stays(user));
        usernames.extend(latest.usernames);
        bots.retain(stays);
        bots.extend(latest.bots);
        tags.retain(|(user, ..)| stays(user));
        tags.extend(latest.tags);
        server_tags.retain(|(user, ..)| stays(user));
        server_tags.extend(latest.server_tags);
        decorations.retain(|(user, _)| stays(user));
        decorations.extend(latest.decorations);
        nameplates.retain(|(user, ..)| stays(user));
        nameplates.extend(latest.nameplates);
        member_decorations.retain(|(_, user, _)| stays(user));
        member_decorations.extend(latest.member_decorations);
        member_nameplates.retain(|(_, user, ..)| stays(user));
        member_nameplates.extend(latest.member_nameplates);
        styles.retain(|(user, _)| stays(user));
        styles.extend(latest.styles);
        member_styles.retain(|(_, user, _)| stays(user));
        member_styles.extend(latest.member_styles);
    }
}

/// [`Names`] serialized as [`SavedNames`], read with `R` for each of its
/// lists; see [`Names::saving`].
struct SavingNames<R> {
    names: R,
    /// Those of these people alone; everyone's for none.
    only: Option<HashSet<Id>>,
}

impl<G: std::ops::Deref<Target = Names>, R: Fn() -> G> serde::Serialize for SavingNames<R> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        const LISTS: [&str; 15] = [
            "users",
            "nicknames",
            "members",
            "avatars",
            "member_avatars",
            "roles",
            "usernames",
            "bots",
            "server_tags",
            "decorations",
            "nameplates",
            "member_decorations",
            "member_nameplates",
            "styles",
            "member_styles",
        ];
        let mut saved = serializer.serialize_struct("SavedNames", LISTS.len())?;
        for list in LISTS {
            saved.serialize_field(
                list,
                &SavingList {
                    names: &self.names,
                    only: self.only.as_ref(),
                    list,
                },
            )?;
        }
        saved.end()
    }
}

/// One of [`SavedNames`]' lists, by its field's name.
struct SavingList<'a, R> {
    names: &'a R,
    only: Option<&'a HashSet<Id>>,
    list: &'static str,
}

impl<G: std::ops::Deref<Target = Names>, R: Fn() -> G> serde::Serialize for SavingList<'_, R> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let names = (self.names)();
        let names: &Names = &names;
        let one = |user: &Id| self.only.is_none_or(|only| only.contains(user));
        let member = |key: &(Id, Id)| one(&key.1);
        match self.list {
            "users" => {
                let users = names.users.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(users.map(|(user, name)| (Text(*user), name)))
            }
            "nicknames" => serializer.collect_seq(
                names
                    .nicknames
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), nick)| (Text(*guild), Text(*user), nick)),
            ),
            "members" => serializer.collect_seq(
                names
                    .members
                    .iter()
                    .filter(|key| member(key))
                    .map(|(guild, user)| (Text(*guild), Text(*user))),
            ),
            "avatars" => {
                let avatars = names.avatars.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(avatars.map(|(user, hash)| (Text(*user), hash)))
            }
            "member_avatars" => serializer.collect_seq(
                names
                    .member_avatars
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), avatar)| (Text(*guild), Text(*user), avatar)),
            ),
            "roles" => serializer.collect_seq(
                names
                    .roles
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), roles)| (Text(*guild), Text(*user), roles)),
            ),
            "usernames" => serializer.collect_seq(
                names
                    .usernames
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, name)| (Text(*user), name)),
            ),
            "bots" => serializer.collect_seq(
                names
                    .bots
                    .iter()
                    .filter(|user| one(user))
                    .copied()
                    .map(Text),
            ),
            "server_tags" => {
                let tags = names.tags.iter().filter(|(user, _)| one(user));
                serializer.collect_seq(tags.map(|(user, tag)| {
                    let guild = tag.guild.map(|guild| Text(guild.get()));
                    (Text(*user), guild, &tag.text, &tag.badge)
                }))
            }
            "decorations" => serializer.collect_seq(
                names
                    .decorations
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, sku)| (Text(*user), Text(*sku))),
            ),
            "nameplates" => serializer.collect_seq(
                names
                    .nameplates
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, plate)| (Text(*user), Text(plate.sku), plate.palette_name())),
            ),
            "member_decorations" => serializer.collect_seq(
                names
                    .member_decorations
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), sku)| (Text(*guild), Text(*user), Text(*sku))),
            ),
            "member_nameplates" => {
                let plates = names.member_nameplates.iter();
                let plates = plates.filter(|(key, _)| member(key));
                serializer.collect_seq(plates.map(|((guild, user), plate)| {
                    (
                        Text(*guild),
                        Text(*user),
                        Text(plate.sku),
                        plate.palette_name(),
                    )
                }))
            }
            "styles" => serializer.collect_seq(
                names
                    .styles
                    .iter()
                    .filter(|(user, _)| one(user))
                    .map(|(user, style)| (Text(*user), style)),
            ),
            "member_styles" => serializer.collect_seq(
                names
                    .member_styles
                    .iter()
                    .filter(|(key, _)| member(key))
                    .map(|((guild, user), style)| (Text(*guild), Text(*user), style)),
            ),
            list => Err(serde::ser::Error::custom(format!("no list {list}"))),
        }
    }
}

/// Every bot or app learned in this run, by id, never forgotten: for calls'
/// audio, which looks each voice up as it mixes, away from the names.
static KNOWN_BOTS: LazyLock<RwLock<HashSet<Id>>> = LazyLock::new(RwLock::default);

/// Whether a Discord user is a bot or an app, as far as this run learned.
pub fn known_bot(user: u64) -> bool {
    KNOWN_BOTS.read().unwrap().contains(&user)
}

/// A server's and a member's ids.
fn member_key(guild: &str, user: &str) -> Option<(Id, Id)> {
    Some((id(guild)?, id(user)?))
}

/// An id saved as the text Discord sends it as, as the file always had it.
struct Text(Id);

impl serde::Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

/// How many lists of roles nobody has may stay in [`Names::role_lists`].
const SPARE_ROLE_LISTS: usize = 1_000;

/// `roles`, or the same list in `lists` when it's there already.
fn share_roles(lists: &mut HashSet<Arc<[String]>>, roles: Arc<[String]>) -> Arc<[String]> {
    if let Some(held) = lists.get(&roles) {
        return held.clone();
    }
    lists.insert(roles.clone());
    roles
}

/// Who is who, learned from the gateway and from messages.
#[derive(Default)]
pub struct Names {
    /// Display names by user id.
    users: HashMap<Id, String>,
    /// Usernames by user id, such as `ann` for Ann.
    usernames: HashMap<Id, String>,
    /// The bots and apps among them, which nobody invites to a server.
    bots: HashSet<Id>,
    /// Server nicknames by server and user id.
    nicknames: HashMap<(Id, Id), String>,
    /// Members whose server profile is known, with or without a nickname.
    members: HashSet<(Id, Id)>,
    /// Avatar hashes by user id, of those who set one.
    avatars: HashMap<Id, String>,
    /// The server tags of those who wear one, by user id.
    tags: HashMap<Id, Tag>,
    /// Discord's own accounts, such as the one that sends its official
    /// messages, which a DM list marks.
    officials: HashSet<Id>,
    /// Server avatar hashes by server and user id.
    member_avatars: HashMap<(Id, Id), String>,
    /// The SKUs of the avatar decorations people equip, by user id.
    decorations: HashMap<Id, Id>,
    /// The nameplates people equip, by user id.
    nameplates: HashMap<Id, Plate>,
    /// What a member equips for one server alone, which shows there in place
    /// of what they equip everywhere, by server and user id.
    member_decorations: HashMap<(Id, Id), Id>,
    member_nameplates: HashMap<(Id, Id), Plate>,
    /// Display name styles, of those who have one, everywhere and per server.
    styles: HashMap<Id, Style>,
    member_styles: HashMap<(Id, Id), Style>,
    /// The addresses of collectibles' pictures by SKU, one for all who wear
    /// it and every message and row that shows them. The shop's size bounds it.
    collectible_pictures: Mutex<HashMap<Id, Arc<str>>>,
    /// Members' roles by server and user id, for the colour of their name.
    /// Member lists and the core share each, rather than copying it.
    roles: HashMap<(Id, Id), Arc<[String]>>,
    /// Each list of roles in `roles`, held once for all who have the same:
    /// most members of a server share a few.
    role_lists: HashSet<Arc<[String]>>,
    /// When members' timeouts end, in Unix milliseconds, by server and user
    /// id: only those timed out, while BACKCORD runs.
    timeouts: HashMap<(Id, Id), u64>,
    /// Since when members have boosted their server, in Unix milliseconds,
    /// by server and user id: only those boosting it, while BACKCORD runs.
    boosts: HashMap<(Id, Id), u64>,
    /// When members joined their server, in Unix milliseconds, by server and
    /// user id, where Discord's member objects say; none for one who left
    /// and rejoined.
    joins: HashMap<(Id, Id), u64>,
    /// Guests, by server and user id: members a guest invite let into one
    /// voice channel, until they leave it (flag `IS_GUEST`).
    guests: HashSet<(Id, Id)>,
    /// Changes whenever a name, avatar or role of someone known changes, so
    /// what was shown with them can tell it's out of date. Someone new
    /// changes nothing shown, which was rendered after learning them.
    version: u64,
    /// The part of [`Self::version`] that changes for every server: users'
    /// own names, avatars and looks.
    user_version: u64,
    /// The part that changes with one server's members, by server id, so
    /// what one server shows isn't redone for another's nickname or roles.
    guild_versions: HashMap<Id, u64>,
    /// How often Discord said this account changed, by USER_UPDATE or a
    /// GUILD_MEMBER_UPDATE of its own: its banner, bio and theme among what
    /// may have, which nothing here holds.
    own_changes: u64,
    /// When each person was last learned or looked up, by user id, counted
    /// in `ticks`; those not seen for longest go first once there are too
    /// many. Looking up only reads, so these count atomically.
    seen: HashMap<Id, AtomicU64>,
    ticks: AtomicU64,
}

/// People whose names are kept, at most. BACKCORD shows the authors of the
/// channels it keeps, 41 of up to 200 messages each, and 40 member lists of
/// 100 rows; every message Discord sends from any server teaches it one
/// more. One person in one server, with two roles, takes about 260 bytes.
const KEPT_PEOPLE: usize = 20_000;

/// A guild member's flag `IS_GUEST`: a guest invite's member.
const GUEST: u64 = 1 << 4;

/// Sets `key` to `value`, or removes it for none; whether that changed it.
fn changed<K: std::hash::Hash + Eq, V: PartialEq>(
    map: &mut HashMap<K, V>,
    key: K,
    value: Option<V>,
) -> bool {
    match value {
        Some(value) if map.get(&key) == Some(&value) => false,
        Some(value) => {
            map.insert(key, value);
            true
        }
        None => map.remove(&key).is_some(),
    }
}

impl Names {
    /// About what they take in memory, and how many people have a name here.
    pub fn held(&self) -> (u64, usize) {
        use crate::held::{table, text};
        /// A map of texts: its entries, and the texts.
        fn texts<K>(map: &HashMap<K, String>) -> u64 {
            table::<(K, String)>(map.capacity())
                + map.values().map(|words| text(words)).sum::<u64>()
        }
        /// A map of what's all in its entries, or shared.
        fn plain<K, V>(map: &HashMap<K, V>) -> u64 {
            table::<(K, V)>(map.capacity())
        }
        let lists: u64 = self
            .role_lists
            .iter()
            .map(|roles| {
                let ids: u64 = roles.iter().map(|role| text(role)).sum();
                (roles.len() * size_of::<String>()) as u64 + ids
            })
            .sum();
        let bytes = texts(&self.users)
            + texts(&self.usernames)
            + texts(&self.nicknames)
            + texts(&self.avatars)
            + texts(&self.member_avatars)
            + plain(&self.tags)
            + plain(&self.decorations)
            + plain(&self.nameplates)
            + plain(&self.member_decorations)
            + plain(&self.member_nameplates)
            + plain(&self.styles)
            + plain(&self.member_styles)
            + plain(&self.roles)
            + plain(&self.timeouts)
            + plain(&self.boosts)
            + plain(&self.joins)
            + plain(&self.seen)
            + table::<Id>(self.bots.capacity())
            + table::<Id>(self.officials.capacity())
            + table::<(Id, Id)>(self.members.capacity())
            + table::<(Id, Id)>(self.guests.capacity())
            + table::<Arc<[String]>>(self.role_lists.capacity())
            + lists;
        (bytes, self.users.len())
    }

    /// These names as [`SavedNames`], serialized straight from the maps
    /// rather than from a copy of them: 20,000 people take 17 MiB.
    pub fn saving(&self) -> impl serde::Serialize {
        SavingNames {
            names: move || self,
            only: None,
        }
    }

    /// [`Self::saving`] of names others use meanwhile: they're held for one
    /// list at a time, not until all are written.
    pub fn saving_shared(names: &RwLock<Self>) -> impl serde::Serialize {
        Self::saving_people(names, None)
    }

    /// [`Self::saving_shared`] of what's known of `only` these people.
    pub(crate) fn saving_people(
        names: &RwLock<Self>,
        only: Option<HashSet<u64>>,
    ) -> impl serde::Serialize {
        SavingNames {
            names: move || {
                names
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            },
            only,
        }
    }

    /// Where learning and looking people up is by now, for
    /// [`Self::seen_since`].
    pub(crate) fn ticks(&self) -> u64 {
        self.ticks.load(Relaxed)
    }

    /// Those learned, changed or looked up since [`Self::ticks`] was
    /// `ticks`: what's known of the others is as it was.
    pub(crate) fn seen_since(&self, ticks: u64) -> HashSet<u64> {
        self.seen
            .iter()
            .filter(|(_, at)| at.load(Relaxed) > ticks)
            .map(|(user, _)| *user)
            .collect()
    }

    pub fn restore(saved: SavedNames) -> Self {
        let keyed = |list: Vec<(String, String, String)>| {
            list.into_iter()
                .filter_map(|(guild, user, value)| Some((member_key(&guild, &user)?, value)))
                .collect()
        };
        let by_user = |list: Vec<(String, String)>| {
            list.into_iter()
                .filter_map(|(user, value)| Some((id(&user)?, value)))
                .collect()
        };
        let mut role_lists = HashSet::new();
        let mut names = Self {
            users: by_user(saved.users),
            nicknames: keyed(saved.nicknames),
            members: saved
                .members
                .iter()
                .filter_map(|(guild, user)| member_key(guild, user))
                .collect(),
            avatars: by_user(saved.avatars),
            member_avatars: keyed(saved.member_avatars),
            roles: saved
                .roles
                .into_iter()
                .filter_map(|(guild, user, roles)| {
                    let key = member_key(&guild, &user)?;
                    Some((key, share_roles(&mut role_lists, roles.into())))
                })
                .collect(),
            role_lists,
            usernames: by_user(saved.usernames),
            bots: {
                let bots: HashSet<Id> = saved.bots.iter().filter_map(|user| id(user)).collect();
                KNOWN_BOTS.write().unwrap().extend(bots.iter().copied());
                bots
            },
            tags: saved
                .tags
                .into_iter()
                .map(|(user, text, badge)| (user, None, text, badge))
                .chain(saved.server_tags)
                .filter_map(|(user, guild, text, badge)| {
                    let guild = guild.and_then(|guild| guild.parse().ok());
                    Some((id(&user)?, Tag { text, badge, guild }))
                })
                .collect(),
            decorations: saved
                .decorations
                .iter()
                .filter_map(|(user, sku)| Some((id(user)?, id(sku)?)))
                .collect(),
            nameplates: saved
                .nameplates
                .iter()
                .filter_map(|(user, sku, palette)| {
                    Some((id(user)?, Plate::restore(id(sku)?, palette)))
                })
                .collect(),
            member_decorations: saved
                .member_decorations
                .iter()
                .filter_map(|(guild, user, sku)| Some((member_key(guild, user)?, id(sku)?)))
                .collect(),
            member_nameplates: saved
                .member_nameplates
                .iter()
                .filter_map(|(guild, user, sku, palette)| {
                    Some((member_key(guild, user)?, Plate::restore(id(sku)?, palette)))
                })
                .collect(),
            styles: saved
                .styles
                .into_iter()
                .filter_map(|(user, style)| Some((id(&user)?, style)))
                .collect(),
            member_styles: saved
                .member_styles
                .into_iter()
                .filter_map(|(guild, user, style)| Some((member_key(&guild, &user)?, style)))
                .collect(),
            ..Self::default()
        };
        // Those kept from before go before anyone learned since.
        let people: HashSet<Id> = names
            .users
            .keys()
            .chain(names.avatars.keys())
            .chain(names.usernames.keys())
            .chain(names.members.iter().map(|(_, user)| user))
            .copied()
            .collect();
        names.seen = people
            .into_iter()
            .zip(1..)
            .map(|(user, at)| (user, AtomicU64::new(at)))
            .collect();
        names.ticks = AtomicU64::new(names.seen.len() as u64);
        if names.seen.len() > KEPT_PEOPLE {
            names.forget();
        }
        names
    }

    /// Notes that `user` was looked up just now; whether they were known.
    fn touch(&self, user: Id) -> bool {
        let Some(at) = self.seen.get(&user) else {
            return false;
        };
        at.store(self.ticks.fetch_add(1, Relaxed) + 1, Relaxed);
        true
    }

    /// Notes that `user` was learned just now, and forgets the quarter of
    /// people not seen for longest once there are too many; whether they
    /// were known before.
    fn saw(&mut self, user: Id) -> bool {
        if self.touch(user) {
            return true;
        }
        let now = self.ticks.fetch_add(1, Relaxed) + 1;
        self.seen.insert(user, AtomicU64::new(now));
        if self.seen.len() > KEPT_PEOPLE {
            self.forget();
        }
        false
    }

    /// Forgets the quarter of people not seen for longest. What was shown
    /// with them stays as it was, so the version stays.
    fn forget(&mut self) {
        let mut times: Vec<u64> = self.seen.values().map(|at| at.load(Relaxed)).collect();
        let quarter = times.len() / 4;
        let (_, &mut until, _) = times.select_nth_unstable(quarter);
        self.seen.retain(|_, at| *at.get_mut() > until);
        let seen = &self.seen;
        self.users.retain(|user, _| seen.contains_key(user));
        self.usernames.retain(|user, _| seen.contains_key(user));
        self.bots.retain(|user| seen.contains_key(user));
        self.officials.retain(|user| seen.contains_key(user));
        self.avatars.retain(|user, _| seen.contains_key(user));
        self.tags.retain(|user, _| seen.contains_key(user));
        self.decorations.retain(|user, _| seen.contains_key(user));
        self.nameplates.retain(|user, _| seen.contains_key(user));
        self.styles.retain(|user, _| seen.contains_key(user));
        self.member_decorations
            .retain(|(_, user), _| seen.contains_key(user));
        self.member_nameplates
            .retain(|(_, user), _| seen.contains_key(user));
        self.member_styles
            .retain(|(_, user), _| seen.contains_key(user));
        self.nicknames
            .retain(|(_, user), _| seen.contains_key(user));
        self.members.retain(|(_, user)| seen.contains_key(user));
        self.member_avatars
            .retain(|(_, user), _| seen.contains_key(user));
        self.roles.retain(|(_, user), _| seen.contains_key(user));
        self.role_lists.retain(|list| Arc::strong_count(list) > 1);
        self.timeouts.retain(|(_, user), _| seen.contains_key(user));
        self.boosts.retain(|(_, user), _| seen.contains_key(user));
        self.joins.retain(|(_, user), _| seen.contains_key(user));
        self.guests.retain(|(_, user)| seen.contains_key(user));
    }

    /// Changes whenever what [`Names::name`], [`Names::avatar`],
    /// [`Names::roles`] or [`Names::render`] give may have.
    pub fn version(&self) -> u64 {
        // What the people plug-ins show changes it too.
        self.version
            .wrapping_add(crate::people_plus::generation())
            .wrapping_add(crate::larp::generation())
            .wrapping_add(crate::local_names::generation())
    }

    /// [`Self::version`] and how many people are known: someone new changes
    /// no version, but may show by name where they showed without.
    pub(crate) fn state(&self) -> (u64, usize) {
        (self.version(), self.seen.len())
    }

    /// As [`Self::version`], for what one server shows (or a DM, for no
    /// server): its members' changes and users' own, not other servers'.
    pub fn version_in(&self, guild: &str) -> u64 {
        let members = id(guild)
            .and_then(|guild| self.guild_versions.get(&guild))
            .copied()
            .unwrap_or(0);
        self.user_version
            .wrapping_add(members)
            .wrapping_add(crate::people_plus::generation())
            .wrapping_add(crate::larp::generation())
            .wrapping_add(crate::local_names::generation())
    }

    /// As [`Self::version_in`], with how many people are known, since
    /// someone new may show by name where they showed without.
    pub fn state_in(&self, guild: &str) -> (u64, usize) {
        (self.version_in(guild), self.seen.len())
    }

    /// As [`Self::version`], for what the servers people in `members`
    /// belong to show, each counted once per (server, user) given: users'
    /// own changes, and those servers' members', not others'.
    pub fn version_over<'a>(&self, members: impl Iterator<Item = &'a str>) -> u64 {
        members
            .filter_map(|guild| self.guild_versions.get(&id(guild)?))
            .fold(self.version_in(""), |version, members| {
                version.wrapping_add(*members)
            })
    }

    /// A change of a known member of `guild`: the whole version and that
    /// server's.
    fn member_changed(&mut self, guild: Id) {
        self.version += 1;
        *self.guild_versions.entry(guild).or_default() += 1;
    }

    /// Discord said this account changed, here or in another client.
    pub(crate) fn own_changed(&mut self) {
        self.own_changes += 1;
        self.version += 1;
    }

    /// How often this account changed; see [`Self::own_changed`].
    pub(crate) fn own_changes(&self) -> u64 {
        self.own_changes
    }

    pub fn learn_user(&mut self, user: &Value) {
        let Some(id) = user["id"].as_str().and_then(id) else {
            return;
        };
        let known = self.saw(id);
        let mut learned = false;
        if let Some(name) = ready::display_name(user) {
            learned |= changed(&mut self.users, id, Some(name.to_owned()));
        }
        if let Some(username) = user["username"].as_str() {
            self.usernames.insert(id, username.to_owned());
        }
        crate::chat_marks::saw_user(user);
        crate::name_history::saw(id, ready::display_name(user), user["username"].as_str());
        // Partial user objects leave both out.
        if user.get("system").is_some() || user.get("public_flags").is_some() {
            if is_official(user) {
                self.officials.insert(id);
            } else {
                self.officials.remove(&id);
            }
        }
        // Partial user objects leave it out.
        match user["bot"].as_bool() {
            Some(true) => {
                self.bots.insert(id);
                KNOWN_BOTS.write().unwrap().insert(id);
            }
            Some(false) => {
                self.bots.remove(&id);
                KNOWN_BOTS.write().unwrap().remove(&id);
            }
            None => {}
        }
        // Partial user objects leave the avatar out; null removes it.
        match user.get("avatar") {
            Some(Value::String(hash)) => {
                learned |= changed(&mut self.avatars, id, Some(hash.clone()));
            }
            Some(Value::Null) => learned |= changed(&mut self.avatars, id, None),
            _ => {}
        }
        // Partial user objects leave the tag out; null takes it away, and
        // so does turning it off.
        match user.get("primary_guild") {
            Some(primary @ Value::Object(_)) => {
                learned |= changed(&mut self.tags, id, Tag::parse(primary));
            }
            Some(Value::Null) => learned |= changed(&mut self.tags, id, None),
            _ => {}
        }
        // Partial user objects leave both out; null, or nothing equipped,
        // removes them.
        if let Some(data) = user.get("avatar_decoration_data") {
            learned |= changed(
                &mut self.decorations,
                id,
                collectibles::decoration_sku(data),
            );
        }
        if let Some(equipped) = user.get("collectibles") {
            let plate = Plate::parse(&equipped["nameplate"]);
            learned |= changed(&mut self.nameplates, id, plate);
        }
        if let Some(style) = user.get("display_name_styles") {
            learned |= changed(&mut self.styles, id, Style::parse(style));
        }
        let bump = u64::from(known && learned);
        self.version += bump;
        self.user_version += bump;
    }

    /// Learns a member object; its user id is in `user` or `user_id`.
    pub fn learn_member(&mut self, guild: &str, member: &Value) {
        self.learn_member_as(guild, member, &member["user"]);
    }

    /// Learns a member object as [`Self::learn_member`] does, with `user`
    /// in place of its own: a message's member object comes beside its
    /// author, and needs no copy put together.
    fn learn_member_as(&mut self, guild: &str, member: &Value, user_object: &Value) {
        let user = member["user_id"]
            .as_str()
            .or_else(|| user_object["id"].as_str())
            .and_then(id);
        let known = user.is_some_and(|user| self.seen.contains_key(&user));
        self.learn_user(user_object);
        if let Some(user) = member["user_id"]
            .as_str()
            .or_else(|| user_object["id"].as_str())
        {
            crate::chat_marks::saw_member(guild, user);
        }
        let (Some(user), Some(guild)) = (user, id(guild)) else {
            return;
        };
        self.saw(user);
        let key = (guild, user);
        // What's known already is compared as it came, so a member object
        // that changes nothing (most of a member list's) makes no copies.
        let nick = member["nick"].as_str();
        let mut learned = self.nicknames.get(&key).map(String::as_str) != nick
            && changed(&mut self.nicknames, key, nick.map(str::to_owned));
        let avatar = member["avatar"].as_str();
        learned |= self.member_avatars.get(&key).map(String::as_str) != avatar
            && changed(&mut self.member_avatars, key, avatar.map(str::to_owned));
        // Some member objects leave the roles out.
        if let Some(roles) = member["roles"].as_array() {
            let same = self.roles.get(&key).is_some_and(|known| {
                known.len() == roles.len()
                    && known
                        .iter()
                        .zip(roles)
                        .all(|(known, role)| role.as_str() == Some(known.as_str()))
            });
            if !same {
                let roles: Arc<[String]> = roles
                    .iter()
                    .filter_map(|role| role.as_str().map(str::to_owned))
                    .collect();
                // Lists nobody has any more go once there are many.
                if self.role_lists.len() > self.roles.len() + SPARE_ROLE_LISTS {
                    self.role_lists.retain(|list| Arc::strong_count(list) > 1);
                }
                let roles = share_roles(&mut self.role_lists, roles);
                learned |= changed(&mut self.roles, key, Some(roles));
            }
        }
        // What they equip for this server alone, which is there when they do
        // and null when they don't; a member object that leaves them out says
        // nothing.
        if let Some(data) = member.get("avatar_decoration_data") {
            learned |= changed(
                &mut self.member_decorations,
                key,
                collectibles::decoration_sku(data),
            );
        }
        if let Some(equipped) = member.get("collectibles") {
            let plate = Plate::parse(&equipped["nameplate"]);
            learned |= changed(&mut self.member_nameplates, key, plate);
        }
        if let Some(style) = member.get("display_name_styles") {
            learned |= changed(&mut self.member_styles, key, Style::parse(style));
        }
        // Present when known, null when they aren't timed out; a time past
        // is a timeout that ended.
        if let Some(until) = member.get("communication_disabled_until") {
            let until = until.as_str().and_then(iso_ms);
            changed(&mut self.timeouts, key, until);
        }
        // Present when known, null when they don't boost it.
        if let Some(since) = member.get("premium_since") {
            let since = since.as_str().and_then(iso_ms);
            changed(&mut self.boosts, key, since);
        }
        // One who left and came back (flag DID_REJOIN) isn't new, as
        // Discord's client marks them.
        if let Some(joined) = member.get("joined_at") {
            let rejoined = member["flags"].as_u64().is_some_and(|flags| flags & 1 != 0);
            let joined = joined.as_str().and_then(iso_ms).filter(|_| !rejoined);
            changed(&mut self.joins, key, joined);
        }
        // A guest (flag IS_GUEST, 1 << 4), as Discord's client marks them.
        if let Some(flags) = member["flags"].as_u64() {
            if flags & GUEST != 0 {
                self.guests.insert(key);
            } else {
                self.guests.remove(&key);
            }
        }
        self.members.insert(key);
        if known && learned {
            self.member_changed(key.0);
        }
    }

    /// Forgets what's known of someone as a member of a server they left,
    /// were kicked from or banned from.
    pub fn forget_member(&mut self, guild: &str, user: &str) {
        let Some(key) = member_key(guild, user) else {
            return;
        };
        self.touch(key.1);
        let learned = self.nicknames.remove(&key).is_some()
            | self.member_avatars.remove(&key).is_some()
            | self.roles.remove(&key).is_some()
            | self.member_decorations.remove(&key).is_some()
            | self.member_nameplates.remove(&key).is_some()
            | self.member_styles.remove(&key).is_some();
        self.timeouts.remove(&key);
        self.boosts.remove(&key);
        self.joins.remove(&key);
        self.guests.remove(&key);
        self.members.remove(&key);
        if learned {
            self.member_changed(key.0);
        }
    }

    /// When a member's timeout ends, in Unix milliseconds, if they're timed
    /// out as far as BACKCORD knows; it may have ended already.
    pub fn timed_out_until(&self, guild: &str, user: &str) -> Option<u64> {
        self.timeouts.get(&member_key(guild, user)?).copied()
    }

    /// Since when a member has boosted their server, in Unix milliseconds,
    /// if they do as far as BACKCORD knows.
    pub fn boosting_since(&self, guild: &str, user: &str) -> Option<u64> {
        self.boosts.get(&member_key(guild, user)?).copied()
    }

    /// Boost Counts: the members known to boost `guild`, by user id, with
    /// since when, in Unix milliseconds.
    pub fn boosters(&self, guild: &str) -> Vec<(String, u64)> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        self.boosts
            .iter()
            .filter(|((server, _), _)| *server == guild)
            .map(|((_, user), since)| (user.to_string(), *since))
            .collect()
    }

    /// Mutual Server Members: the members of `guild` BACKCORD knows of, by
    /// user id.
    pub fn known_members(&self, guild: &str) -> Vec<String> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        self.members
            .iter()
            .filter(|(server, _)| *server == guild)
            .map(|(_, user)| user.to_string())
            .collect()
    }

    /// Mutual Scanner: the servers each of `users` is known to be a member
    /// of, by user id and then server id, in one pass over the members
    /// known; one known nowhere isn't there.
    pub fn servers_of(&self, users: &[String]) -> HashMap<String, Vec<String>> {
        let wanted: HashSet<Id> = users.iter().filter_map(|user| id(user)).collect();
        let mut servers: HashMap<String, Vec<String>> = HashMap::new();
        for (guild, user) in &self.members {
            if wanted.contains(user) {
                servers
                    .entry(user.to_string())
                    .or_default()
                    .push(guild.to_string());
            }
        }
        for list in servers.values_mut() {
            list.sort();
        }
        servers
    }

    /// When a member joined their server, in Unix milliseconds, if Discord
    /// has said.
    pub fn joined_at(&self, guild: &str, user: &str) -> Option<u64> {
        self.joins.get(&member_key(guild, user)?).copied()
    }

    /// Whether a member is a guest of their server, let into one voice
    /// channel by a guest invite, as far as BACKCORD knows.
    pub fn is_guest(&self, guild: &str, user: &str) -> bool {
        member_key(guild, user).is_some_and(|key| self.guests.contains(&key))
    }

    /// The members known to hold `role` in a server, by user id.
    pub fn members_with_role(&self, guild: &str, role: &str) -> Vec<String> {
        let Some(guild) = id(guild) else {
            return Vec::new();
        };
        let mut members: Vec<String> = self
            .roles
            .iter()
            .filter(|((server, _), roles)| {
                *server == guild && roles.iter().any(|held| held == role)
            })
            .map(|((_, user), _)| user.to_string())
            .collect();
        members.sort();
        members
    }

    /// A member's roles in a server, as far as they're known.
    pub fn roles(&self, guild: &str, user: &str) -> &[String] {
        self.shared(guild, user).map_or(&[], |roles| roles)
    }

    /// A member's roles in a server, as far as they're known, shared rather
    /// than copied; none when they aren't known.
    pub fn shared_roles(&self, guild: &str, user: &str) -> Option<Arc<[String]>> {
        self.shared(guild, user).cloned()
    }

    fn shared(&self, guild: &str, user: &str) -> Option<&Arc<[String]>> {
        let key = member_key(guild, user)?;
        self.touch(key.1);
        self.roles.get(&key)
    }

    /// Learns the author and the mentioned users of a message object, and
    /// those of the message it replies to.
    ///
    /// A user and their member object are learned together, so someone seen
    /// for the first time doesn't change [`Names::version`]: nothing shown
    /// yet named them.
    pub fn learn_message(&mut self, guild: Option<&str>, message: &Value) {
        self.learn_with_member(guild, &message["author"], &message["member"]);
        // Discord doesn't nest a reply's original inside the original.
        if message["referenced_message"].is_object() {
            self.learn_message(guild, &message["referenced_message"]);
        }
        for user in message["mentions"].as_array().into_iter().flatten() {
            self.learn_with_member(guild, user, &user["member"]);
        }
    }

    /// Learns a user, and their member object in `guild` when there is one.
    fn learn_with_member(&mut self, guild: Option<&str>, user: &Value, member: &Value) {
        match (guild, member) {
            (Some(guild), Value::Object(_)) => self.learn_member_as(guild, member, user),
            _ => self.learn_user(user),
        }
    }

    /// Whether a user is a bot or an app, as far as it's known; see also
    /// [`known_bot`].
    pub fn is_bot(&self, user: &str) -> bool {
        id(user).is_some_and(|user| self.bots.contains(&user))
    }

    pub fn knows_member(&self, guild: &str, user: &str) -> bool {
        member_key(guild, user).is_some_and(|key| self.members.contains(&key))
    }

    /// Known users whose name starts with `query`, or has a later word that does,
    /// by id; any letter case.
    pub fn find_users(&self, query: &str) -> Vec<String> {
        let query = query.to_lowercase();
        let mut found: Vec<(bool, &String, String)> = self
            .users
            .iter()
            .filter_map(|(id, name)| {
                let lower = name.to_lowercase();
                let starts = lower.starts_with(&query);
                let later = lower
                    .split_whitespace()
                    .skip(1)
                    .any(|word| word.starts_with(&query));
                (starts || later).then(|| (!starts, name, id.to_string()))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, _, id)| id).collect()
    }

    /// The known users whose usernames start with `query`, any letter case,
    /// the shortest first.
    pub fn find_usernames(&self, query: &str) -> Vec<String> {
        let query = query.to_lowercase();
        let mut found: Vec<(usize, String, String)> = self
            .usernames
            .iter()
            .filter_map(|(user, username)| {
                let username: &str = username;
                let lower = username.to_lowercase();
                lower
                    .starts_with(&query)
                    .then(|| (lower.len(), lower, user.to_string()))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, _, user)| user).collect()
    }

    /// The known user whose username is `username`, any letter case, as a
    /// search's `from:` names them.
    pub fn user_called(&self, username: &str) -> Option<String> {
        self.usernames
            .iter()
            .find(|(_, known)| known.eq_ignore_ascii_case(username))
            .map(|(user, _)| user.to_string())
    }

    /// A user's display name or username, outside any server.
    pub fn user_name(&self, user: &str) -> Option<&str> {
        // Disguise: the name of the person they show as.
        match crate::people_plus::disguise(user) {
            Some(other) => self.user_name_of(&other),
            None => self.user_name_of(user),
        }
    }

    fn user_name_of(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        self.touch(user);
        // LarpCord: the name this computer shows one of its accounts with.
        crate::larp::name(user)
            .or_else(|| crate::local_names::get(user))
            .or_else(|| self.users.get(&user).map(String::as_str))
    }

    /// A user's username, such as `ann`.
    pub fn username(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        crate::larp::username(user).or_else(|| self.usernames.get(&user).map(String::as_str))
    }

    /// A member's nickname in a server, when they set one: as they set it,
    /// to edit or put back, even when nothing of it shows
    /// ([`ready::blank_name`]); [`Self::name`] is the one to show.
    pub fn nickname(&self, guild: &str, user: &str) -> Option<&str> {
        match crate::people_plus::disguise(user) {
            Some(other) => self.nickname_of(guild, &other),
            None => self.nickname_of(guild, user),
        }
    }

    /// A member's nickname as Discord has it, whatever this computer shows
    /// in its place.
    pub fn discord_nickname(&self, guild: &str, user: &str) -> Option<&str> {
        let key = member_key(guild, user)?;
        self.nicknames.get(&key).map(String::as_str)
    }

    fn nickname_of(&self, guild: &str, user: &str) -> Option<&str> {
        let key = member_key(guild, user)?;
        crate::larp::name(key.1)
            .or_else(|| crate::local_names::get(key.1))
            .or_else(|| self.nicknames.get(&key).map(String::as_str))
    }

    pub fn name(&self, guild: &str, user: &str) -> Option<&str> {
        match crate::people_plus::disguise(user) {
            Some(other) => self.name_of(guild, &other),
            None => self.name_of(guild, user),
        }
    }

    fn name_of(&self, guild: &str, user: &str) -> Option<&str> {
        let user_id = id(user)?;
        self.touch(user_id);
        if let Some(local) = crate::larp::name(user_id).or_else(|| crate::local_names::get(user_id))
        {
            return Some(local);
        }
        id(guild)
            .and_then(|guild| self.nicknames.get(&(guild, user_id)))
            .filter(|nick| !ready::blank_name(nick))
            .or_else(|| self.users.get(&user_id))
            .map(String::as_str)
    }

    /// The address of the avatar Discord shows for a user: their server
    /// avatar in `guild`, else their own, else a default one.
    pub fn avatar(&self, guild: Option<&str>, user: &str) -> String {
        // LarpCord: the avatar this computer shows one of its accounts with.
        if let Some(larp) = crate::larp::avatar(user) {
            return larp;
        }
        // Disguise: the avatar of the person they show as; User PFP and
        // Edit Users: the one chosen here for them.
        let disguised = crate::people_plus::disguise(user);
        let user = disguised.as_deref().unwrap_or(user);
        if let Some(local) = crate::people_plus::avatar(user) {
            return local;
        }
        let user_id = id(user);
        if let Some(user_id) = user_id {
            self.touch(user_id);
        }
        if let Some(guild) = guild
            && let Some(hash) =
                member_key(guild, user).and_then(|key| self.member_avatars.get(&key))
        {
            return ready::member_avatar(guild, user, hash);
        }
        let hash = user_id.and_then(|user| self.avatars.get(&user));
        ready::avatar(user, hash.map(String::as_str))
    }

    /// Whether a user is one of Discord's own accounts.
    pub fn is_official(&self, user: &str) -> bool {
        id(user).is_some_and(|user| self.officials.contains(&user))
    }

    /// The server tag a user wears beside their name, if they do.
    pub fn server_tag(&self, user: &str) -> Option<&Tag> {
        let user = id(user)?;
        self.touch(user);
        self.tags.get(&user)
    }

    /// The address of the decoration a user wears around their avatar: the
    /// one they set for `guild` where they have one, else their own.
    pub fn decoration(&self, guild: Option<&str>, user: &str) -> Option<Arc<str>> {
        Some(self.collectible_picture(self.decoration_sku(guild, user)?))
    }

    /// The SKU behind [`Self::decoration`], which says when it changes
    /// without making the address.
    pub fn decoration_sku(&self, guild: Option<&str>, user: &str) -> Option<Id> {
        let user_id = id(user)?;
        self.touch(user_id);
        // LarpCord's decoration, then Local Decoration, which only this
        // window shows.
        if let Some(sku) =
            crate::larp::decoration(user_id).or_else(|| crate::local_look::decoration_for(user_id))
        {
            return Some(sku);
        }
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_decorations.get(&key))
            .or_else(|| self.decorations.get(&user_id))
            .copied()
    }

    fn collectible_picture(&self, sku: Id) -> Arc<str> {
        self.collectible_pictures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(sku)
            .or_insert_with(|| collectibles::picture(sku).into())
            .clone()
    }

    /// The nameplate a user equips, in `guild` or everywhere.
    pub fn nameplate(&self, guild: Option<&str>, user: &str) -> Option<Nameplate> {
        let plate = self.plate(guild, user)?;
        Some(plate.shown(self.collectible_picture(plate.sku)))
    }

    /// What [`Self::nameplate`] shows, which says when it changes without
    /// making the address.
    pub fn plate(&self, guild: Option<&str>, user: &str) -> Option<Plate> {
        let user_id = id(user)?;
        self.touch(user_id);
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_nameplates.get(&key))
            .or_else(|| self.nameplates.get(&user_id))
            .copied()
    }

    /// The display name style a user draws their name with, in `guild` or
    /// everywhere.
    pub fn style(&self, guild: Option<&str>, user: &str) -> Option<Style> {
        let user_id = id(user)?;
        self.touch(user_id);
        guild
            .and_then(|guild| member_key(guild, user))
            .and_then(|key| self.member_styles.get(&key))
            .or_else(|| self.styles.get(&user_id))
            .copied()
    }

    /// The avatar hash [`Self::avatar`] makes a user's address from outside
    /// servers; none for one who set none.
    pub fn avatar_hash(&self, user: &str) -> Option<&str> {
        let user = id(user)?;
        self.touch(user);
        self.avatars.get(&user).map(String::as_str)
    }

    /// Discord Markdown for BACKCORD: mentions, custom emoji and timestamps
    /// become text. Nothing says where the mentions are, so a person's or a
    /// role's name is escaped, as a channel's always is: `@_Ann_` is no
    /// italics to what reads the Markdown.
    pub fn render(&self, server: Option<&Server>, content: &str) -> String {
        self.render_tags(server, content, &[], true, |_, _, _| {})
    }

    /// [`Names::render`], with the users and roles the message mentions:
    /// each with the text it shows for them and where that text starts, each
    /// time, as Discord's client draws a mention where its tag was, and
    /// where `@everyone` or `@here` is.
    pub fn render_mentions(
        &self,
        server: Option<&Server>,
        content: &str,
    ) -> (String, Vec<Mention>) {
        self.render_mentions_among(server, content, &[])
    }

    /// [`Self::render_mentions`] for one of a message's several texts:
    /// `known` are the message's custom emoji, each its name and id, in
    /// order, so two of one name are told apart across them all.
    pub fn render_mentions_among(
        &self,
        server: Option<&Server>,
        content: &str,
        known: &[(String, String)],
    ) -> (String, Vec<Mention>) {
        let mut mentions: Vec<Mention> = Vec::new();
        let rendered = self.render_tags(server, content, known, false, |tag, at, text| {
            let target = if tag == "@everyone" || tag == "@here" {
                MentionTarget::Everyone
            } else if let Some(id) = tag.strip_prefix("@&") {
                if server.is_some_and(|server| server.role_names.contains_key(id)) {
                    MentionTarget::Role(id.to_owned())
                } else {
                    // One the server doesn't have is only its text.
                    MentionTarget::Tag(format!("<{tag}>"))
                }
            } else if tag.starts_with("@$") || tag.starts_with("id:") {
                // A game's profile, or one of the server's own pages.
                MentionTarget::Tag(format!("<{tag}>"))
            } else if let Some(id) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@')) {
                MentionTarget::User(id.to_owned())
            } else if let Some(time) = tag.strip_prefix("t:") {
                let (seconds, style) = time.split_once(':').unwrap_or((time, "f"));
                let (Ok(seconds), Some(style)) = (seconds.parse(), style.chars().next()) else {
                    return;
                };
                MentionTarget::Time { seconds, style }
            } else if let Some(command) = tag.strip_prefix('/') {
                let Some((name, id)) = command.rsplit_once(':') else {
                    return;
                };
                MentionTarget::Command(format!("{}:{}", name.trim(), id.trim()))
            } else if let Some(id) = tag.strip_prefix('#') {
                if server.is_some_and(|server| server.channel_name(id).is_some()) {
                    MentionTarget::Channel(id.to_owned())
                } else {
                    // One the server doesn't list shows as `#unknown`, and
                    // opens nothing.
                    MentionTarget::Tag(format!("<{tag}>"))
                }
            } else {
                return;
            };
            match mentions
                .iter_mut()
                .find(|known| known.target == target && known.text == text)
            {
                Some(known) => known.at.push(at),
                None => mentions.push(Mention {
                    text: text.to_owned(),
                    target,
                    at: vec![at],
                }),
            }
        });
        (rendered, mentions)
    }

    /// The people `content` mentions, outside code, who have no name known
    /// in `guild`: they show as the `<@id>` they're written as.
    pub(crate) fn unnamed(&self, guild: &str, content: &str) -> Vec<u64> {
        let mut found = Vec::new();
        read_tags(content, |part| {
            if let Part::Tag(tag) = part
                && let Some(user) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@'))
                && user.bytes().all(|byte| byte.is_ascii_digit())
                && let Some(known) = id(user)
                && self.name(guild, user).is_none()
            {
                found.push(known);
            }
            false
        });
        found
    }

    /// [`Names::render`], telling `rendered` of each tag shown as text: the
    /// tag, where its text starts and the text. `@everyone` and `@here` are
    /// tags of their own, as Discord's client finds them anywhere but after
    /// a backslash. With `escaped`, people's and roles' names have their
    /// Markdown's marks escaped.
    fn render_tags(
        &self,
        server: Option<&Server>,
        content: &str,
        known: &[(String, String)],
        escaped: bool,
        mut rendered_tag: impl FnMut(&str, usize, &str),
    ) -> String {
        let guild = server.map_or("", |server| server.id.as_str());
        let mut rendered = String::with_capacity(content.len());
        // The custom emoji so far, each once: another of one's name is told
        // from it by its place among them, as `:name~1:`.
        let mut emoji: Vec<(&str, &str)> = known
            .iter()
            .map(|(name, id)| (name.as_str(), id.as_str()))
            .collect();
        read_tags(content, |part| {
            let tag = match part {
                Part::Text(text) => {
                    push_text(&mut rendered, text, &mut rendered_tag);
                    return true;
                }
                Part::Code(code) => {
                    rendered.push_str(code);
                    return true;
                }
                Part::Tag(tag) => tag,
            };
            let text = if let Some((name, id, _)) = emoji_tag(tag) {
                // By the name it first came with.
                let first = emoji
                    .iter()
                    .find(|(_, known)| *known == id)
                    .map(|(name, _)| *name);
                let name = first.unwrap_or_else(|| {
                    emoji.push((name, id));
                    name
                });
                let alike = emoji.iter().filter(|(known, _)| *known == name);
                let place = alike.take_while(|(_, known)| *known != id).count();
                match place {
                    0 => format!(":{name}:"),
                    place => format!(":{name}~{place}:"),
                }
            } else if let Some(text) = self.tag(server, guild, tag) {
                if escaped && tag.starts_with('@') && text.contains(NAME_MARKS) {
                    escape_marks(&text)
                } else {
                    text
                }
            } else {
                return false;
            };
            rendered_tag(tag, rendered.len(), &text);
            rendered.push_str(&text);
            true
        });
        rendered
    }

    fn tag(&self, server: Option<&Server>, guild: &str, tag: &str) -> Option<String> {
        let digits = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
        if let Some(id) = tag.strip_prefix("@&") {
            digits(id).then(|| {
                let name = server.and_then(|server| server.role_names.get(id));
                let unknown = in_language("unknown-role", "ruolo sconosciuto");
                format!("@{}", name.map_or(unknown, String::as_str))
            })
        } else if let Some(game) = tag.strip_prefix("@$") {
            // A game's profile.
            digits(game).then(|| "@game".to_owned())
        } else if let Some(id) = tag.strip_prefix("@!").or_else(|| tag.strip_prefix('@')) {
            // Someone unknown stays as written, as in Discord's client.
            let name = digits(id).then(|| self.name(guild, id))??;
            Some(format!("@{name}"))
        } else if let Some(id) = tag.strip_prefix('#') {
            digits(id).then(|| {
                // Anyone who may start a thread names it, and the name
                // shows inside others' Markdown: it's escaped to show as
                // typed.
                let name = server.and_then(|server| server.channel_name(id));
                let unknown = in_language("unknown", "sconosciuto");
                format!("#{}", escape_markdown(name.unwrap_or(unknown)))
            })
        } else if let Some(time) = tag.strip_prefix("t:") {
            timestamp_tag(time)
        } else if let Some(command) = tag.strip_prefix('/') {
            // A slash command, with its subcommand and group, as
            // `</name sub:id>`: written as it's typed to run it.
            let (name, id) = command.rsplit_once(':')?;
            (digits(id) && !name.trim().is_empty()).then(|| format!("/{}", name.trim()))
        } else {
            // The server's own pages, as Discord's client names them.
            let page = tag
                .strip_prefix("id:")?
                .split(':')
                .next()
                .unwrap_or_default();
            match page {
                "customize" => Some(in_language("Channels & Roles", "Canali e ruoli")),
                "browse" => Some(in_language("Browse Channels", "Sfoglia i canali")),
                "guide" => Some(in_language("Server Guide", "Guida del server")),
                "linked-roles" => Some(in_language("Linked Roles", "Ruoli collegati")),
                _ => None,
            }
            .map(str::to_owned)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_member_who_rejoined_has_no_join_time_to_be_new_by() {
        let mut names = Names::default();
        let member = |user: &str, flags: u64| {
            json!({"user": {"id": user, "username": user},
                   "joined_at": "2026-11-18T12:00:00.000000+00:00", "flags": flags})
        };
        names.learn_member("10", &member("1", 0));
        names.learn_member("10", &member("2", 1));
        assert!(names.joined_at("10", "1").is_some());
        assert_eq!(names.joined_at("10", "2"), None, "DID_REJOIN");
    }

    #[test]
    fn a_member_flagged_is_guest_is_a_guest_until_a_member_object_says_otherwise() {
        let mut names = Names::default();
        let member = |flags: Option<u64>| {
            let mut member = json!({"user": {"id": "2", "username": "bo"}});
            if let Some(flags) = flags {
                member["flags"] = json!(flags);
            }
            member
        };
        names.learn_member("10", &member(Some(1 << 4 | 1)));
        assert!(names.is_guest("10", "2") && !names.is_guest("11", "2"));
        // A member object without flags says nothing.
        names.learn_member("10", &member(None));
        assert!(names.is_guest("10", "2"));
        names.learn_member("10", &member(Some(0)));
        assert!(!names.is_guest("10", "2"));
        names.learn_member("10", &member(Some(1 << 4)));
        names.forget_member("10", "2");
        assert!(!names.is_guest("10", "2"));
    }

    #[test]
    fn learns_the_author_a_reply_quotes() {
        let mut names = Names::default();
        names.learn_message(
            None,
            &json!({
                "id": "1", "type": 19, "author": {"id": "1", "username": "me"},
                "referenced_message": {
                    "id": "9", "author": {"id": "2", "username": "ann", "avatar": "abc"},
                    "content": "hello",
                },
            }),
        );
        assert!(
            names
                .avatar(None, "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
    }

    #[test]
    fn someone_new_posting_keeps_the_names_version() {
        let mut names = Names::default();
        let post = |nick: Option<&str>| {
            json!({
                "author": {"id": "7", "username": "ann", "global_name": "Ann", "avatar": "a"},
                "member": {"roles": ["30"], "nick": nick},
                "mentions": [{"id": "8", "username": "bo", "member": {"roles": ["31"]}}],
            })
        };
        names.learn_message(Some("10"), &post(None));
        assert_eq!(names.version(), 0);
        assert_eq!(names.roles("10", "7"), ["30"]);
        assert_eq!(names.roles("10", "8"), ["31"]);
        names.learn_message(Some("10"), &post(None));
        assert_eq!(names.version(), 0);
        // What they're shown by changing does.
        names.learn_message(Some("10"), &post(Some("Annie")));
        assert_eq!(names.version(), 1);
        assert_eq!(names.name("10", "7"), Some("Annie"));
    }

    #[test]
    fn larpcord_shows_an_own_account_by_its_look_everywhere_names_go() {
        let mut names = Names::default();
        names.learn_user(
            &json!({"id": "9301", "username": "me", "global_name": "Me", "avatar": "m"}),
        );
        let before = names.version();
        crate::larp::set(vec![(
            "9301".into(),
            crate::larp::Look {
                name: Some("Larp Lord".into()),
                username: Some("larp_lord".into()),
                avatar: Some("https://example.com/lord.png".into()),
                decoration: None,
            },
        )]);
        assert_ne!(names.version(), before, "what showed is out of date");
        assert_eq!(names.user_name("9301"), Some("Larp Lord"));
        assert_eq!(names.name("10", "9301"), Some("Larp Lord"));
        assert_eq!(names.username("9301"), Some("larp_lord"));
        assert_eq!(
            names.avatar(Some("10"), "9301"),
            "https://example.com/lord.png"
        );
        crate::larp::set(Vec::new());
        assert_eq!(names.user_name("9301"), Some("Me"));
        assert!(names.avatar(None, "9301").contains("/avatars/9301/m"));
    }

    #[test]
    fn disguise_and_local_avatars_change_what_names_give() {
        use crate::people_plus as plus;
        let mut names = Names::default();
        names.learn_user(
            &json!({"id": "9201", "username": "ann", "global_name": "Ann", "avatar": "a"}),
        );
        names.learn_user(
            &json!({"id": "9202", "username": "bob", "global_name": "Bob", "avatar": "b"}),
        );
        plus::set_on(true, true, true, true, false);
        let before = names.version();
        plus::DISGUISES.set("9201", "9202");
        assert_ne!(names.version(), before, "what showed is out of date");
        assert_eq!(names.user_name("9201"), Some("Bob"));
        assert_eq!(names.name("10", "9201"), Some("Bob"));
        assert!(names.avatar(None, "9201").contains("/avatars/9202/b"));
        plus::DISGUISES.set("9201", "");
        assert_eq!(names.user_name("9201"), Some("Ann"));
        plus::AVATARS.set("9201", "https://i.imgur.com/ann.gif");
        assert_eq!(
            names.avatar(Some("10"), "9201"),
            "https://i.imgur.com/ann.gif"
        );
        plus::AVATARS.set("9201", "");
        assert!(names.avatar(None, "9201").contains("/avatars/9201/a"));
    }

    #[test]
    fn prefers_server_avatars() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "ann", "avatar": "abc"}));
        names.learn_member("10", &json!({"user_id": "2", "avatar": "def"}));
        assert!(
            names
                .avatar(None, "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        assert!(
            names
                .avatar(Some("10"), "2")
                .ends_with("/guilds/10/users/2/avatars/def.webp?size=128")
        );
        assert!(
            names
                .avatar(Some("11"), "2")
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        // A mention without the avatar keeps it; null removes it.
        names.learn_user(&json!({"id": "2", "username": "ann"}));
        assert!(names.avatar(None, "2").contains("/avatars/2/"));
        names.learn_user(&json!({"id": "2", "username": "ann", "avatar": null}));
        assert!(names.avatar(None, "2").contains("/embed/avatars/"));
    }

    /// A name's own marks were read as italics where the text goes without
    /// its mentions' places, such as a notification's: "@_Ann_" lost them.
    #[test]
    fn a_names_marks_are_escaped_where_no_mention_says_its_place() {
        let mut names = Names::default();
        names.learn_message(
            None,
            &json!({"author": {"id": "2", "username": "ann", "global_name": "_Ann_"}}),
        );
        assert_eq!(names.render(None, "hi <@2>"), "hi @\\_Ann\\_");
        assert_eq!(names.render_mentions(None, "hi <@2>").0, "hi @_Ann_");
    }

    #[test]
    fn a_servers_version_changes_with_its_members_and_users_alone() {
        let mut names = Names::default();
        names.learn_member(
            "1",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "Sam"}),
        );
        names.learn_member(
            "2",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "Sammy"}),
        );
        let (one, two) = (names.version_in("1"), names.version_in("2"));
        names.learn_member(
            "2",
            &json!({"user": {"id": "5", "username": "sam"}, "nick": "S"}),
        );
        assert_eq!(names.version_in("1"), one, "another server's nickname");
        assert!(names.version_in("2") > two, "its own");
        let (one, dm) = (names.version_in("1"), names.version_in(""));
        names.learn_user(&json!({"id": "5", "username": "sam", "global_name": "Samuel"}));
        assert!(
            names.version_in("1") > one,
            "a user's own name shows everywhere"
        );
        assert!(names.version_in("") > dm, "in DMs too");
        names.forget_member("1", "5");
        assert!(names.version_in("1") > one + 1, "one who left");
    }

    #[test]
    fn the_version_changes_only_with_what_names_show() {
        let mut names = Names::default();
        let ann = json!({"id": "2", "username": "ann", "avatar": "abc"});
        names.learn_user(&ann);
        let learned = names.version();
        assert_eq!(learned, 0, "someone new changes nothing shown");
        names.learn_user(&ann);
        names.learn_member("10", &json!({"user": ann, "nick": null, "roles": []}));
        let member = names.version();
        assert!(
            member > learned,
            "a server profile, though without a nickname"
        );
        names.learn_member("10", &json!({"user": ann, "nick": null, "roles": []}));
        assert_eq!(names.version(), member, "the same again");
        names.learn_member("10", &json!({"user_id": "2", "nick": "Annie", "roles": []}));
        assert!(names.version() > member, "a nickname");
    }

    #[test]
    fn learns_decorations_nameplates_and_styles_and_keeps_them_over_partial_users() {
        let mut names = Names::default();
        let ann = json!({
            "id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a_x", "sku_id": "77", "expires_at": null},
            "collectibles": {"nameplate": {"sku_id": "88", "asset": "nameplates/x/",
                                           "label": "X", "palette": "teal"}},
            "display_name_styles": {"font_id": 3, "effect_id": 2, "colors": [16711680, 255]},
        });
        names.learn_user(&ann);
        assert!(
            names
                .decoration(None, "2")
                .unwrap()
                .ends_with("/collectibles-shop/77/static")
        );
        let plate = names.nameplate(None, "2").unwrap();
        assert_eq!(plate.colors, Some([0x086460, 0x7deed7]));
        assert!(plate.picture.ends_with("/collectibles-shop/88/static"));
        let style = names.style(None, "2").unwrap();
        assert_eq!((style.font, style.effect), (3, 2));
        assert_eq!(style.colors(), [0xff0000, 0x0000ff]);
        assert_eq!(names.decoration(None, "3"), None);
        // A partial user, such as a mention in a message, says nothing.
        names.learn_user(&json!({"id": "2", "username": "ann"}));
        assert!(names.decoration(None, "2").is_some() && names.nameplate(None, "2").is_some());
        assert!(names.style(None, "2").is_some());
        // They survive being saved and restored.
        let saved = serde_json::to_string(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_str(&saved).unwrap());
        assert_eq!(restored.decoration(None, "2"), names.decoration(None, "2"));
        assert_eq!(restored.nameplate(None, "2"), names.nameplate(None, "2"));
        assert_eq!(restored.style(None, "2"), names.style(None, "2"));
        // Null takes them off; so does no nameplate among the collectibles.
        names.learn_user(
            &json!({"id": "2", "username": "ann", "avatar_decoration_data": null,
            "collectibles": {}, "display_name_styles": null}),
        );
        assert_eq!(names.decoration(None, "2"), None);
        assert_eq!(names.nameplate(None, "2"), None);
        assert_eq!(names.style(None, "2"), None);
    }

    /// What's saved between two whole saves: the people learned since, and
    /// what went of them.
    #[test]
    fn those_seen_since_a_save_renew_it() {
        let mut names = Names::default();
        let ann = |nick: Option<&str>, avatar: Option<&str>| {
            json!({"user": {"id": "2", "username": "ann", "avatar": avatar},
                "nick": nick, "roles": ["30"]})
        };
        names.learn_member("10", &ann(Some("Annie"), Some("a")));
        names.learn_member(
            "10",
            &json!({"user": {"id": "3", "username": "bob"},
            "nick": "Bobby", "roles": ["30"]}),
        );
        names.learn_member(
            "10",
            &json!({"user": {"id": "4", "username": "cid"},
            "nick": "Cid", "roles": []}),
        );
        let whole = serde_json::to_string(&names.saving()).unwrap();
        let ticks = names.ticks();
        assert!(names.seen_since(ticks).is_empty());

        // Someone changed, someone left and someone is new.
        names.learn_member("10", &ann(None, None));
        names.forget_member("10", "4");
        names.learn_user(&json!({"id": "5", "username": "dan", "bot": true}));
        let people = names.seen_since(ticks);
        assert_eq!(people, HashSet::from([2, 4, 5]));
        let names = RwLock::new(names);
        let latest =
            serde_json::to_string(&Names::saving_people(&names, Some(people.clone()))).unwrap();
        assert!(!latest.contains("Bobby"), "only theirs");

        let mut saved: SavedNames = serde_json::from_str(&whole).unwrap();
        let people: Vec<u64> = people.into_iter().collect();
        saved.renew(&people, serde_json::from_str(&latest).unwrap());
        let restored = Names::restore(saved);
        let names = names.into_inner().unwrap();
        for user in ["2", "3", "4", "5"] {
            assert_eq!(restored.name("10", user), names.name("10", user), "{user}");
            assert_eq!(restored.roles("10", user), names.roles("10", user));
        }
        assert_eq!(restored.avatars, names.avatars);
        assert_eq!(restored.members, names.members);
        assert_eq!(restored.bots, names.bots);
    }

    #[test]
    fn what_a_member_equips_for_a_server_wins_there_alone() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a", "sku_id": "77"},
            "display_name_styles": {"font_id": 11, "effect_id": 1, "colors": [1]}}));
        names.learn_member(
            "10",
            &json!({"user": {"id": "2", "username": "ann"}, "roles": [],
            "avatar_decoration_data": {"asset": "b", "sku_id": "78"},
            "collectibles": {"nameplate": {"sku_id": "90", "palette": "sky"}},
            "display_name_styles": {"font_id": 4, "effect_id": 3, "colors": [2]}}),
        );
        let ends = |url: Option<Arc<str>>, sku: &str| {
            url.is_some_and(|url| url.ends_with(&format!("/collectibles-shop/{sku}/static")))
        };
        assert!(
            ends(names.decoration(Some("10"), "2"), "78"),
            "the server's"
        );
        assert!(
            ends(names.decoration(Some("11"), "2"), "77"),
            "elsewhere, their own"
        );
        assert!(ends(names.decoration(None, "2"), "77"));
        assert_eq!(
            names.nameplate(Some("10"), "2").unwrap().colors,
            Some([0x0080b7, 0x56ccff])
        );
        assert_eq!(names.nameplate(Some("11"), "2"), None);
        assert_eq!(names.style(Some("10"), "2").unwrap().font, 4);
        assert_eq!(names.style(None, "2").unwrap().font, 11);
        // A member object that leaves them out changes nothing; null takes
        // the server's off, so their own show again.
        names.learn_member("10", &json!({"user_id": "2", "roles": []}));
        assert!(ends(names.decoration(Some("10"), "2"), "78"));
        let saved = serde_json::to_string(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_str(&saved).unwrap());
        assert!(ends(restored.decoration(Some("10"), "2"), "78"));
        assert_eq!(
            restored.style(Some("10"), "2"),
            names.style(Some("10"), "2")
        );
        names.learn_member(
            "10",
            &json!({"user_id": "2", "roles": [],
            "avatar_decoration_data": null, "display_name_styles": null}),
        );
        assert!(ends(names.decoration(Some("10"), "2"), "77"));
        assert_eq!(names.style(Some("10"), "2").unwrap().font, 11);
        names.forget_member("10", "2");
        assert_eq!(names.nameplate(Some("10"), "2"), None);
    }

    /// Members with the same roles hold one list, also once read back, and a
    /// list nobody has any more goes in time.
    #[test]
    fn members_with_the_same_roles_share_one_list() {
        let mut names = Names::default();
        let member = |user: &str, roles: &[&str]| json!({"user": {"id": user}, "roles": roles});
        names.learn_member("10", &member("1", &["5", "6"]));
        names.learn_member("10", &member("2", &["5", "6"]));
        names.learn_member("10", &member("3", &["5"]));
        let shared = |names: &Names| {
            Arc::ptr_eq(
                &names.shared_roles("10", "1").unwrap(),
                &names.shared_roles("10", "2").unwrap(),
            )
        };
        assert!(shared(&names));
        assert_eq!(names.role_lists.len(), 2);
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let read = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert!(shared(&read));
        assert_eq!(read.roles("10", "3"), ["5"]);
        for n in 0..SPARE_ROLE_LISTS * 2 {
            names.learn_member("10", &member("3", &[n.to_string().as_str()]));
        }
        assert!(names.role_lists.len() <= names.roles.len() + SPARE_ROLE_LISTS + 1);
        assert!(shared(&names));
    }

    #[test]
    fn forgets_those_learned_longest_ago_once_there_are_too_many() {
        let mut names = Names::default();
        let person = |n: usize| json!({"id": n.to_string(), "username": format!("p{n}")});
        names.learn_member(
            "10",
            &json!({"user": person(0), "nick": "Zero", "roles": []}),
        );
        names.learn_user(&person(1));
        for n in 2..=KEPT_PEOPLE {
            names.learn_user(&person(n));
            if n == KEPT_PEOPLE / 2 {
                // Shown, as in a member list, so kept.
                assert_eq!(names.name("10", "0"), Some("Zero"));
            }
        }
        let version = names.version();
        names.learn_user(&person(KEPT_PEOPLE + 1));
        assert_eq!(names.version(), version, "what was shown with them stays");
        assert!(names.seen.len() <= KEPT_PEOPLE * 3 / 4 + 1);
        assert_eq!(names.user_name("1"), None, "learned first");
        assert_eq!(names.name("10", "0"), Some("Zero"));
        assert!(names.knows_member("10", "0"));
        assert!(names.user_name(&KEPT_PEOPLE.to_string()).is_some());
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert_eq!(restored.users.len(), names.users.len());
    }

    #[test]
    fn knows_bots_from_any_full_user_object_and_keeps_them() {
        let mut names = Names::default();
        names.learn_user(&json!({"id": "2", "username": "helper", "bot": true}));
        names.learn_user(&json!({"id": "3", "username": "ann"}));
        // A partial user object says nothing of it.
        names.learn_member("10", &json!({"user": {"id": "2"}, "roles": []}));
        assert!(names.is_bot("2"));
        assert!(!names.is_bot("3"));
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert!(restored.is_bot("2"));
        names.learn_user(&json!({"id": "2", "username": "helper", "bot": false}));
        assert!(!names.is_bot("2"));
    }

    #[test]
    fn learns_server_tags_and_keeps_them_across_partial_objects() {
        let mut names = Names::default();
        let wears = |enabled: bool| {
            json!({"id": "2", "username": "ann", "primary_guild": {
                "identity_guild_id": "10", "identity_enabled": enabled,
                "tag": "CODE", "badge": "abc123"}})
        };
        names.learn_user(&wears(true));
        let tag = names.server_tag("2").unwrap();
        assert_eq!(&*tag.text, "CODE");
        assert_eq!(tag.guild, NonZeroU64::new(10), "its card opens its server");
        assert!(
            tag.badge
                .as_deref()
                .unwrap()
                .ends_with("/clan-badges/10/abc123.png?size=32")
        );
        assert_eq!(names.server_tag("3"), None);

        // A partial user object, as a mention's, says nothing of it.
        names.learn_user(&json!({"id": "2"}));
        assert!(names.server_tag("2").is_some());

        // It survives a restart.
        let saved = serde_json::to_vec(&names.saving()).unwrap();
        let restored = Names::restore(serde_json::from_slice(&saved).unwrap());
        assert_eq!(restored.server_tag("2"), names.server_tag("2"));
        // Names saved before tags kept their server still show them, without
        // it, until the next user objects bring it.
        let earlier = json!({
            "users": [], "nicknames": [], "members": [], "avatars": [],
            "member_avatars": [], "roles": [], "tags": [["2", "CODE", null]]});
        let mut restored = Names::restore(serde_json::from_value(earlier).unwrap());
        let old = restored.server_tag("2").expect("an older saved tag");
        assert_eq!((&*old.text, old.guild), ("CODE", None));
        restored.learn_user(&wears(true));
        assert_eq!(restored.server_tag("2"), names.server_tag("2"));

        // Leaving it off, or taking it away, removes it, and redraws them.
        let version = names.version();
        names.learn_user(&wears(false));
        assert_eq!(names.server_tag("2"), None);
        assert!(names.version() > version);
        names.learn_user(&wears(true));
        names.learn_user(&json!({"id": "2", "primary_guild": null}));
        assert_eq!(names.server_tag("2"), None);

        // Nor does one who hasn't taken up their server's changed tag wear it.
        names.learn_user(&wears(true));
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": null, "tag": "OLD"}}));
        assert_eq!(names.server_tag("2"), None);

        // A server without a badge, or one with no text, shows as it can.
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": true, "tag": "AB", "badge": null}}));
        assert_eq!(names.server_tag("2").unwrap().badge, None);
        names.learn_user(&json!({"id": "2", "primary_guild": {
            "identity_guild_id": "10", "identity_enabled": true, "tag": " "}}));
        assert_eq!(names.server_tag("2"), None);
    }

    #[test]
    fn a_nickname_that_draws_nothing_gives_way_to_their_name() {
        let post = json!({
            "id": "5", "channel_id": "11", "type": 0, "content": "hi",
            "author": {"id": "2", "username": "ann"},
            "member": {"nick": "\u{3164}", "roles": []},
        });
        assert_eq!(parse(&post).unwrap().author, "ann");
        let mut names = Names::default();
        names.learn_member(
            "10",
            &json!({"nick": "\u{3164}", "roles": [], "user": {"id": "2", "username": "ann"}}),
        );
        assert_eq!(names.name("10", "2"), Some("ann"));
        assert_eq!(names.nickname("10", "2"), Some("\u{3164}"), "to edit it");
    }

    #[test]
    fn learns_roles_for_name_colours() {
        let mut names = Names::default();
        names.learn_member("10", &json!({"user_id": "2", "roles": ["30", "31"]}));
        let server = Server {
            id: "10".into(),
            role_colors: HashMap::from([
                ("30".into(), (1, 0x3498db)),
                ("31".into(), (2, 0xe91e63)),
            ])
            .into(),
            ..Default::default()
        };
        assert_eq!(
            server.color(names.roles("10", "2")),
            Some(0xe91e63),
            "the highest role's"
        );
        names.learn_member("10", &json!({"user_id": "2", "nick": "Annie"}));
        assert_eq!(
            names.roles("10", "2"),
            ["30", "31"],
            "kept when a member object leaves them out"
        );
        assert!(names.roles("11", "2").is_empty());
    }

    #[test]
    fn mentions_call_on_this_account_as_discord_highlights_them() {
        let me = "1";
        let message = |extra: Value| {
            let mut value = json!({"id": "500", "channel_id": "11", "type": 0,
                "author": {"id": "2", "username": "bob"}, "content": "hi"});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            parse(&value).unwrap()
        };
        let server = ServerMarks {
            roles: vec!["30".into()],
            ..Default::default()
        };
        let pings = |extra: Value| message(extra).mentions_me(me, Some(&server));
        assert!(!pings(json!({})));
        assert!(pings(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        assert!(!pings(
            json!({"mentions": [{"id": "3", "username": "carol"}]})
        ));
        assert!(pings(json!({"mention_roles": ["30"]})), "Alice's role");
        assert!(!pings(json!({"mention_roles": ["31"]})));
        assert!(pings(json!({"mention_everyone": true})));
        let reply = |author: &str| {
            json!({"type": 19, "referenced_message": {"id": "400",
                "author": {"id": author, "username": "someone"}, "content": "plan"}})
        };
        assert!(pings(reply("1")), "a reply to Alice, pinging her or not");
        assert!(!pings(reply("3")));
        // A reply to her calls on her, as Discord tints it, when it pings her
        // (which lists her in `mentions`), and not when its ping is off.
        let names = |extra: Value| message(extra).names_me(me, Some(&server));
        let ping = |content: &str| {
            let mut value = reply("1");
            value["mentions"] = json!([{"id": "1", "username": "alice"}]);
            value["content"] = json!(content);
            value
        };
        assert!(!names(reply("1")));
        assert!(names(ping("sure")), "a ping reply");
        assert!(names(ping("sure <@1>")));
        assert!(names(ping("sure <@!1>")));
        assert!(names(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        assert!(message(ping("sure")).replies_to(me));
        assert!(!message(reply("3")).replies_to(me));

        // Her settings can quiet @everyone and roles, but not her name.
        let quiet = ServerMarks {
            suppress_everyone: true,
            suppress_roles: true,
            ..server.clone()
        };
        let quieted = |extra: Value| message(extra).mentions_me(me, Some(&quiet));
        assert!(!quieted(json!({"mention_everyone": true})));
        assert!(!quieted(json!({"mention_roles": ["30"]})));
        assert!(quieted(
            json!({"mentions": [{"id": "1", "username": "alice"}]})
        ));
        // Her own messages don't call on her.
        let own = message(json!({"author": {"id": "1", "username": "alice"},
            "mention_everyone": true}));
        assert!(!own.mentions_me(me, Some(&server)));
        // A DM has no server: @everyone means nothing there.
        assert!(!message(json!({"mention_everyone": true})).mentions_me(me, None));
    }

    #[test]
    fn discords_own_account_is_official_until_a_user_says_otherwise() {
        assert!(is_official(&json!({"id": "1", "system": true})));
        assert!(is_official(&json!({"id": "1", "public_flags": 1 << 12})));
        assert!(!is_official(&json!({"id": "1", "public_flags": 64})));
        let mut names = Names::default();
        names.learn_user(&json!({"id": "1", "username": "Discord", "system": true}));
        assert!(names.is_official("1"));
        // A partial user object says nothing of it.
        names.learn_user(&json!({"id": "1"}));
        assert!(names.is_official("1"));
        names.learn_user(&json!({"id": "1", "public_flags": 0}));
        assert!(!names.is_official("1"));
        assert!(!names.is_official("2"));
    }
}
