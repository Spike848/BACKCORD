//! Mentioning people, roles and channels from the composer: the `@` or `#` word
//! being typed, who or what it may mean, and the message text that mentions
//! them on its network.

use std::ops::Range;

/// Someone or something a message can mention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// What follows the `@` in the composer.
    pub name: String,
    /// What else names them: a Discord username or a Matrix user id.
    pub username: Option<String>,
    /// How a message says it on its network, such as `<@20>` on Discord.
    pub mention: String,
    /// The address of their avatar; see [`crate::chat::DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The RGB colour of the name.
    pub color: Option<u32>,
    /// A role or a group such as @everyone, or a channel, rather than a person.
    pub group: bool,
    /// A channel, which `#` mentions rather than `@`.
    pub channel: bool,
    /// A voice channel.
    pub voice: bool,
}

impl Candidate {
    /// What the composer writes before the name: `#` for a channel, else `@`.
    pub fn sigil(&self) -> char {
        if self.channel { '#' } else { '@' }
    }
}

/// Someone or something a message mentions, as the message shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mentioned {
    /// The text in the message, such as `@Bob`.
    pub text: String,
    pub target: Target,
    /// The RGB colour of the role, or of the person's name.
    pub color: Option<u32>,
    /// Where the text starts in the message's body, a byte offset each time
    /// it mentions them.
    pub at: Vec<usize>,
}

/// Who a mention points at: a user, by Discord or Matrix id, a Discord role,
/// a channel, by room id, or everyone, as Discord's `@everyone` and `@here` do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    User(String),
    Role(String),
    Channel(String),
    Everyone,
    /// A Discord timestamp, `<t:SECONDS:STYLE>`: written again each time
    /// its message is laid out, on a grey pill with its full date over it.
    Time {
        seconds: i64,
        style: char,
    },
    /// An app's slash command, `</name:id>`, as `name:id`: a click writes
    /// its name in the composer.
    Command(String),
    /// A Discord tag shown as text and kept whole, so an edit writes it
    /// back: a channel or role the server doesn't have, a game, or one of
    /// the server's own pages, such as `<id:customize>` ([`page`]).
    Tag(String),
}

/// Which of a server's own pages a tag names: `customize` (Channels &
/// Roles), `browse` (Browse Channels) or `guide` (Server Guide).
pub fn page(tag: &str) -> Option<&str> {
    tag.strip_prefix("<id:")?
        .strip_suffix('>')
        .filter(|page| matches!(*page, "customize" | "browse" | "guide"))
}

const TIME_LINK: &str = "backcord:time/";
const COMMAND_LINK: &str = "backcord:command/";
const USER_LINK: &str = "backcord:user/";
const ROLE_LINK: &str = "backcord:role/";
const CHANNEL_LINK: &str = "backcord:channel/";
const EVERYONE_LINK: &str = "backcord:everyone";
const TAG_LINK: &str = "backcord:tag/";
const MATRIX_TO: &str = "https://matrix.to/#/";

/// The address a mention links to in a message; clicking it opens the person,
/// role or channel.
pub fn link(target: &Target) -> String {
    match target {
        Target::User(id) => format!("{USER_LINK}{id}"),
        Target::Role(id) => format!("{ROLE_LINK}{id}"),
        Target::Channel(room) => format!("{CHANNEL_LINK}{room}"),
        Target::Everyone => EVERYONE_LINK.to_owned(),
        Target::Time { seconds, style } => format!("{TIME_LINK}{seconds}/{style}"),
        Target::Command(name) => format!("{COMMAND_LINK}{}", name.replace(' ', "%20")),
        Target::Tag(tag) => format!("{TAG_LINK}{tag}"),
    }
}

