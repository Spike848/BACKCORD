//! Three dialogs over the dimmed window: the quick switcher (Ctrl+K), New
//! message, and Create a Poll. What each lists or makes is the core's
//! (`switcher_places`, `new_dm`, `poll_draft`); they keep only which place
//! Enter goes to, and Escape or a click outside closes each. A search
//! starting with `>` makes the switcher the command palette
//! (Ctrl+Shift+K), whose commands are `palette.rs`'s.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{
        Action, AppState, POLL_HOURS, Place, PollEdit, QUESTION_LIMIT, SwitcherLink,
        SwitcherSection,
    },
    chat::Contact,
};
use iced::{
    Alignment, Border, Element, Length, Padding, Task,
    widget::{Space, button, column, container, operation, row, scrollable, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, action, lights, placed},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::dialog,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    style::rounded,
    widgets::press::{Role, key_row},
};

/// The fields, for focus.
pub const SWITCHER: &str = "switcher-search";
pub const NEW_DM: &str = "new-dm-search";
pub const QUESTION: &str = "poll-question";
/// A switcher row's height, a section's heading's, and its list's id, for
/// keeping the row the keys light in view.
const PITCH: f32 = 40.0;
const HEADING: f32 = 28.0;
const LIST: &str = "switcher-list";
/// What a poll may last, as the dialog offers it.
const DURATIONS: [&str; 7] = [
    "1 hour", "4 hours", "8 hours", "1 day", "3 days", "1 week", "2 weeks",
];

#[derive(Clone, Debug)]
pub enum Event {
    /// Ctrl+K: the switcher opens, or closes.
    Toggle,
    /// Ctrl+Shift+K: the switcher opens as the command palette, its search
    /// `>`, or closes if it's that already.
    Commands,
    /// The command palette's command, by its place in `Quick::commands`:
    /// the switcher closes and the root runs it.
    Run(usize),
    /// The next page of Settings laid out for the command palette's search,
    /// by the root (`palette::gather`).
    Gather,
    /// Find a conversation, above Friends: the switcher for people alone.
    FindConversation,
    Search(String),
    /// Up or Down, Tab or Shift+Tab: the place Enter goes to.
    Step(i32),
    /// The list scrolled this far down.
    Scrolled(f32),
    Go,
    GoTo(String),
    /// Voice Channel Search's Join on a voice channel's row.
    Join(String),
    Close,
    // New message.
    OpenNewDm,
    NewDmQuery(String),
    Start(Contact),
    /// A friend ticked for a group DM, or unticked; from the search's Enter,
    /// which then empties it for the next name.
    Tick(Contact, bool),
    /// Those ticked are messaged.
    StartTicked,
    /// The profile of the user whose id was typed in New message.
    ProfileById(String),
    CloseNewDm,
    // Create a Poll.
    OpenPoll,
    Poll(PollEdit),
    /// An answer's emoji from the picker, beside its button.
    PollEmoji(usize),
    Post,
    ClosePoll,
}

fn message(event: Event) -> Message {
    Message::Switcher(event)
}

/// The quick switcher's places as the core ranked them for its search,
/// worked out once per search and room list rather than per view, so the
/// view, the arrows and Enter all go by the same list.
#[derive(Default)]
pub struct Quick {
    /// The place Enter goes to.
    pub chosen: usize,
    pub places: Vec<Found>,
    /// The search, the room lists and the people found they were made for.
    made_for: Option<(String, u64, u64, bool, usize)>,
    /// How far down the list is scrolled.
    pub offset: f32,
    /// The command palette's commands, made as it opens, and the search
    /// `places` were found for among them.
    pub commands: Vec<crate::palette::Command>,
    commands_for: Option<String>,
    /// How many of them were made as it opened: after those come the
    /// settings the search found.
    own_commands: usize,
    /// What finds the settings, once something is typed there, and the
    /// next page of them on its way.
    pub finder: crate::settings::Finder,
    pub gathering: Option<iced::task::Handle>,
}

/// A place the switcher found, as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub name: String,
    /// Where it is: its server, "Direct message", "Channel" or "Server".
    pub place: String,
    pub unread: bool,
    pub mentions: u64,
    pub face: Face,
    /// What follows the name, fainter: a person's username, a channel's
    /// category.
    pub detail: String,
    /// The server tag a person wears, and its badge's address.
    pub tag: Option<(String, Option<String>)>,
    /// The heading of the section it starts, before a search.
    pub heading: Option<&'static str>,
    /// What of its name the search matched, lit: byte ranges of `name`.
    pub marks: Vec<std::ops::Range<usize>>,
    /// Voice Channel Search: a voice channel's Join, by its room id; none
    /// where this account may not join or is already in its call.
    pub join: Option<String>,
    /// The command palette's: the command it runs, by its place in
    /// `Quick::commands`.
    pub run: Option<usize>,
}

/// What a found place shows before its name.
#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// A DM's or a server's picture, by its name's initial.
    Avatar(Option<String>),
    /// A channel's icon.
    Icon(Icon),
}

