//! Channel Templates: a set of rooms written a line each, made in a server in
//! one go. The window keeps the templates (`channel_templates.rs` there), on
//! this PC alone; here they're read, held against the server's limits, and
//! sent. A template has names, kinds and text channels' topics, never
//! permissions. See "Channel Templates" in docs/discord/server-settings.md.

use super::{
    places::{CHANNEL_NAME_LIMIT, CHANNEL_TOPIC_LIMIT},
    *,
};
use crate::chat::{ChannelKind, PlannedRoom, RoomNotMade};

/// The most channels a server has, its categories with them, and the most a
/// category has, as Discord documents them.
pub const SERVER_ROOMS_MOST: usize = 500;
pub const CATEGORY_ROOMS_MOST: usize = 50;

/// Each kind's mark at the start of its line.
const MARKS: [(char, ChannelKind); 6] = [
    ('=', ChannelKind::Category),
    ('#', ChannelKind::Text),
    ('>', ChannelKind::Voice),
    ('!', ChannelKind::Announcement),
    ('*', ChannelKind::Stage),
    ('?', ChannelKind::Forum),
];

/// What a kind's line starts with.
#[cfg(feature = "discord")]
fn room_mark(kind: ChannelKind) -> char {
    MARKS
        .iter()
        .find(|(_, known)| *known == kind)
        .map_or('#', |(mark, _)| *mark)
}

/// Why a template can't be made as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateProblem {
    /// A line, counted from 1, and what's wrong with it.
    Line(usize, &'static str),
    /// A category, by its name, would have this many rooms.
    CategoryFull(String, usize),
    /// The server would have this many channels.
    ServerFull(usize),
}

/// A template as read, held against a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomPlan {
    pub rooms: Vec<PlannedRoom>,
    pub problems: Vec<TemplateProblem>,
    /// How many channels the server has now, its categories with them.
    pub have: usize,
    /// This account may make them there.
    pub allowed: bool,
}

impl RoomPlan {
    pub fn ready(&self) -> bool {
        self.allowed && self.problems.is_empty() && !self.rooms.is_empty()
    }
}

/// How making a template's rooms goes, or went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomRun {
    /// The server's id.
    pub server: String,
    pub total: usize,
    pub done: usize,
    /// Those Discord didn't make, by name, and why.
    pub failed: Vec<RoomNotMade>,
    pub ended: bool,
}

impl RoomRun {
    /// How many weren't reached, once it ended.
    pub fn missed(&self) -> usize {
        self.total
            .saturating_sub(self.done)
            .saturating_sub(self.failed.len())
    }
}

/// Something done with Channel Templates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomTemplateInput {
    /// Make a template's rooms in a server, by its server id.
    Make { server: String, text: String },
    /// Make no more; those made stay.
    Stop,
    /// The last run's outcome was read.
    Forget,
}

/// The rooms `text` names and what's wrong with its lines, for a server that
/// is a Community one or not. A line without a mark is a text channel; "="
/// alone ends a category.
fn read(text: &str, community: bool) -> (Vec<PlannedRoom>, Vec<TemplateProblem>) {
    let mut rooms: Vec<PlannedRoom> = Vec::new();
    let mut problems = Vec::new();
    let mut category = None;
    for (at, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let marked = MARKS
            .iter()
            .find_map(|(mark, kind)| Some((*kind, line.strip_prefix(*mark)?)));
        let (kind, rest) = marked.unwrap_or((ChannelKind::Text, line));
        // Only a text channel has a topic: another's name may have a bar.
        let (name, topic) = match rest.split_once('|') {
            Some((name, topic)) if kind == ChannelKind::Text => (name, topic.trim()),
            _ => (rest, ""),
        };
        let name = name.trim();
        if kind == ChannelKind::Category && name.is_empty() {
            category = None;
            continue;
        }
        let name = match kind {
            // Discord's names for these are lower case, with dashes.
            ChannelKind::Text | ChannelKind::Announcement | ChannelKind::Forum => name
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-"),
            _ => name.to_owned(),
        };
        let wrong = if name.is_empty() {
            Some("Give it a name.")
        } else if name.chars().count() > CHANNEL_NAME_LIMIT {
            Some("Names can be up to 100 characters.")
        } else if topic.chars().count() > CHANNEL_TOPIC_LIMIT {
            Some("Topics can be up to 1024 characters.")
        } else if matches!(kind, ChannelKind::Announcement | ChannelKind::Stage) && !community {
            Some("Only Community servers have channels of this type.")
        } else {
            None
        };
        if let Some(wrong) = wrong {
            problems.push(TemplateProblem::Line(at + 1, wrong));
        }
        let own = kind == ChannelKind::Category;
        if own {
            category = Some(rooms.len());
        }
        rooms.push(PlannedRoom {
            kind,
            name,
            topic: topic.to_owned(),
            category: category.filter(|_| !own),
        });
    }
    (rooms, problems)
}