/// Who a clicked link mentions: BACKCORD's mention links, and Matrix's links to a user.
pub fn target(link: &str) -> Option<Target> {
    if let Some(id) = link.strip_prefix(USER_LINK) {
        return Some(Target::User(id.to_owned()));
    }
    if let Some(id) = link.strip_prefix(ROLE_LINK) {
        return Some(Target::Role(id.to_owned()));
    }
    if let Some(room) = link.strip_prefix(CHANNEL_LINK) {
        return Some(Target::Channel(room.to_owned()));
    }
    if link == EVERYONE_LINK {
        return Some(Target::Everyone);
    }
    if let Some(time) = link.strip_prefix(TIME_LINK) {
        let (seconds, style) = time.split_once('/')?;
        return Some(Target::Time {
            seconds: seconds.parse().ok()?,
            style: style.chars().next()?,
        });
    }
    if let Some(name) = link.strip_prefix(COMMAND_LINK) {
        return Some(Target::Command(name.replace("%20", " ")));
    }
    if let Some(tag) = link.strip_prefix(TAG_LINK) {
        return Some(Target::Tag(tag.to_owned()));
    }
    let user = link.strip_prefix(MATRIX_TO)?;
    let user = user.split(['?', '/']).next()?;
    let user = user
        .replace("%40", "@")
        .replace("%3A", ":")
        .replace("%3a", ":");
    (user.starts_with('@') && user.contains(':')).then_some(Target::User(user))
}

/// A message's `body` as its author would type it again, to edit: a channel's
/// name is escaped where it shows, and would go out as text with its
/// backslashes, and a timestamp or an app's command is written as its tag,
/// not as it reads now.
/// Someone or something `named` says no name finds, such as a person who
/// left, is written as Discord's tag, so saving keeps the mention.
pub fn as_typed(body: &str, mentions: &[Mentioned], named: impl Fn(&str, &str) -> bool) -> String {
    let mut places: Vec<(usize, &str, String)> = Vec::new();
    for mention in mentions {
        let plain = match &mention.target {
            Target::Channel(_) => without_escapes(&mention.text),
            _ => mention.text.clone(),
        };
        let tag = match &mention.target {
            Target::User(id) => format!("<@{id}>"),
            Target::Role(id) => format!("<@&{id}>"),
            Target::Channel(room) => format!("<#{}>", room.rsplit(':').next().unwrap_or(room)),
            Target::Time { seconds, style } => format!("<t:{seconds}:{style}>"),
            // Its name alone would go out as text.
            Target::Command(command) if command.contains(':') => format!("</{command}>"),
            Target::Tag(tag) => tag.clone(),
            Target::Everyone | Target::Command(_) => continue,
        };
        let tagged = matches!(
            mention.target,
            Target::Time { .. } | Target::Command(_) | Target::Tag(_)
        );
        let typed = if tagged || !named(&plain, &tag) {
            tag
        } else {
            plain
        };
        let text = mention.text.as_str();
        places.extend(mention.at.iter().map(|&at| (at, text, typed.clone())));
    }
    places.sort_unstable_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let mut out = body.to_owned();
    for (at, text, typed) in places {
        if out.get(at..at + text.len()) == Some(text) {
            out.replace_range(at..at + text.len(), &typed);
        }
    }
    out
}

/// A message's `body` for a place that reads no Markdown, such as the
/// clipboard: a channel's name without the backslashes that escape it, and a
/// time as it reads now.
pub fn plain<'a>(body: &'a str, mentions: &[Mentioned]) -> std::borrow::Cow<'a, str> {
    let mut places: Vec<(usize, &str, String)> = Vec::new();
    for mention in mentions {
        let plain = match &mention.target {
            Target::Channel(_) => without_escapes(&mention.text),
            Target::Tag(tag) if tag.starts_with("<#") => without_escapes(&mention.text),
            Target::Time { seconds, style } => crate::clock::timestamp(*seconds, *style),
            _ => continue,
        };
        if plain != mention.text {
            let text = mention.text.as_str();
            places.extend(mention.at.iter().map(|&at| (at, text, plain.clone())));
        }
    }
    if places.is_empty() {
        return body.into();
    }
    places.sort_unstable_by_key(|(at, ..)| std::cmp::Reverse(*at));
    let mut out = body.to_owned();
    for (at, text, plain) in places {
        if out.get(at..at + text.len()) == Some(text) {
            out.replace_range(at..at + text.len(), &plain);
        }
    }
    out.into()
}