impl Quick {
    /// What's done in the three dialogs; Toggle with Settings open and an
    /// answer's emoji are the root's (`App::switcher_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Toggle => {
                *self = Quick::default();
                cx.dispatch(Action::ToggleSwitcher);
                if cx.state().switcher.is_some() {
                    return operation::focus(SWITCHER);
                }
                cx.request(Request::Focus(Focus::Default));
            }
            Event::Commands => {
                match cx.state().switcher.as_deref() {
                    Some(query) if crate::palette::query(query).is_some() => {
                        return self.update(Event::Close, cx);
                    }
                    Some(_) => {}
                    None => {
                        *self = Quick::default();
                        cx.dispatch(Action::ToggleSwitcher);
                        if cx.state().switcher.is_none() {
                            return Task::none();
                        }
                    }
                }
                // Switch Accounts' accounts, as the account's popover reads them.
                cx.dispatch(Action::LoadAccounts);
                // As typed: the list it takes the place of may be scrolled.
                let top = self.update(Event::Search(">".to_owned()), cx);
                return Task::batch([top, operation::focus(SWITCHER)]);
            }
            // The root's.
            Event::Run(_) | Event::Gather => {}
            Event::FindConversation => {
                *self = Quick::default();
                cx.dispatch(Action::FindConversation);
                if cx.state().switcher.is_some() {
                    return operation::focus(SWITCHER);
                }
            }
            Event::Search(query) => {
                // A new search lists its best at the top, lit.
                self.chosen = 0;
                cx.dispatch(Action::SearchSwitcher(query));
                if self.offset > 0.0 {
                    self.offset = 0.0;
                    return operation::scroll_to(
                        LIST,
                        scrollable::AbsoluteOffset {
                            x: None,
                            y: Some(0.0),
                        },
                    );
                }
            }
            Event::Step(by) => {
                let count = self.places.len();
                if count > 0 {
                    let at = self.chosen.min(count - 1) as i32 + by;
                    self.chosen = at.rem_euclid(count as i32) as usize;
                    crate::app::focus::tell_lit(|| {
                        let Found { name, place, .. } = &self.places[self.chosen];
                        if place.is_empty() {
                            name.clone()
                        } else {
                            format!("{name}, {place}")
                        }
                    });
                }
                return self.keep_chosen_in_view(cx.window.height);
            }
            Event::Scrolled(offset) => {
                self.offset = offset;
                return Task::none();
            }
            Event::Go => {
                let places = &self.places;
                let Some(place) = places.get(self.chosen.min(places.len().max(1) - 1)) else {
                    return Task::none();
                };
                // The root runs a command (`App::switcher_event`).
                if place.run.is_some() {
                    return Task::none();
                }
                // A link this account can't open goes nowhere.
                if place.id.is_empty() {
                    return Task::none();
                }
                let id = place.id.clone();
                return self.update(Event::GoTo(id), cx);
            }
            Event::GoTo(id) => {
                cx.dispatch(Action::SwitchTo(id));
                cx.request(Request::Focus(Focus::Default));
            }
            Event::Join(room) => {
                cx.dispatch(Action::CloseSwitcher);
                cx.dispatch(Action::JoinAndShow(room));
                cx.request(Request::Focus(Focus::Default));
            }
            Event::Close => {
                cx.dispatch(Action::CloseSwitcher);
                cx.request(Request::Focus(Focus::Default));
            }
            Event::OpenNewDm => {
                cx.dispatch(Action::OpenNewDm);
                return operation::focus(NEW_DM);
            }
            Event::NewDmQuery(query) => cx.dispatch(Action::NewDmQuery(query)),
            Event::Start(contact) => cx.dispatch(Action::StartDm(contact)),
            Event::Tick(contact, typed) => {
                cx.dispatch(Action::TickNewDm(contact));
                if typed {
                    cx.dispatch(Action::NewDmQuery(String::new()));
                }
                // The next name is typed at once.
                return operation::focus(NEW_DM);
            }
            Event::StartTicked => cx.dispatch(Action::StartTicked),
            Event::ProfileById(user) => {
                cx.dispatch(Action::CloseNewDm);
                cx.dispatch(Action::ShowProfile { user, large: true });
            }
            Event::CloseNewDm => {
                cx.dispatch(Action::CloseNewDm);
                cx.request(Request::Focus(Focus::Default));
            }
            Event::OpenPoll => {
                cx.dispatch(Action::OpenPollDraft);
                return operation::focus(QUESTION);
            }
            Event::Poll(edit) => cx.dispatch(Action::EditPoll(edit)),
            // The root opens the picker for it.
            Event::PollEmoji(_) => {}
            Event::Post => cx.dispatch(Action::PostPoll),
            Event::ClosePoll => {
                cx.dispatch(Action::ClosePollDraft);
                // What was written holds it back once.
                if cx.state().poll_draft.is_none() {
                    cx.request(Request::Focus(Focus::Default));
                }
            }
        }
        Task::none()
    }

    /// The switcher's keys: Escape closes it, the arrows and Tab move
    /// through its places.
    pub fn key(
        &mut self,
        named: Option<iced::keyboard::key::Named>,
        shift: bool,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        use iced::keyboard::key::Named;
        match named {
            Some(Named::Escape) => self.update(Event::Close, cx),
            Some(Named::ArrowDown) => self.update(Event::Step(1), cx),
            Some(Named::ArrowUp) => self.update(Event::Step(-1), cx),
            Some(Named::Tab) => self.update(Event::Step(if shift { -1 } else { 1 }), cx),
            Some(Named::Enter) => self.update(Event::Go, cx),
            _ => Task::none(),
        }
    }

    /// Takes in the core's places for the switcher's search, when the
    /// search or the room lists changed. With Voice Channel Search on
    /// (`voice_search`), a search starting with `!` is its own; the
    /// servers `hidden` (Hide Servers') and their channels are left out.
    pub fn sync(&mut self, state: &AppState, voice_search: bool, hidden: &[String]) {
        // The place the keys went to, while its search stands: a message or
        // people found meanwhile move the rows, and Enter goes where the
        // light was, not to whatever took its row.
        let lit = self
            .made_for
            .as_ref()
            .filter(|(query, ..)| self.chosen > 0 && state.switcher.as_ref() == Some(query))
            .and_then(|_| self.places.get(self.chosen))
            .map(|place| place.id.clone());
        self.list_places(state, voice_search, hidden);
        if let Some(id) = lit {
            self.chosen = relit(&self.places, self.chosen, &id);
        }
    }

    /// The places listed for the search, for [`Self::sync`].
    fn list_places(&mut self, state: &AppState, voice_search: bool, hidden: &[String]) {
        let Some(query) = state.switcher.as_ref() else {
            if self.made_for.is_some() || self.commands_for.is_some() {
                *self = Quick::default();
            }
            return;
        };
        // Out of the command palette, its commands go.
        if self.commands_for.take().is_some() {
            self.commands = Vec::new();
            self.finder = Default::default();
            self.gathering = None;
        }
        let made_for = (
            query.clone(),
            state.list_changes,
            state.switcher_found,
            voice_search,
            hidden.len(),
        );
        if self.made_for.as_ref() == Some(&made_for) {
            return;
        }
        if voice_search && let Some(rest) = query.trim_start().strip_prefix('!') {
            self.places = voice_places(state, rest);
            self.made_for = Some(made_for);
            return;
        }
        // Friend Tags: & and a tag lists the people with it.
        if backcord_core::backcord_discord::people_plus::tags_on()
            && let Some(rest) = query.trim_start().strip_prefix('&')
        {
            self.places = crate::people_plus::tag_places(state, rest);
            self.made_for = Some(made_for);
            return;
        }
        // Before a search, by section, each headed; a Discord link pasted
        // first.
        let listed: Vec<(Option<SwitcherSection>, Place<'_>)> = if query.trim().is_empty() {
            state
                .switcher_sections()
                .into_iter()
                .map(|(section, place)| (Some(section), place))
                .collect()
        } else {
            state
                .switcher_places()
                .into_iter()
                .map(|place| (None, place))
                .collect()
        };
        // Hide Servers': neither the servers nor their channels.
        let mut listed = listed;
        if !hidden.is_empty() {
            let gone: std::collections::HashSet<&str> = state
                .servers
                .iter()
                .filter(|server| hidden.contains(&server.id))
                .flat_map(|server| server.channels.iter().map(String::as_str))
                .collect();
            listed.retain(|(_, place)| match place {
                Place::Server(server) => !hidden.contains(&server.id),
                Place::Room(room) => !gone.contains(room.id.as_str()),
                Place::Person(_) | Place::Friend(_) => true,
            });
        }
        // The usernames of the DMs' people Discord's search didn't find, as
        // the member lists loaded know them: looked for once, for all.
        let wanted: std::collections::HashSet<&str> = listed
            .iter()
            .filter_map(|(_, place)| match place {
                Place::Room(room) if room.direct => room.person.as_deref(),
                _ => None,
            })
            .filter(|user| {
                !state
                    .switcher_people
                    .iter()
                    .any(|person| person.id == *user)
            })
            .collect();
        let usernames = usernames(state, &wanted);
        // What of each name the search matched, lit as Discord's does.
        let search = search_name(query);
        let marks = |name: &str| match &search {
            Some(search) => backcord_core::name_search::marks(name, search),
            None => Vec::new(),
        };
        let mut last = None;
        let rows = listed.iter().map(|(section, place)| {
            let heading = (*section != last)
                .then(|| section.map(SwitcherSection::heading))
                .flatten();
            last = *section;
            (heading, place)
        });
        self.places = rows
            .map(|(heading, place)| match place {
                Place::Room(room) => Found {
                    id: room.id.clone(),
                    name: room.name.clone(),
                    // As Discord's: a DM by the username, a channel by its
                    // category, and its server at the end.
                    detail: if room.direct {
                        room.person
                            .as_deref()
                            .and_then(|user| {
                                let found = state
                                    .switcher_people
                                    .iter()
                                    .find(|person| person.id == user);
                                match found {
                                    Some(person) => person.username.clone(),
                                    None => usernames.get(user).map(|name| (*name).to_owned()),
                                }
                            })
                            .unwrap_or_default()
                    } else {
                        room.category.clone()
                    },
                    place: if room.direct {
                        String::new()
                    } else {
                        state.server_of(&room.id).map_or_else(
                            || backcord_iced_kit::i18n::tr("Channel").to_owned(),
                            |server| server.name.clone(),
                        )
                    },
                    marks: marks(&room.name),
                    unread: room.unread > 0 && !room.muted,
                    mentions: room.mentions,
                    face: if room.direct {
                        Face::Avatar(room.avatar.clone())
                    } else {
                        Face::Icon(crate::sidebar::room_icon(room))
                    },
                    tag: None,
                    heading,
                    join: None,
                    run: None,
                },
                Place::Server(server) => Found {
                    id: server.id.clone(),
                    marks: marks(&server.name),
                    name: server.name.clone(),
                    detail: String::new(),
                    place: backcord_iced_kit::i18n::tr("Server").to_owned(),
                    unread: false,
                    mentions: 0,
                    face: Face::Avatar(server.icon.clone()),
                    tag: None,
                    heading,
                    join: None,
                    run: None,
                },
                // Someone without a DM listed: where they were found.
                Place::Person(person) => Found {
                    id: format!(
                        "{}{}",
                        backcord_core::application::SWITCHER_PERSON,
                        person.id
                    ),
                    marks: marks(&person.name),
                    name: person.name.clone(),
                    detail: person.username.clone().unwrap_or_default(),
                    place: match (&person.server, person.friend) {
                        (_, true) => backcord_iced_kit::i18n::tr("Discord friend").to_owned(),
                        (Some(server), false) => server.clone(),
                        (None, false) => backcord_iced_kit::i18n::tr("On Discord").to_owned(),
                    },
                    unread: false,
                    mentions: 0,
                    face: Face::Avatar(person.avatar.clone()),
                    tag: state.cosmetics.tag(person.tag.as_ref()).map(|tag| {
                        (
                            tag.text.to_string(),
                            tag.badge.as_deref().map(str::to_owned),
                        )
                    }),
                    heading,
                    join: None,
                    run: None,
                },
                // A friend with no DM listed, known already: Enter starts
                // the DM, as with someone Discord found.
                Place::Friend(friend) => Found {
                    id: format!(
                        "{}{}",
                        backcord_core::application::SWITCHER_PERSON,
                        friend.id
                    ),
                    marks: marks(&friend.name),
                    name: friend.name.clone(),
                    detail: String::new(),
                    place: backcord_iced_kit::i18n::tr("Discord friend").to_owned(),
                    unread: false,
                    mentions: 0,
                    face: Face::Avatar(friend.avatar.clone()),
                    tag: None,
                    heading,
                    join: None,
                    run: None,
                },
            })
            .collect();
        if let Some(link) = state.switcher_link() {
            self.places.insert(0, link_found(state, link));
        }
        self.made_for = Some(made_for);
    }

    /// The command the place Enter goes to runs, in the command palette.
    pub fn chosen_run(&self) -> Option<usize> {
        let at = self.chosen.min(self.places.len().saturating_sub(1));
        self.places.get(at)?.run
    }

    /// Whether the command palette's places are for `query` already.
    pub fn commands_for(&self, query: &str) -> bool {
        self.commands_for.as_deref() == Some(query)
    }

    /// The command palette's places for `query`, among its commands, made
    /// by `fresh` when it has none yet.
    pub fn show_commands(&mut self, query: &str, fresh: Option<Vec<crate::palette::Command>>) {
        if let Some(fresh) = fresh {
            self.own_commands = fresh.len();
            self.commands = fresh;
        }
        self.commands.truncate(self.own_commands);
        let rest = crate::palette::query(query).unwrap_or_default();
        self.places = crate::palette::found(&self.commands, rest);
        crate::palette::add_settings(&mut self.commands, &mut self.places, rest, &self.finder);
        self.commands_for = Some(query.to_owned());
        self.made_for = None;
    }

    /// The places found again as more settings came, the row the keys went
    /// to still lit.
    pub fn find_commands_again(&mut self) {
        let Some(query) = self.commands_for.clone() else {
            return;
        };
        let named = |found: &Found| (found.name.clone(), found.place.clone());
        let lit = (self.chosen > 0)
            .then(|| self.places.get(self.chosen).map(named))
            .flatten();
        self.show_commands(&query, None);
        if let Some(lit) = lit
            && let Some(at) = self.places.iter().position(|found| named(found) == lit)
        {
            self.chosen = at;
        }
    }

    /// The list scrolled so the row the keys light shows.
    fn keep_chosen_in_view(&mut self, window: f32) -> Task<Message> {
        let height = list_height(window);
        let headed = |found: &Found| {
            if found.heading.is_some() {
                HEADING
            } else {
                0.0
            }
        };
        let chosen = self.chosen.min(self.places.len().saturating_sub(1));
        let above: f32 = self.places[..chosen]
            .iter()
            .map(|found| PITCH + headed(found))
            .sum();
        // The section's heading shows whole with its first row.
        let top = above + self.places.get(chosen).map_or(0.0, headed);
        let offset = if above < self.offset {
            above
        } else if top + PITCH > self.offset + height {
            top + PITCH - height
        } else {
            return Task::none();
        };
        self.offset = offset;
        operation::scroll_to(
            LIST,
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(offset),
            },
        )
    }
}

