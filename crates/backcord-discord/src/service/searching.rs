//! Searching messages as Discord's search box does, waiting while Discord
//! indexes what's searched.

use super::*;

/// Messages a search found: one page, and how many it found in all.
#[derive(Debug, Default)]
pub struct Found {
    pub total: u32,
    pub messages: Vec<Message>,
    /// Discord is still indexing older messages, so it may find more
    /// later: its `doing_deep_historical_index`.
    pub indexing_older: bool,
    /// The words it was asked to find, its `content`.
    pub words: String,
    /// The threads its messages are in, as Discord sends them with it: each
    /// one's id, name and channel.
    pub threads: Vec<(String, String, Option<String>)>,
}

/// What a search came to: messages, or Discord still indexing what it
/// searches after the client would have stopped asking.
#[derive(Debug)]
pub enum Searched {
    Found(Found),
    Indexing,
}

/// How many times a search asks again while Discord indexes what it
/// searches, as its client does, and how long it waits when Discord
/// doesn't say; and the longest it waits for one try whatever Discord says.
const SEARCH_ATTEMPTS: u32 = 5;
pub(super) const SEARCH_RETRY: Duration = Duration::from_secs(5);
const SEARCH_RETRY_MOST: Duration = Duration::from_secs(60);

/// What a search's text is checked against: see [`Service::search_query`].
/// Without `people`, it notes who's named and takes them all, to look them
/// up before reading the text again.
struct Lookup {
    server: bool,
    channels: Vec<(String, String)>,
    me: Option<String>,
    people: Option<HashMap<search::Who, Option<String>>>,
    asked: std::cell::RefCell<Vec<search::Who>>,
}

impl search::Context for Lookup {
    fn has_channels(&self) -> bool {
        self.server
    }

    fn channels_named(&self, name: &str) -> Vec<String> {
        self.channels
            .iter()
            .filter(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .collect()
    }

    fn person(&self, who: &search::Who) -> Option<String> {
        if *who == search::Who::Me {
            return self.me.clone();
        }
        match &self.people {
            Some(people) => people.get(who).cloned().flatten(),
            None => {
                let mut asked = self.asked.borrow_mut();
                if !asked.contains(who) {
                    asked.push(who.clone());
                }
                Some(String::new())
            }
        }
    }
}

/// The longest a search waits in all while Discord indexes what it
/// searches, asking again as often as Discord says.
const SEARCH_PATIENCE: Duration = Duration::from_secs(30);

/// How long to wait before searching again, as Discord's answer that it's
/// still indexing asks, or `None` once that would wait past
/// [`SEARCH_PATIENCE`] in all.
pub(super) fn index_wait(answer: &Value, waited: &mut Duration) -> Option<Duration> {
    let wait = answer["retry_after"].as_f64().unwrap_or(1.0);
    let wait = crate::limits::sent_seconds(wait, Duration::from_millis(500), SEARCH_PATIENCE);
    *waited += wait;
    (*waited <= SEARCH_PATIENCE).then_some(wait)
}

impl Discord {
    /// A page of the messages a search finds, in `sort`'s order, from the
    /// `offset`th: in the DM `channel` with [`PRIVATE`], or across a
    /// server. `text` is what the search box took, filters and all, read as
    /// [`search::Query`] reads it. Discord indexes a DM or a server the
    /// first time it's searched and answers that it is, after which this
    /// calls `indexing` and asks again, as often and as long as Discord's
    /// client does.
    pub async fn search(
        &self,
        guild: &str,
        channel: Option<&str>,
        text: &str,
        sort: search::Sort,
        offset: u32,
        indexing: &(dyn Fn() + Send + Sync),
    ) -> Result<Searched> {
        let in_server = server(guild);
        let channel = match (in_server, channel) {
            (Some(_), _) => "",
            (None, Some(channel)) => channel,
            (None, None) => bail!("BACKCORD can't tell which DM to search."),
        };
        let params = self.search_query(guild, text).await.params();
        if params.is_empty() {
            bail!("Type something to search for.");
        }
        let words = params
            .iter()
            .find(|(name, _)| *name == "content")
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let mut attempts = 0;
        loop {
            let answer = self
                .api
                .search(in_server, channel, &params, sort, offset, attempts)
                .await?;
            let mut answer = match answer {
                crate::api::Searched::Page(answer) => answer,
                crate::api::Searched::Indexing(seconds) => {
                    attempts += 1;
                    if attempts > SEARCH_ATTEMPTS {
                        return Ok(Searched::Indexing);
                    }
                    indexing();
                    let wait = seconds
                        .filter(|seconds| *seconds > 0)
                        .map_or(SEARCH_RETRY, Duration::from_secs);
                    // Asked before then it says the same, and the tries run out.
                    if wait > SEARCH_RETRY_MOST {
                        return Ok(Searched::Indexing);
                    }
                    tokio::time::sleep(wait).await;
                    continue;
                }
            };
            let threads = answer["threads"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|thread| {
                    Some((
                        thread["id"].as_str()?.to_owned(),
                        thread["name"].as_str()?.to_owned(),
                        thread["parent_id"].as_str().map(str::to_owned),
                    ))
                })
                .collect();
            let serde_json::Value::Array(pages) = answer["messages"].take() else {
                bail!("could not understand Discord's answer");
            };
            // Each result came with the messages around it, which Discord
            // no longer sends; the first is the one found.
            let values: Vec<_> = pages
                .into_iter()
                .filter_map(|mut page| page.get_mut(0).map(serde_json::Value::take))
                .collect();
            return Ok(Searched::Found(Found {
                total: answer["total_results"].as_u64().unwrap_or_default() as u32,
                indexing_older: answer["doing_deep_historical_index"]
                    .as_bool()
                    .unwrap_or_default(),
                words,
                threads,
                messages: self.learn_authors(guild, &values).await,
            }));
        }
    }