/// `mentions`, a message's, at their places in `text`, another version of it,
/// which nobody noted. A time reads as other words may: it's taken where
/// `text` has it as many times as the message.
pub fn found_in(text: &str, mentions: &[Mentioned]) -> Vec<Mentioned> {
    let mut found = mentions.to_vec();
    // The longest first: a channel's name can start another's.
    found.sort_by_key(|mention| std::cmp::Reverse(mention.text.len()));
    let mut taken: Vec<Range<usize>> = Vec::new();
    for mention in &mut found {
        let noted = std::mem::take(&mut mention.at).len();
        if mention.text.is_empty() {
            continue;
        }
        let places: Vec<Range<usize>> = text
            .match_indices(mention.text.as_str())
            .map(|(at, name)| at..at + name.len())
            .filter(|place| ends_name(&text[place.end..]))
            .filter(|place| {
                taken
                    .iter()
                    .all(|other| place.end <= other.start || other.end <= place.start)
            })
            .collect();
        if matches!(mention.target, Target::Time { .. }) && places.len() != noted {
            continue;
        }
        mention.at = places.iter().map(|place| place.start).collect();
        taken.extend(places);
    }
    found
}

/// `text` without the backslashes that escape its Markdown's punctuation.
pub fn without_escapes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(next) = chars.next() {
        if next == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            continue;
        }
        plain.push(next);
    }
    plain
}