/// Holds `rooms` against Discord's limits, in a server with `have` channels.
fn limits(rooms: &[PlannedRoom], have: usize) -> Vec<TemplateProblem> {
    let mut problems = Vec::new();
    for (at, room) in rooms.iter().enumerate() {
        if room.kind != ChannelKind::Category {
            continue;
        }
        let inside = rooms.iter().filter(|room| room.category == Some(at));
        let inside = inside.count();
        if inside > CATEGORY_ROOMS_MOST {
            problems.push(TemplateProblem::CategoryFull(room.name.clone(), inside));
        }
    }
    let all = have + rooms.len();
    if all > SERVER_ROOMS_MOST {
        problems.push(TemplateProblem::ServerFull(all));
    }
    problems
}

/// `rooms` as a template writes them.
#[cfg(feature = "discord")]
fn write<'r>(rooms: impl Iterator<Item = (ChannelKind, &'r str, &'r str)>) -> String {
    let mut text = String::new();
    for (kind, name, topic) in rooms {
        // Its words on one line.
        let words = |words: &str| words.split_whitespace().collect::<Vec<_>>().join(" ");
        if kind == ChannelKind::Category && !text.is_empty() {
            text.push('\n');
        }
        text.push(room_mark(kind));
        text.push(' ');
        text.push_str(&words(name));
        let topic = words(topic);
        if kind == ChannelKind::Text && !topic.is_empty() {
            text.push_str(" | ");
            text.push_str(&topic);
        }
        text.push('\n');
    }
    text
}

impl Application {
    /// Whether this account may make a server's channels.
    pub fn may_make_rooms(&self, server: &str) -> bool {
        self.state.discord_online
            && self
                .menu_choices(server)
                .contains(&MenuChoice::CreateChannel)
    }

    /// What `text` would make in `server`, and what stands in its way.
    pub fn room_plan(&self, server: &str, text: &str) -> RoomPlan {
        let (rooms, mut problems) = read(text, self.community_server(server));
        let have = self.rooms_there(server);
        problems.extend(limits(&rooms, have));
        RoomPlan {
            rooms,
            problems,
            have,
            allowed: self.may_make_rooms(server),
        }
    }

    #[cfg(not(feature = "discord"))]
    fn rooms_there(&self, _: &str) -> usize {
        0
    }

    /// How many channels a server has, its categories with them, seen or not.
    #[cfg(feature = "discord")]
    fn rooms_there(&self, server: &str) -> usize {
        self.discord_place(server).map_or(0, |(known, _, _)| {
            let known = known.server.real();
            let channels = known.text_channels.iter().chain(&known.voice_channels);
            known.categories.len() + channels.filter(|channel| channel.thread.is_none()).count()
        })
    }

    #[cfg(not(feature = "discord"))]
    pub fn rooms_as_template(&self, _: &str) -> String {
        String::new()
    }

    /// A server's channels as a template, in its order: those this account
    /// sees, and nothing of who may do what in them.
    #[cfg(feature = "discord")]
    pub fn rooms_as_template(&self, server: &str) -> String {
        let Some((known, _, me)) = self.discord_place(server) else {
            return String::new();
        };
        let seen = |channel: &backcord_discord::ready::Channel| {
            let held = known.channel_permissions(channel, me, &known.marks.roles);
            !channel.obfuscated && held & backcord_discord::ready::permission::VIEW_CHANNEL != 0
        };
        // Voice channels go under the others, as Discord lists them.
        let mut channels: Vec<(ChannelKind, &backcord_discord::ready::Channel)> = known
            .text_channels
            .iter()
            // A media channel isn't one BACKCORD makes.
            .filter(|channel| channel.thread.is_none() && !channel.media)
            .map(|channel| {
                let kind = if channel.forum.is_some() {
                    ChannelKind::Forum
                } else if channel.announcement {
                    ChannelKind::Announcement
                } else {
                    ChannelKind::Text
                };
                (kind, channel)
            })
            .chain(known.voice_channels.iter().map(|channel| {
                let kind = if channel.stage {
                    ChannelKind::Stage
                } else {
                    ChannelKind::Voice
                };
                (kind, channel)
            }))
            .filter(|(_, channel)| seen(channel))
            .collect();
        channels.sort_by_key(|(kind, channel)| {
            let voice = matches!(kind, ChannelKind::Voice | ChannelKind::Stage);
            (voice, channel.position, channel.id.as_str())
        });
        let categories = self.categories(server);
        let ids: Vec<Option<&str>> = std::iter::once(None)
            .chain(
                categories
                    .iter()
                    .map(|category| discord::parse_room(&category.id).map(|(_, id)| id)),
            )
            .collect();
        let mut rooms = Vec::new();
        for (at, id) in ids.iter().enumerate() {
            let inside: Vec<_> = channels
                .iter()
                // One in a category this account can't see goes above them.
                .filter(|(_, channel)| {
                    let parent = channel.parent.as_deref();
                    parent == *id || (at == 0 && !ids.contains(&parent))
                })
                .map(|(kind, channel)| {
                    let topic = channel.topic.as_deref().unwrap_or_default();
                    (*kind, channel.name.as_str(), topic)
                })
                .collect();
            if at > 0 {
                if inside.is_empty() {
                    continue;
                }
                rooms.push((ChannelKind::Category, categories[at - 1].name.as_str(), ""));
            }
            rooms.extend(inside);
        }
        write(rooms.into_iter())
    }