    /// Reads a search's text against what BACKCORD knows here, as Discord's
    /// box checks it: a server's channels and threads by name, and people
    /// by username, those BACKCORD doesn't know looked for among the
    /// server's members.
    async fn search_query(&self, guild: &str, text: &str) -> search::Query {
        let mut lookup = self.lookup(guild);
        let now = chrono::Local::now();
        search::Query::parse(text, &lookup, &now);
        let mut people = HashMap::new();
        for who in lookup.asked.take() {
            let user = self.person_called(guild, &who).await;
            people.insert(who, user);
        }
        lookup.people = Some(people);
        search::Query::parse(text, &lookup, &now)
    }

    /// Looks for what a search box's `text` asks among the messages kept on
    /// this computer of `channels`, by id, which are all of `guild` (or DMs):
    /// what it found, and the words it looked for. It asks Discord nothing:
    /// someone it doesn't know wrote none of them. `held` is the texts of files
    /// to look through too; `shows` and `stop` are [`cache::search_kept`]'s. It reads the disk, so it's called off the
    /// async threads.
    pub fn search_kept(
        &self,
        guild: &str,
        channels: &[String],
        (text, held): (&str, cache::Held),
        sort: search::Sort,
        shows: impl Fn(&Message) -> bool,
        stop: impl Fn() -> bool,
    ) -> Option<(cache::KeptFound, String)> {
        let mut lookup = self.lookup(guild);
        let now = chrono::Local::now();
        search::Query::parse(text, &lookup, &now);
        let mut people = HashMap::new();
        for who in lookup.asked.take() {
            let user = match &who {
                search::Who::Username(name) | search::Who::Tag(name, _) => {
                    self.read_names().user_called(name)
                }
                search::Who::Me => lookup.me.clone(),
                search::Who::Id(id) => Some(id.clone()),
            };
            // Nobody has this id. Without one, the name would be a word.
            people.insert(who, Some(user.unwrap_or_else(|| "0".to_owned())));
        }
        lookup.people = Some(people);
        let params = search::Query::parse(text, &lookup, &now).params();
        if params.is_empty() {
            return Some(Default::default());
        }
        let words = params
            .iter()
            .find(|(name, _)| *name == "content")
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let query = cache::KeptQuery::new(params).with_files(held);
        let found = cache::search_kept(channels, &query, sort, shows, stop)?;
        Some((found, words))
    }

    /// What a search's text is checked against in `guild`, its people yet to
    /// look up.
    fn lookup(&self, guild: &str) -> Lookup {
        let in_server = server(guild);
        let channels = in_server
            .and_then(|guild| {
                let snapshot = self.snapshots.borrow();
                let server = snapshot.servers.iter().find(|server| server.id == guild)?;
                let channels = server
                    .text_channels
                    .iter()
                    .chain(&server.voice_channels)
                    .chain(&server.threads);
                Some(
                    channels
                        .map(|channel| (channel.name.clone(), channel.id.clone()))
                        .collect(),
                )
            })
            .unwrap_or_default();
        Lookup {
            server: in_server.is_some(),
            channels,
            me: self.snapshots.borrow().user_id.clone(),
            people: None,
            asked: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// The user a search's `from:` or `mentions:` names by username: one
    /// BACKCORD knows, or in a server, a member Discord finds by it.
    async fn person_called(&self, guild: &str, who: &search::Who) -> Option<String> {
        let name = match who {
            search::Who::Username(name) | search::Who::Tag(name, _) => name,
            search::Who::Me => return self.snapshots.borrow().user_id.clone(),
            search::Who::Id(id) => return Some(id.clone()),
        };
        if let Some(user) = self.read_names().user_called(name) {
            return Some(user);
        }
        let found = self.search_members(server(guild)?, name).await.ok()?;
        let names = self.read_names();
        found.into_iter().find(|user| {
            names
                .username(user)
                .is_some_and(|known| known.eq_ignore_ascii_case(name))
        })
    }
}