/// Where the place `id` lit at `at` is among `places` now: the nearest row
/// with it, as a place may be in two sections; or `at` once it's gone.
fn relit(places: &[Found], at: usize, id: &str) -> usize {
    places
        .iter()
        .enumerate()
        .filter(|(_, place)| place.id == id)
        .map(|(index, _)| index)
        .min_by_key(|index| index.abs_diff(at))
        .unwrap_or(at)
}

#[cfg(test)]
#[test]
fn the_light_follows_its_place_as_the_rows_move() {
    let place = |id: &str| Found {
        id: id.into(),
        name: String::new(),
        place: String::new(),
        unread: false,
        mentions: 0,
        face: Face::Avatar(None),
        detail: String::new(),
        tag: None,
        heading: None,
        marks: Vec::new(),
        join: None,
        run: None,
    };
    let places = ["new", "a", "b", "c", "a"].map(place);
    assert_eq!(relit(&places, 1, "b"), 2);
    assert_eq!(relit(&places, 3, "a"), 4, "the nearer of its two rows");
    assert_eq!(relit(&places, 2, "gone"), 2);
}

/// What the switcher's `query` looks for by name, folded, for lighting
/// what matched: none before a search, nor for a link or the command
/// palette; without the `@ # ! *` it may start with.
fn search_name(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() || query.starts_with('>') {
        return None;
    }
    let rest = query
        .strip_prefix(['@', '#', '!', '*'])
        .map_or(query, str::trim_start);
    let folded = backcord_core::name_search::fold(rest);
    (!folded.is_empty()).then_some(folded)
}