    pub(super) fn room_template_input(&mut self, input: RoomTemplateInput) -> Vec<Effect> {
        let going = self.state.room_run.as_ref().is_some_and(|run| !run.ended);
        match input {
            RoomTemplateInput::Make { server, text } => {
                let plan = self.room_plan(&server, &text);
                // One at a time: a second click makes nothing twice.
                if going || !plan.ready() {
                    return vec![];
                }
                self.state.room_run = Some(RoomRun {
                    server: server.clone(),
                    total: plan.rooms.len(),
                    ..RoomRun::default()
                });
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::MakeRooms {
                        server,
                        rooms: plan.rooms,
                    },
                ))]
            }
            RoomTemplateInput::Stop if going => vec![Effect::Backend(Command::Discord(
                DiscordCommand::StopMakingRooms,
            ))],
            RoomTemplateInput::Stop => vec![],
            RoomTemplateInput::Forget => {
                if !going {
                    self.state.room_run = None;
                }
                vec![]
            }
        }
    }

    /// How far making a template's rooms is.
    pub(super) fn rooms_made(
        &mut self,
        server: &str,
        done: usize,
        failed: Vec<RoomNotMade>,
        ended: bool,
    ) {
        if let Some(run) = self
            .state
            .room_run
            .as_mut()
            .filter(|run| run.server == server && !run.ended)
        {
            run.done = done;
            run.failed = failed;
            run.ended = ended;
        }
    }

    /// No word of it can come any more.
    pub(super) fn rooms_unanswered(&mut self) {
        if let Some(run) = self.state.room_run.as_mut().filter(|run| !run.ended) {
            run.ended = true;
            // The task making them has a Discord of its own.
            #[cfg(feature = "discord")]
            crate::discord_text::stop_rooms_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_reads_a_room_a_line_under_its_category() {
        let text = "lobby\n= Welcome\n# House Rules | Read | these\n\n> Lounge | EU\n=\n? help";
        let (rooms, problems) = read(text, false);
        assert_eq!(problems, []);
        let rooms: Vec<_> = rooms
            .iter()
            .map(|room| {
                (
                    room.kind,
                    room.name.as_str(),
                    room.topic.as_str(),
                    room.category,
                )
            })
            .collect();
        assert_eq!(
            rooms,
            [
                (ChannelKind::Text, "lobby", "", None),
                (ChannelKind::Category, "Welcome", "", None),
                (ChannelKind::Text, "house-rules", "Read | these", Some(1)),
                (ChannelKind::Voice, "Lounge | EU", "", Some(1)),
                (ChannelKind::Forum, "help", "", None),
            ]
        );
    }

    #[test]
    fn a_template_says_which_lines_discord_would_refuse() {
        let long = "x".repeat(101);
        let text = format!("#\n! news\n> {long}\n* Talks");
        let lines = |community| -> Vec<usize> {
            read(&text, community)
                .1
                .into_iter()
                .map(|problem| match problem {
                    TemplateProblem::Line(line, _) => line,
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(lines(false), [1, 2, 3, 4]);
        assert_eq!(lines(true), [1, 3]);
    }

    #[test]
    fn the_servers_limits_are_held_before_anything_is_made() {
        let text = format!("= Big\n{}", "> Room\n".repeat(51));
        let (rooms, _) = read(&text, false);
        assert_eq!(
            limits(&rooms, 0),
            [TemplateProblem::CategoryFull("Big".into(), 51)]
        );
        assert_eq!(limits(&rooms[..51], 449), []);
        assert_eq!(
            limits(&rooms[..51], 450),
            [TemplateProblem::ServerFull(501)]
        );
    }

    #[cfg(feature = "discord")]
    #[test]
    fn a_template_written_reads_the_same() {
        let rooms = [
            (ChannelKind::Text, "lobby", ""),
            (ChannelKind::Category, "Welcome", ""),
            (ChannelKind::Text, "rules", "Read\nthese"),
            (ChannelKind::Stage, "Talks", ""),
        ];
        let text = write(rooms.into_iter());
        assert_eq!(
            text,
            "# lobby\n\n= Welcome\n# rules | Read these\n* Talks\n"
        );
        let (read, problems) = read(&text, true);
        assert_eq!(problems, []);
        let kinds: Vec<_> = read.iter().map(|room| room.kind).collect();
        assert_eq!(kinds, rooms.map(|(kind, ..)| kind));
    }
}