/// Whether a name followed by `after` ends there, rather than going on into a
/// longer word.
fn ends_name(after: &str) -> bool {
    !after.starts_with(is_name_char)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Names longer than this aren't looked up while typing.
const MAX_QUERY: usize = 32;

/// The `@` or `#` word ending at `cursor`, a byte offset into `text`: where its
/// sigil is, which one, and what follows it.
pub fn query(text: &str, cursor: usize) -> Option<(usize, char, &str)> {
    let before = text.get(..cursor)?;
    let at = before.rfind(['@', '#'])?;
    let sigil = if before[at..].starts_with('#') {
        '#'
    } else {
        '@'
    };
    let query = &before[at + 1..];
    let starts_word = before[..at]
        .chars()
        .next_back()
        .is_none_or(|previous| previous.is_whitespace() || "([{\"'".contains(previous));
    (starts_word && query.chars().count() <= MAX_QUERY && !query.contains(char::is_whitespace))
        .then_some((at, sigil, query))
}

/// How well names match what's typed after an `@` or `#`, best first: 0 for
/// the name itself, then names that start with it, then usernames that do,
/// then names with a later word that does, then those that hold two letters
/// or more of it within. Accents, case and fancy letters count for nothing
/// ([`crate::name_search`]).
pub struct Ranks {
    lower: String,
    query: String,
    /// One buffer for every name: a large server lists thousands.
    folded: String,
}

impl Ranks {
    pub fn new(query: &str) -> Self {
        Self {
            lower: query.to_lowercase(),
            query: crate::name_search::fold(query),
            folded: String::new(),
        }
    }

    /// The rank of `name`, and of who else it's known as; none for one that
    /// doesn't match.
    pub fn of(&mut self, name: &str, username: Option<&str>) -> Option<u8> {
        use crate::name_search::{EXACT, JOINED, PREFIX, WORD, fold_into, score};
        if self.lower.is_empty() {
            return Some(0);
        }
        // An emoji or a sign alone, which folding leaves nothing of.
        if self.query.is_empty() {
            return name.to_lowercase().contains(&self.lower).then_some(0);
        }
        fold_into(name, &mut self.folded);
        let name = score(&self.folded, &self.query);
        if name == EXACT {
            return Some(0);
        } else if name == PREFIX {
            return Some(1);
        }
        if let Some(username) = username {
            fold_into(username, &mut self.folded);
            if self.folded.starts_with(&self.query) {
                return Some(2);
            }
        }
        if name == WORD {
            Some(3)
        } else {
            (name >= JOINED && self.query.chars().nth(1).is_some()).then_some(4)
        }
    }
}

/// The candidates `query` may mean, at most `limit`, best first ([`Ranks`]).
pub fn matching<'a, C: std::borrow::Borrow<Candidate>>(
    candidates: &'a [C],
    query: &str,
    limit: usize,
) -> Vec<&'a Candidate> {
    let mut ranks = Ranks::new(query);
    let mut found: Vec<(u8, &Candidate)> = candidates
        .iter()
        .filter_map(|candidate| {
            let candidate: &Candidate = std::borrow::Borrow::borrow(candidate);
            let rank = ranks.of(&candidate.name, candidate.username.as_deref())?;
            Some((rank, candidate))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found
        .into_iter()
        .take(limit)
        .map(|(_, candidate)| candidate)
        .collect()
}

/// Whether `query` starts the candidate's name, a later word of it or its
/// username, not only stands within them.
pub fn starts(candidate: &Candidate, query: &str) -> bool {
    use crate::name_search::{WORD, fold, score};
    let query = fold(query);
    score(&fold(&candidate.name), &query) >= WORD
        || candidate
            .username
            .as_ref()
            .is_some_and(|username| fold(username).starts_with(&query))
}

/// `text` with each `@name` or `#channel` of a candidate, outside code, in its
/// network's form.
pub fn wire(text: &str, candidates: &[Candidate]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut end = 0;
    for (range, candidate) in found(text, candidates) {
        out.push_str(&text[end..range.start]);
        out.push_str(&candidate.mention);
        end = range.end;
    }
    out.push_str(&text[end..]);
    out
}

/// Where `text` mentions a candidate, as [`wire`] finds them, each with the
/// colour the message will draw it in: a role's own, and none for a person,
/// who takes the colour of mentions, so the composer shows them as the message
/// will.
pub fn marks(text: &str, candidates: &[Candidate]) -> Vec<(Range<usize>, Option<u32>)> {
    found(text, candidates)
        .into_iter()
        .map(|(range, candidate)| (range, candidate.color.filter(|_| candidate.group)))
        .collect()
}

/// Each `@name` or `#channel` of a candidate in `text`, outside code and
/// addresses, and whom
/// it names. The longest name that fits wins, so `@Ann Lee` isn't taken for
/// `@Ann`, and of names that differ only in case the one written so, as a pick
/// writes it, so `#General` isn't taken for `#general`. Two names written alike
/// can't be told apart: the first listed wins.
fn found<'a>(text: &str, candidates: &'a [Candidate]) -> Vec<(Range<usize>, &'a Candidate)> {
    if !text.contains(['@', '#']) {
        return Vec::new();
    }
    let mut sorted: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| !candidate.name.is_empty())
        .collect();
    sorted.sort_by_key(|candidate| std::cmp::Reverse(candidate.name.len()));
    let mut found = Vec::new();
    let mut at = 0;
    let mut previous: Option<char> = None;
    while let Some(next) = text[at..].chars().next() {
        if let Some(end) = crate::links::as_written(text, at) {
            previous = text[..end].chars().next_back();
            at = end;
            continue;
        }
        let starts_word = previous.is_none_or(|previous| !previous.is_alphanumeric());
        if (next == '@' || next == '#') && starts_word {
            let after = &text[at + 1..];
            let mut fits = sorted.iter().copied().filter(|candidate| {
                let name = &candidate.name;
                candidate.sigil() == next
                    && after
                        .get(..name.len())
                        .is_some_and(|head| same_name(head, name))
                    && ends_name(&after[name.len()..])
            });
            let longest = fits.next();
            let candidate = longest.map(|longest| {
                std::iter::once(longest)
                    .chain(fits.take_while(|other| other.name.len() == longest.name.len()))
                    .find(|candidate| after.starts_with(&candidate.name))
                    .unwrap_or(longest)
            });
            if let Some(candidate) = candidate {
                let end = at + 1 + candidate.name.len();
                found.push((at..end, candidate));
                previous = candidate.name.chars().next_back();
                at = end;
                continue;
            }
        }
        at += next.len_utf8();
        previous = Some(next);
    }
    found
}