/// The usernames of `users`, as the member lists loaded know them, in one
/// pass over them however many are wanted; the first each is found in, as
/// [`AppState::person`] goes by.
fn usernames<'s>(
    state: &'s AppState,
    users: &std::collections::HashSet<&str>,
) -> std::collections::HashMap<&'s str, &'s str> {
    let mut found: std::collections::HashMap<&str, Option<&str>> = std::collections::HashMap::new();
    if users.is_empty() {
        return std::collections::HashMap::new();
    }
    let members = state
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .chain(&state.found_members)
        .chain(
            state
                .role
                .iter()
                .flat_map(|role| role.members.iter().flatten()),
        );
    for member in members {
        if users.contains(member.id.as_str()) {
            found
                .entry(member.id.as_str())
                .or_insert(member.username.as_deref());
            if found.len() == users.len() {
                break;
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(user, name)| Some((user, name?)))
        .collect()
}

/// The most voice channels Voice Channel Search lists.
const VOICE_FOUND: usize = 200;

/// Voice Channel Search's places for what follows `!`: each voice channel
/// of this account's servers whose name, server or someone in it holds
/// `query` (each one for none), those with people first, the busiest
/// first, else in the channel list's order. Each says how many are in it
/// and who, and offers Join where this account may join and isn't in its
/// call already.
fn voice_places(state: &AppState, query: &str) -> Vec<Found> {
    use std::collections::HashMap;
    let query = query.trim().to_lowercase();
    let holds = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
    let rooms: HashMap<&str, &backcord_core::chat::ChatRoom> = state
        .rooms
        .iter()
        .filter(|room| room.voice && !room.direct && !room.locked)
        .map(|room| (room.id.as_str(), &**room))
        .collect();
    let mut found: Vec<(&backcord_core::chat::ChatRoom, &str)> = state
        .servers
        .iter()
        .flat_map(|server| {
            server
                .channels
                .iter()
                .filter_map(|channel| rooms.get(channel.as_str()))
                .map(move |room| (*room, server.name.as_str()))
        })
        .filter(|(room, server)| {
            holds(&room.name)
                || holds(server)
                || room.people.iter().any(|person| holds(&person.name))
        })
        .collect();
    found.sort_by_key(|(room, _)| std::cmp::Reverse(room.people.len()));
    found.truncate(VOICE_FOUND);
    let voice = &state.voice;
    let here = |room: &str| voice.active() && voice.room.as_deref() == Some(room);
    found
        .into_iter()
        .map(|(room, server)| Found {
            id: room.id.clone(),
            name: room.name.clone(),
            place: server.to_owned(),
            unread: false,
            mentions: 0,
            face: Face::Icon(crate::sidebar::room_icon(room)),
            detail: voice_detail(&room.people),
            tag: None,
            heading: None,
            marks: Vec::new(),
            join: (state.can_join_voice(&room.id) && !here(&room.id)).then(|| room.id.clone()),
            run: None,
        })
        .collect()
}

/// Who is in a voice channel, in a few words: how many, and the first
/// three names with how many more; nothing while it's empty.
fn voice_detail(people: &[backcord_core::chat::VoicePerson]) -> String {
    if people.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = people
        .iter()
        .take(3)
        .map(|person| person.name.as_str())
        .collect();
    let (count, names) = (people.len(), names.join(", "));
    match count.saturating_sub(3) {
        0 => format!("{count} · {names}"),
        more => format!("{count} · {names} +{more}"),
    }
}

/// The row for a Discord link pasted in the switcher, as Discord's: Go to
/// message, with its conversation and server; Open invite; Go to link; or
/// that this account can't open it, which goes nowhere.
fn link_found(state: &AppState, link: SwitcherLink) -> Found {
    // A room's name and where it is.
    let room = |id: &str| {
        let name = state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map(|room| room.name.clone())
            .unwrap_or_default();
        let server = state
            .servers
            .iter()
            .find(|server| server.channels.iter().any(|channel| channel == id))
            .map(|server| server.name.clone())
            .unwrap_or_default();
        (name, server)
    };
    let (label, (detail, place)) = match &link {
        SwitcherLink::Message { room: id, .. } => ("Go to message", room(id)),
        SwitcherLink::Channel(id) => ("Go to link", room(id)),
        SwitcherLink::Invite(code) => ("Open invite", (code.clone(), String::new())),
        SwitcherLink::Server(id) => (
            "Go to link",
            (
                state
                    .servers
                    .iter()
                    .find(|server| server.id == *id)
                    .map(|server| server.name.clone())
                    .unwrap_or_default(),
                backcord_iced_kit::i18n::tr("Server").to_owned(),
            ),
        ),
        SwitcherLink::NoAccess => ("You don't have access to this link", Default::default()),
    };
    Found {
        id: if link == SwitcherLink::NoAccess {
            String::new()
        } else {
            backcord_core::application::SWITCHER_LINK.to_owned()
        },
        name: backcord_iced_kit::i18n::tr(label).to_owned(),
        place,
        unread: false,
        mentions: 0,
        face: Face::Icon(Icon::Link),
        detail,
        tag: None,
        heading: None,
        marks: Vec::new(),
        join: None,
        run: None,
    }
}

/// The list's height in a window `window` tall: the dialog at most
/// 440 px, less its padding, the search and the hint under the list.
fn list_height(window: f32) -> f32 {
    ((window - 48.0).min(440.0) - 2.0 * 16.0 - 52.0 - 60.0).max(PITCH)
}

/// The quick switcher: a large search, its sections while it's empty,
/// the places found or where a Discord link pasted goes, and how a search
/// can be narrowed.
pub fn switcher_view<'a>(quick: &'a Quick, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: quick, cx }.switcher()
}