/// Whether `written` is `name` but for case, in any alphabet, without
/// allocating: every candidate is tried at each `@`.
fn same_name(written: &str, name: &str) -> bool {
    written.eq_ignore_ascii_case(name)
        || (!name.is_ascii()
            && written
                .chars()
                .flat_map(char::to_lowercase)
                .eq(name.chars().flat_map(char::to_lowercase)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, mention: &str) -> Candidate {
        Candidate {
            name: name.into(),
            username: None,
            mention: mention.into(),
            avatar: None,
            color: None,
            group: false,
            channel: false,
            voice: false,
        }
    }

    fn channel(name: &str, mention: &str) -> Candidate {
        Candidate {
            group: true,
            channel: true,
            ..person(name, mention)
        }
    }

    #[test]
    fn mentions_are_found_again_in_another_version() {
        let mention = |text: &str, target: Target, at: Vec<usize>| Mentioned {
            text: text.into(),
            target,
            color: None,
            at,
        };
        let channel = |id: &str| Target::Channel(id.into());
        let time = Target::Time {
            seconds: 0,
            style: 'R',
        };
        let mentions = [
            mention("#dev", channel("d:1"), vec![0]),
            mention("#dev-chat", channel("d:2"), vec![9]),
            mention("a day ago", time, vec![20]),
        ];
        let text = "#dev-chat, #dev #devs a day ago, a day ago";
        let at = |name: &str| {
            let found = found_in(text, &mentions);
            let found = found.into_iter().find(|found| found.text == name);
            found.expect("kept").at
        };
        assert_eq!(at("#dev-chat"), [0]);
        assert_eq!(at("#dev"), [11]);
        assert!(at("a day ago").is_empty(), "which of them is one?");
    }

    #[test]
    fn mentions_link_to_who_they_mention() {
        assert_eq!(target("backcord:user/2"), Some(Target::User("2".into())));
        assert_eq!(target("backcord:role/30"), Some(Target::Role("30".into())));
        assert_eq!(target(&link(&Target::Everyone)), Some(Target::Everyone));
        for each in [
            Target::Time {
                seconds: -86_400,
                style: 'R',
            },
            Target::Command("role add:77".into()),
        ] {
            assert_eq!(target(&link(&each)), Some(each));
        }
        assert_eq!(
            target("https://matrix.to/#/@sam:test?via=test"),
            Some(Target::User("@sam:test".into()))
        );
        assert_eq!(
            target("https://matrix.to/#/%40sam%3Atest"),
            Some(Target::User("@sam:test".into()))
        );
        assert_eq!(target("https://matrix.to/#/#games:test"), None);
        assert_eq!(target("https://example.com"), None);
    }

    #[test]
    fn finds_the_word_being_typed() {
        assert_eq!(query("hi @bo", 6), Some((3, '@', "bo")));
        assert_eq!(query("@", 1), Some((0, '@', "")));
        assert_eq!(query("(@carol", 7), Some((1, '@', "carol")));
        assert_eq!(query("mail me@home", 12), None, "not after a letter");
        assert_eq!(query("@bob is here", 12), None, "a space ends it");
        assert_eq!(
            query("hi @bo and", 6),
            Some((3, '@', "bo")),
            "the cursor ends it"
        );
        assert_eq!(query("see #gen", 8), Some((4, '#', "gen")));
        assert_eq!(query("#", 1), Some((0, '#', "")));
        assert_eq!(query("C#", 2), None, "not after a letter");
        assert_eq!(query("# Title", 7), None, "a heading's space ends it");
    }

    #[test]
    fn matches_names_and_later_words() {
        let candidates = [
            person("Bob", "<@2>"),
            person("Status Bot", "<@7>"),
            person("Carol", "<@3>"),
            person("bobby", "<@9>"),
            Candidate {
                username: Some("bob_the_builder".into()),
                ..person("Robert", "<@11>")
            },
        ];
        let names = |query| -> Vec<&str> {
            matching(&candidates, query, 8)
                .iter()
                .map(|candidate| candidate.name.as_str())
                .collect()
        };
        assert_eq!(names("bo"), ["Bob", "bobby", "Robert", "Status Bot"]);
        assert_eq!(names(""), ["Bob", "Status Bot", "Carol", "bobby", "Robert"]);
        assert!(names("x").is_empty());
        assert_eq!(names("aro"), ["Carol"], "within a name");
        assert!(names("a").is_empty(), "a letter only starts a word");
        let others = [
            person("Zoé", "<@4>"),
            person("off-topic", "<@5>"),
            person("🎉", "<@6>"),
        ];
        let fancy = |query| -> Vec<&str> {
            matching(&others, query, 8)
                .iter()
                .map(|candidate| candidate.name.as_str())
                .collect()
        };
        assert_eq!(fancy("zoe"), ["Zoé"], "accents left out");
        assert_eq!(fancy("off-t"), ["off-topic"]);
        assert_eq!(fancy("topic"), ["off-topic"], "a later word");
        assert_eq!(fancy("🎉"), ["🎉"]);
        assert_eq!(matching(&candidates, "", 2).len(), 2);
    }

    #[test]
    fn mentions_go_out_in_the_network_form() {
        let candidates = [
            person("Ann", "<@1>"),
            person("Ann Lee", "<@2>"),
            person("everyone", "@everyone"),
            Candidate {
                group: true,
                ..person("Mods", "<@&20>")
            },
        ];
        assert_eq!(
            wire("@Ann Lee and @ann, ask @Mods!", &candidates),
            "<@2> and <@1>, ask <@&20>!"
        );
        assert_eq!(wire("@everyone look", &candidates), "@everyone look");
        assert_eq!(wire("@Annie stays", &candidates), "@Annie stays");
        assert_eq!(wire("me@Ann.com", &candidates), "me@Ann.com");
        assert_eq!(wire("`@Ann` but @Ann", &candidates), "`@Ann` but <@1>");
        assert_eq!(wire("café @Ann", &candidates), "café <@1>");
        assert_eq!(wire("it`s @Ann", &candidates), "it`s <@1>");
        assert_eq!(
            wire("https://a.com/@Ann @Ann", &candidates),
            "https://a.com/@Ann <@1>"
        );
    }

    #[test]
    fn channels_go_out_with_hash() {
        let candidates = [
            channel("general", "<#11>"),
            channel("off-topic", "<#12>"),
            person("general", "<@3>"),
        ];
        assert_eq!(
            wire("see #general and #off-topic, ask @general", &candidates),
            "see <#11> and <#12>, ask <@3>"
        );
        assert_eq!(
            wire("C#general and #generalist", &candidates),
            "C#general and #generalist"
        );
        assert_eq!(wire("`#general`", &candidates), "`#general`");
    }

    #[test]
    fn a_name_written_alike_wins_over_one_in_another_case() {
        let text = channel("general", "<#1>");
        let voice = channel("General", "<#2>");
        assert_eq!(
            wire(
                "#General, #general, #GENERAL",
                &[text.clone(), voice.clone()]
            ),
            "<#2>, <#1>, <#1>"
        );
        assert_eq!(wire("#General", &[voice, text]), "<#2>");
        // The longest still wins first.
        let candidates = [person("Ann", "<@1>"), person("ann lee", "<@2>")];
        assert_eq!(wire("@Ann Lee", &candidates), "<@2>");
    }

    /// `@élodie` stayed text where `@ann` mentioned Ann.
    #[test]
    fn a_name_with_accents_is_found_in_another_case() {
        let candidates = [person("Élodie", "<@1>"), person("Юля", "<@2>")];
        assert_eq!(wire("@élodie, @ЮЛЯ", &candidates), "<@1>, <@2>");
        assert_eq!(wire("@elodie", &candidates), "@elodie");
    }

    #[test]
    fn a_channels_mention_opens_it() {
        let target = Target::Channel("discord:1:2".into());
        assert_eq!(super::target(&link(&target)), Some(target));
    }

    #[test]
    fn editing_writes_a_channels_name_as_typed() {
        let channel = Mentioned {
            text: "#off\\-topic".into(),
            target: Target::Channel("discord:1:2".into()),
            color: None,
            at: vec![0, 16],
        };
        let role = Mentioned {
            text: "@a\\-b".into(),
            target: Target::Role("3".into()),
            color: None,
            at: vec![28],
        };
        let body = "#off\\-topic 1\\* #off\\-topic @a\\-b";
        assert_eq!(
            as_typed(body, &[channel.clone(), role.clone()], |_, _| true),
            "#off-topic 1\\* #off-topic @a\\-b",
            "the rest stays as it is"
        );
        assert_eq!(
            as_typed(body, &[channel, role], |name, _| name == "#off-topic"),
            "#off-topic 1\\* #off-topic <@&3>",
            "a role no name finds keeps its tag"
        );
        let time = Mentioned {
            text: "in 5 minutes".into(),
            target: Target::Time {
                seconds: 7,
                style: 'R',
            },
            color: None,
            at: vec![5],
        };
        assert_eq!(
            as_typed("back in 5 minutes", &[time], |_, _| true),
            "back <t:7:R>"
        );
        let command = Mentioned {
            text: "/role add".into(),
            target: Target::Command("role add:77".into()),
            color: None,
            at: vec![4],
        };
        assert_eq!(
            as_typed("run /role add now", &[command], |_, _| true),
            "run </role add:77> now",
            "a command keeps its id"
        );
        let tag = |text: &str, tag: &str, at: usize| Mentioned {
            text: text.into(),
            target: Target::Tag(tag.into()),
            color: None,
            at: vec![at],
        };
        assert_eq!(
            as_typed(
                "see #unknown, @game in Server Guide",
                &[
                    tag("#unknown", "<#99>", 4),
                    tag("@game", "<@$7>", 14),
                    tag("Server Guide", "<id:guide>", 23),
                ],
                |_, _| true
            ),
            "see <#99>, <@$7> in <id:guide>",
            "a tag that names nothing here is kept"
        );
        assert_eq!(page("<id:guide>"), Some("guide"));
        assert_eq!(page("<id:linked-roles:5>"), None);
        assert_eq!(page("<#99>"), None);
    }

    #[test]
    fn marks_what_goes_out_as_a_mention() {
        let candidates = [
            person("Ann", "<@1>"),
            Candidate {
                color: Some(0x3498db),
                group: true,
                ..person("Mods", "<@&20>")
            },
        ];
        assert_eq!(
            marks("café @ann, ask @Mods but `@Ann` or @Annie", &candidates),
            [(6..10, None), (16..21, Some(0x3498db))]
        );
        assert!(marks("no one", &candidates).is_empty());
    }

    #[test]
    fn a_person_is_marked_in_the_colour_of_mentions_whatever_their_role() {
        // Ann's name is in her role's colour in the suggestions, as in
        // Discord's client, but her mention isn't.
        let candidates = [Candidate {
            color: Some(0xe91e63),
            ..person("Ann", "<@1>")
        }];
        assert_eq!(marks("hi @Ann", &candidates), [(3..7, None)]);
    }
}