/// New message: a search over friends and DMs, and the people found.
pub fn new_dm_view<'a>(quick: &'a Quick, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: quick, cx }.new_dm()
}

/// Create a Poll: the question, the answers, how long it lasts and
/// whether several may be chosen.
pub fn poll_view<'a>(quick: &'a Quick, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: quick, cx }.poll_draft()
}

/// The switcher's places and what the dialogs read, as their parts draw
/// them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Quick,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    /// The quick switcher: a large search, its sections while it's empty
    /// (Previous Channels, Drafts, Mentions, Unread Channels), the places
    /// found or where a Discord link pasted goes, and how a search can be
    /// narrowed.
    fn switcher(self) -> Option<Element<'a, Message>> {
        let state = self.cx.state;
        let query = state.switcher.as_ref()?;
        let theme = self.cx.look.theme;
        let places = &self.s.places;
        let current = self.s.chosen.min(places.len().saturating_sub(1));
        let commands = crate::palette::query(query).is_some();
        let field = form::field(
            theme,
            SWITCHER,
            backcord_iced_kit::i18n::tr("Where would you like to go?"),
            query,
        )
        .size(20)
        .padding(14)
        .on_input(|query| message(Event::Search(query)))
        .on_submit(message(Event::Go));
        let mut body = column![field].spacing(12).padding(16);
        let mut list = column![];
        // Only the rows in view, and a few either side, are made: the rest
        // keep their room as space, so scrolling is as
        // with all of them, and no picture is asked for a row out of view.
        let height = list_height(self.cx.look.window.height);
        let total: f32 = places
            .iter()
            .map(|place| {
                PITCH
                    + if place.heading.is_some() {
                        HEADING
                    } else {
                        0.0
                    }
            })
            .sum();
        let offset = self.s.offset.min((total - height).max(0.0));
        let (from, to) = (offset - 4.0 * PITCH, offset + height + 4.0 * PITCH);
        let (mut y, mut skipped) = (0.0_f32, 0.0_f32);
        for (index, place) in places.iter().enumerate() {
            let tall = PITCH
                + if place.heading.is_some() {
                    HEADING
                } else {
                    0.0
                };
            let shown = y + tall >= from && y <= to;
            y += tall;
            if !shown {
                skipped += tall;
                continue;
            }
            if skipped > 0.0 {
                list = list.push(Space::new().height(skipped));
                skipped = 0.0;
            }
            if let Some(heading) = place.heading {
                list = list.push(
                    container(
                        text(backcord_iced_kit::i18n::tr(heading))
                            .size(12)
                            .font(BOLD)
                            .color(theme.muted),
                    )
                    .height(HEADING)
                    .align_y(Alignment::End)
                    .padding(Padding {
                        bottom: 6.0,
                        left: 8.0,
                        ..Padding::ZERO
                    }),
                );
            }
            list = list.push(self.switcher_row(place, index == current));
        }
        if skipped > 0.0 {
            list = list.push(Space::new().height(skipped));
        }
        if places.is_empty() && !query.is_empty() {
            list = list.push(
                container(
                    text(backcord_iced_kit::i18n::tr(if commands {
                        "No command goes by that name."
                    } else {
                        "Nothing goes by that name."
                    }))
                    .size(14)
                    .color(theme.secondary),
                )
                .padding(8),
            );
        }
        body = body.push(
            scroll_view(list.padding(Padding::ZERO.right(12)))
                .id(LIST)
                .on_scroll(|viewport| message(Event::Scrolled(viewport.absolute_offset().y)))
                .height(height),
        );
        body = body.push(
            text(backcord_iced_kit::i18n::tr(if commands {
                "Enter runs the command or flips the setting lit. Without the > it finds places."
            } else {
                "Protip: start searches with @ # ! * to narrow results."
            }))
            .size(12)
            .color(theme.muted),
        );
        let width = 570.0_f32.min(self.cx.look.window.width - 48.0);
        Some(dialog(theme, body.into(), width, message(Event::Close)))
    }

    /// A place the switcher found: its picture or icon, its name (bold
    /// while unread), where it is, and its mentions.
    fn switcher_row(self, found: &'a Found, current: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let face: Element<'a, Message> = match &found.face {
            Face::Avatar(picture) => {
                self.cx
                    .avatar(picture.as_deref(), &found.name, 24.0, 12.0, 1.0)
            }
            Face::Icon(icon) => self.cx.look.glyph(*icon, 20, theme.faint).into(),
        };
        let (name, where_, unread, mentions) = (
            found.name.as_str(),
            found.place.as_str(),
            found.unread,
            found.mentions,
        );
        // With a search, what matched lights up, as Discord's: the rest of
        // the name fainter, unless it's unread.
        let lit = !found.marks.is_empty();
        let ink = if unread || (current && !lit) {
            theme.text
        } else {
            theme.secondary
        };
        // The name, cut to its room, its server tag after it; and where it
        // is, cut to the rest: nothing passes the row.
        let mut named = row![
            elide(name)
                .size(16)
                .font(if unread { BOLD } else { MEDIUM })
                .color(ink)
                .marks(&found.marks, theme.text)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some((letters, badge)) = &found.tag {
            named = named.push(self.cx.tag_chip(
                letters,
                badge.as_deref(),
                crate::looks::Chip {
                    size: 12.0,
                    font: SEMIBOLD,
                    height: 16.0,
                    pad: 4.0,
                    radius: 4.0,
                    fill: crate::style::CHIP,
                    ink: theme.text,
                },
                1.0,
            ));
        }
        if !found.detail.is_empty() {
            named = named.push(elide(found.detail.as_str()).size(14).color(theme.muted));
        }
        let mut line = row![
            container(face).width(24).center_x(24),
            container(named).width(Length::FillPortion(3)),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if !where_.is_empty() {
            line = line.push(
                container(elide(where_).size(14).color(theme.muted)).width(Length::FillPortion(1)),
            );
        }
        // Voice Channel Search: Join, there and then.
        if let Some(room) = &found.join {
            line = line.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Join"),
                    Kind::Primary,
                    Some(message(Event::Join(room.clone()))),
                )
                .small(),
            );
        }
        if mentions > 0 {
            line = line.push(controls::count_pill(
                theme,
                &controls::count_badge(mentions),
                controls::ROW_COUNT,
                None,
            ));
        }
        let (active, hover) = (theme.active, theme.hover);
        button(line.height(Length::Fill))
            .padding([0, 8])
            .height(PITCH)
            .width(Length::Fill)
            .on_press_maybe(match found.run {
                Some(run) => Some(message(Event::Run(run))),
                None => (!found.id.is_empty()).then(|| message(Event::GoTo(found.id.clone()))),
            })
            .style(move |_, status| button::Style {
                background: if current {
                    Some(active.into())
                } else {
                    lights(status).then(|| hover.into())
                },
                border: crate::style::round(6),
                ..Default::default()
            })
            .into()
    }

    /// New message: a search for people on Discord, each found with
    /// Message, and what the search came to. Friends have a box to tick:
    /// those ticked stay at the top whatever is searched, and a button under
    /// the list makes a group DM of them.
    fn new_dm(self) -> Option<Element<'a, Message>> {
        let state = self.cx.state;
        let new_dm = state.new_dm.as_ref()?;
        let theme = self.cx.look.theme;
        let head = self.cx.look.dialog_head(
            backcord_iced_kit::i18n::tr("New message"),
            message(Event::CloseNewDm),
        );
        let placeholder = if cfg!(feature = "matrix") {
            backcord_iced_kit::i18n::tr("Find a friend, or type a Matrix id")
        } else {
            backcord_iced_kit::i18n::tr("Find a friend")
        };
        let mut field = form::field(theme, NEW_DM, placeholder, &new_dm.query)
            .padding(10)
            .on_input(|query| message(Event::NewDmQuery(query)));
        let mut list = column![].spacing(2);
        let mut found = 0;
        // Whom Enter starts with: the first found, or the id typed.
        let mut first = None;
        let friends: std::collections::HashSet<&str> = state
            .friends
            .iter()
            .map(|friend| friend.id.as_str())
            .collect();
        let ticking = !new_dm.chosen.is_empty();
        let hidden = new_dm
            .chosen
            .iter()
            .filter(|chosen| !new_dm.people().any(|person| person.id == chosen.id));
        for person in hidden {
            list = list.push(self.new_dm_row(person, true));
        }
        let mut offers_group = false;
        for person in new_dm.people() {
            found += 1;
            first.get_or_insert_with(|| person.clone());
            let friend = person.discord && friends.contains(person.id.as_str());
            offers_group |= friend;
            list = list.push(self.new_dm_row(person, friend));
        }
        // A Discord user id typed: their DM or profile, without a server in
        // common.
        let typed = new_dm.query.trim();
        if (17..=20).contains(&typed.len())
            && typed.bytes().all(|b| b.is_ascii_digit())
            && !new_dm.people().any(|person| person.id == typed)
        {
            found += 1;
            let contact = Contact {
                id: typed.to_owned(),
                name: typed.to_owned(),
                avatar: None,
                detail: "Discord user id".to_owned(),
                discord: true,
            };
            first = Some(contact.clone());
            list = list.push(
                container(
                    row![
                        text(backcord_iced_kit::i18n::t(format!("User id {typed}")))
                            .size(15)
                            .color(theme.text)
                            .width(Length::Fill),
                        crate::controls::action(
                            theme,
                            backcord_iced_kit::i18n::tr("View profile"),
                            crate::controls::Kind::Plain,
                            Some(message(Event::ProfileById(typed.to_owned()))),
                        )
                        .small(),
                        crate::controls::action(
                            theme,
                            backcord_iced_kit::i18n::tr("Message"),
                            crate::controls::Kind::Primary,
                            (!new_dm.starting).then(|| message(Event::Start(contact))),
                        )
                        .small(),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([6, 8]),
            );
        }
        // With someone ticked, Enter ticks the first found too, and with
        // nothing typed messages those ticked.
        let enter = match first.filter(|_| !typed.is_empty()) {
            Some(first) if !ticking => Some(Event::Start(first)),
            Some(first) if friends.contains(first.id.as_str()) && !new_dm.has_chosen(&first.id) => {
                Some(Event::Tick(first, true))
            }
            Some(_) => None,
            None => ticking.then_some(Event::StartTicked),
        };
        if let Some(enter) = enter.filter(|_| !new_dm.starting) {
            field = field.on_submit(message(enter));
        }
        let note = if let Some(error) = &new_dm.error {
            error.as_str()
        } else if new_dm.starting {
            backcord_iced_kit::i18n::tr("Starting the conversation...")
        } else if found == 0 && new_dm.query.trim().is_empty() {
            if cfg!(feature = "matrix") {
                backcord_iced_kit::i18n::tr(
                    "Type a name to find people you know on Discord, or a full Matrix id such as @name:example.org.",
                )
            } else {
                backcord_iced_kit::i18n::tr("Type a name to find people you know on Discord.")
            }
        } else if found == 0 {
            if cfg!(feature = "matrix") {
                backcord_iced_kit::i18n::tr(
                    "No one found. For Matrix, type a full id such as @name:example.org.",
                )
            } else {
                backcord_iced_kit::i18n::tr("No one found.")
            }
        } else {
            ""
        };
        if !note.is_empty() {
            list = list
                .push(container(form::note(theme, backcord_iced_kit::i18n::t(note))).padding(8));
        }
        let foot: Option<Element<'a, Message>> = if ticking {
            Some(self.ticked_foot(new_dm))
        } else if offers_group {
            Some(
                text(backcord_iced_kit::i18n::tr(
                    "Tick friends to make a group DM.",
                ))
                .size(12)
                .color(theme.muted)
                .into(),
            )
        } else {
            None
        };
        let below = match (&foot, ticking) {
            (None, _) => 0.0,
            (Some(_), true) => 38.0 + 16.0 + 8.0 + 12.0,
            (Some(_), false) => 16.0 + 12.0,
        };
        let height =
            ((self.cx.look.window.height - 48.0).min(520.0) - 40.0 - 28.0 - 36.0 - 24.0 - below)
                .max(48.0);
        let mut body = column![
            head,
            field,
            scroll_view(list.padding(Padding::ZERO.right(12))).height(height),
        ]
        .spacing(12)
        .padding(20);
        if let Some(foot) = foot {
            body = body.push(foot);
        }
        let width = 440.0_f32.min(self.cx.look.window.width - 48.0);
        Some(dialog(
            theme,
            body.into(),
            width,
            message(Event::CloseNewDm),
        ))
    }

    /// Under New message's list once someone is ticked: how many more a
    /// group has room for, and the button that messages those ticked.
    fn ticked_foot(self, new_dm: &'a backcord_core::application::NewDm) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let room = match new_dm.room_left() {
            0 => backcord_iced_kit::i18n::tr("This group has no room for more.").to_owned(),
            1 => backcord_iced_kit::i18n::tr("You can add 1 more friend.").to_owned(),
            left => backcord_iced_kit::i18n::t(format!("You can add {left} more friends.")),
        };
        column![
            elide(room).size(12).color(theme.muted),
            action(
                theme,
                if new_dm.chosen.len() > 1 {
                    backcord_iced_kit::i18n::tr("Create Group DM")
                } else {
                    backcord_iced_kit::i18n::tr("Message")
                },
                Kind::Primary,
                (!new_dm.starting).then(|| message(Event::StartTicked)),
            )
            .wide(38.0),
        ]
        .spacing(8)
        .into()
    }

    /// Someone New message found: their picture (with Discord's badge),
    /// name and who they are, Message, and for a `friend` a box to tick for
    /// a group. Once someone is ticked, the whole row ticks.
    fn new_dm_row(self, person: &'a Contact, friend: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let new_dm = self.cx.state.new_dm.as_ref();
        let starting = new_dm.is_some_and(|new_dm| new_dm.starting);
        let ticking = new_dm.is_some_and(|new_dm| !new_dm.chosen.is_empty());
        let ticked = new_dm.is_some_and(|new_dm| new_dm.has_chosen(&person.id));
        let room = new_dm.is_some_and(|new_dm| new_dm.room_left() > 0);
        let tick = (friend && !starting && (ticked || room))
            .then(|| message(Event::Tick(person.clone(), false)));
        let mut face =
            stack![
                self.cx
                    .avatar(person.avatar.as_deref(), &person.name, 32.0, 16.0, 1.0)
            ];
        if person.discord {
            let (accent, raised) = (theme.accent, theme.raised);
            face = face.push(placed(
                container(self.cx.look.glyph(Icon::Discord, 9, theme.on_accent))
                    .center(14)
                    .style(move |_| container::Style {
                        border: Border {
                            color: raised,
                            width: 2.0,
                            radius: 7.0.into(),
                        },
                        ..rounded(accent, 7)
                    }),
                18.0,
                16.0,
            ));
        }
        let start = (!starting).then(|| message(Event::Start(person.clone())));
        let mut line = row![
            container(face).width(36),
            column![
                elide(person.name.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.text),
                elide(person.detail.as_str()).size(14).color(theme.muted),
            ]
            .width(Length::Fill)
            .clip(true),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .height(Length::Fill);
        if !ticking {
            line = line.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Message"),
                    Kind::Plain,
                    start.clone(),
                )
                .small(),
            );
        }
        if friend {
            line = line.push(key_row(
                person.name.as_str(),
                Role::Switch(ticked),
                theme.text,
                tick.clone(),
                button(self.cx.look.checkbox::<Message>(ticked, false))
                    .padding(7)
                    .on_press_maybe(tick.clone())
                    .style(controls::lit_style(None, theme.wash(0.08), 6.0)),
            ));
        }
        let hover = theme.hover;
        button(line)
            .padding([0, 8])
            .height(48)
            .width(Length::Fill)
            .on_press_maybe(if ticking { tick } else { start })
            .style(controls::lit_style(None, hover, 6.0))
            .into()
    }

    /// Create a Poll: the question, the answers each with an emoji, how long
    /// it lasts, whether several answers may be chosen, and Post.
    fn poll_draft(self) -> Option<Element<'a, Message>> {
        let state = self.cx.state;
        let draft = state.poll_draft.as_ref()?;
        let theme = self.cx.look.theme;
        let edit = |edit: PollEdit| message(Event::Poll(edit));
        let caps = |words: &'static str| text(words).size(12).font(BOLD).color(theme.muted);
        let head = self.cx.look.dialog_head(
            backcord_iced_kit::i18n::tr("Create a Poll"),
            message(Event::ClosePoll),
        );
        let mut form = column![
            row![
                caps(backcord_iced_kit::i18n::tr("QUESTION")).width(Length::Fill),
                text(format!(
                    "{} / {QUESTION_LIMIT}",
                    draft.question.chars().count()
                ))
                .size(12)
                .color(theme.muted)
            ],
            form::field(
                theme,
                QUESTION,
                backcord_iced_kit::i18n::tr("What question do you want to ask?"),
                &draft.question
            )
            .padding(10)
            .on_input(move |text| edit(PollEdit::Question(text))),
            caps(backcord_iced_kit::i18n::tr("ANSWERS")),
        ]
        .spacing(8);
        let several = draft.answers.len() > 1;
        for (index, answer) in draft.answers.iter().enumerate() {
            form = form.push(self.poll_answer(index, answer, several));
        }
        if draft.can_add() {
            form = form.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Add another answer"),
                    Kind::Ghost,
                    Some(edit(PollEdit::AddAnswer)),
                )
                .icon(
                    self.cx
                        .look
                        .icon(Icon::Plus, 16, crate::theme::rgb(theme.secondary)),
                )
                .small(),
            );
        }
        form = form
            .push(caps(backcord_iced_kit::i18n::tr("DURATION")))
            .push(controls::choices_within(
                theme,
                &DURATIONS.map(backcord_iced_kit::i18n::tr),
                draft.duration.min(POLL_HOURS.len() - 1),
                // The dialog's width inside its padding and the room
                // at its right.
                500.0_f32.min(self.cx.look.window.width - 48.0) - 40.0 - 12.0,
                move |index| edit(PollEdit::Duration(index)),
            ));
        let ticked = draft.multiselect;
        let (accent, faint) = (theme.accent, theme.faint);
        let tick = container(if ticked {
            Element::from(self.cx.look.glyph(Icon::Check, 14, theme.on_accent))
        } else {
            Space::new().into()
        })
        .center(20)
        .style(move |_| container::Style {
            background: ticked.then(|| accent.into()),
            border: Border {
                color: faint,
                width: if ticked { 0.0 } else { 2.0 },
                radius: 5.0.into(),
            },
            ..Default::default()
        });
        let multiple = backcord_iced_kit::i18n::tr("Allow Multiple Answers");
        form = form.push(key_row(
            multiple,
            Role::Switch(ticked),
            theme.text,
            Some(edit(PollEdit::Multiselect(!ticked))),
            button(
                row![tick, text(multiple).size(16).color(theme.text)]
                    .spacing(10)
                    .align_y(Alignment::Center),
            )
            .padding(Padding {
                top: 4.0,
                ..Padding::ZERO
            })
            .on_press(edit(PollEdit::Multiselect(!ticked)))
            .style(|_, _| button::Style::default()),
        ));
        let mut foot = column![].spacing(8).padding(Padding {
            top: 12.0,
            ..Padding::ZERO
        });
        if let Some(problem) = draft.error.as_deref().or(draft.problem()) {
            foot = foot.push(form::error(theme, backcord_iced_kit::i18n::t(problem)));
        }
        foot = foot.push(
            row![
                Space::new().width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    Some(message(Event::ClosePoll))
                ),
                action(
                    theme,
                    if draft.posting {
                        backcord_iced_kit::i18n::tr("Posting...")
                    } else {
                        backcord_iced_kit::i18n::tr("Post")
                    },
                    Kind::Primary,
                    draft.can_post().then(|| message(Event::Post)),
                ),
            ]
            .spacing(8),
        );
        let room = (self.cx.look.window.height - 48.0 - 40.0 - 40.0 - 60.0).max(120.0);
        // Its answers scroll over what's wrong and Post, which stay in sight.
        let body = column![
            head,
            crate::widgets::beside::footed(
                scroll_view(form.padding(Padding {
                    top: 12.0,
                    right: 12.0,
                    ..Padding::ZERO
                })),
                foot,
            ),
        ]
        .padding(20);
        let body = container(body).max_height(room + 140.0);
        let width = 500.0_f32.min(self.cx.look.window.width - 48.0);
        Some(dialog(theme, body.into(), width, message(Event::ClosePoll)))
    }

    /// An answer: its emoji's button, its text, and the bin while there's
    /// more than one.
    fn poll_answer(
        self,
        index: usize,
        answer: &'a backcord_core::application::DraftAnswer,
        several: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let emoji = crate::dialogs::emoji_slot(
            self.cx,
            answer.emoji.as_deref(),
            message(Event::PollEmoji(index)),
            message(Event::Poll(PollEdit::Emoji { index, emoji: None })),
        );
        let field = controls::field(
            theme,
            "poll-answer",
            backcord_iced_kit::i18n::tr("Type your answer"),
            &answer.text,
            false,
            true,
        )
        .id(iced::widget::Id::from(format!("poll-answer-{}", answer.id)))
        .size(16)
        .padding(10)
        .on_input(move |text| message(Event::Poll(PollEdit::Answer { index, text })));
        let mut line = row![emoji, field].spacing(8).align_y(Alignment::Center);
        if several {
            line = line.push(
                self.cx
                    .look
                    .icon_button(
                        Icon::Trash,
                        backcord_iced_kit::i18n::tr("Remove answer"),
                        message(Event::Poll(PollEdit::RemoveAnswer(index))),
                    )
                    .size(32.0, 18)
                    .below(),
            );
        }
        line.into()
    }
}

/// The emoji the picker gave, for a poll's answer.
pub fn poll_draft_emoji(app: &mut App, index: usize, key: String) {
    app.client.dispatch(Action::EditPoll(PollEdit::Emoji {
        index,
        emoji: Some(key),
    }));
}
