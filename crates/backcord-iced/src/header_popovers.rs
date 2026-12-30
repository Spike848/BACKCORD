//! The header's popovers: the open conversation's Pinned Messages, a
//! channel's Threads, Select Friends to add to a DM, and a channel's topic
//! in full under its line. Each opens under its button, its right edge
//! level with the button's, and closes on Escape, a click outside, or what
//! it was for (a pin jumped to, a thread opened). The core says which is
//! open; the window keeps only where it opens from and the rows it built,
//! which go as it closes.

use crate::widgets::scroll_view;
use std::hash::{Hash, Hasher};

use backcord_core::{
    application::{Action, AppState},
    chat::{ListedThread, Permission, Presence},
};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, operation, row, scrollable, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, bar, placed},
    ctx::{Ctx, Cx, Focus, Request},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    found::Found,
    markdown::{self, Body},
    pictures::{Face, Icon},
    style::{hex, raised_shadow},
    theme::rgb,
};

/// A popover's head, taller with a line under its heading.
const HEAD: f32 = 48.0;
const HEAD_DETAIL: f32 = 64.0;
/// The frame's corners.
const RADIUS: f32 = 10.0;
/// The gap under the header, and kept to the window's edges.
const GAP: f32 = 6.0;
const MARGIN: f32 = 8.0;
const PINS_WIDTH: f32 = 420.0;
const PINS_MOST: f32 = 560.0;
/// How many pins show at first, and how many more each Show more adds: a
/// page of Discord's.
const PINS_SHOWN: usize = 50;
const PEOPLE_WIDTH: f32 = 440.0;
const PEOPLE_MOST: f32 = 520.0;
const TOPIC_WIDTH: f32 = 440.0;
const TOPIC_MOST: f32 = 400.0;
/// The topic's text and its line.
const TOPIC_TEXT: f32 = 16.0;
const TOPIC_LINE: f32 = 20.0;
/// A thread's card in its slot, and a section's heading over its first.
const THREAD_SLOT: f32 = 80.0;
const THREAD_CARD: f32 = 72.0;
/// The threads' list, which a search scrolls to its top.
const THREADS_LIST: &str = "threads-list";
/// The room above a section's heading, less over the list's first, and the
/// heading's own.
const HEADING_GAP: f32 = 40.0;
const FIRST_GAP: f32 = 8.0;
const HEADING: f32 = 24.0;
/// The room over the first thread without a heading, and that Show more
/// takes under the last.
const TOP: f32 = 16.0;
const MORE: f32 = 48.0;
/// How near the end a scroll asks for older threads.
const NEAR_END: f32 = 200.0;
const PERSON_ROW: f32 = 44.0;
/// The threads list's search field.
pub const THREADS_SEARCH: &str = "threads-search";
pub const PEOPLE_FIELD: &str = "add-people-field";

/// What the header's popovers keep while they show.
#[derive(Default)]
pub struct Popovers {
    /// The right edge of the button the open one came from.
    pub right: f32,
    /// The pins that show, laid out.
    pins: Vec<Found>,
    /// How many pins show past the first [`PINS_SHOWN`], as Show more adds.
    pins_more: usize,
    threads: Vec<ThreadRow>,
    /// How far down the threads are scrolled: only those near the view are
    /// built.
    threads_offset: f32,
    threads_shown: Option<u64>,
    pub threads_query: String,
    people: Vec<PickRow>,
    people_shown: Option<u64>,
    pub people_query: String,
    /// The group's invite link last copied, which its button says.
    link_copied: Option<String>,
    topic: Option<TopicShown>,
}

impl Popovers {
    /// The pins laid out, for the tests.
    #[cfg(test)]
    pub fn laid_pins(&self) -> &[Found] {
        &self.pins
    }

    /// Lets go of what's laid out in the old theme's inks: the pins' cards
    /// and the topic.
    pub fn forget_laid(&mut self) {
        self.pins.clear();
        self.topic = None;
    }

    /// What's done in the popovers; one opening opens with its right edge
    /// at `right`, the topic under `under`. A thread's More is the root's
    /// (`header_popovers::popover_event`).
    pub fn update(
        &mut self,
        event: Event,
        right: f32,
        under: iced::Rectangle,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        // Focus moves only as a popover opens or closes: focusing a field
        // puts its caret at the end, so a keystroke or a scroll mustn't.
        let shown = |popovers: &Self, state: &AppState| {
            (state.thread_list().is_some(), popovers.is_open(state))
        };
        let before = shown(self, cx.state());
        // Another list of threads shows from its first.
        let mut to_top = false;
        match event {
            Event::Pins => {
                let open = pins_open(cx.state());
                self.close(cx);
                if !open {
                    self.right = right;
                    self.pins_more = 0;
                    cx.dispatch(Action::ShowPins(true));
                }
            }
            // The list that failed is asked for again in its place.
            Event::PinsAgain => cx.dispatch(Action::ShowPins(true)),
            Event::MorePins => self.pins_more += PINS_SHOWN,
            Event::Threads => {
                let open = cx.state().thread_list().is_some();
                self.close(cx);
                if !open {
                    self.right = right;
                    self.threads_query.clear();
                    cx.dispatch(Action::ShowThreads(true));
                }
            }
            Event::AddPeople => {
                let open = people_open(cx.state());
                self.close(cx);
                if !open {
                    self.right = right;
                    self.people_query.clear();
                    cx.dispatch(Action::OpenAddPeople);
                }
            }
            Event::Topic => {
                let open = self.topic.is_some();
                self.close(cx);
                let state = cx.state();
                if !open
                    && let (Some(room), Some(topic)) =
                        (state.selected.clone(), state.topic.as_ref())
                {
                    self.topic = Some(TopicShown {
                        room,
                        under,
                        body: topic_body(topic, cx.theme.mention),
                        of: topic.clone(),
                    });
                }
            }
            Event::Close => self.close(cx),
            Event::Jump(item) => {
                self.close(cx);
                cx.dispatch(Action::Jump(item));
            }
            // Unpin Message asks first, as Discord's does; Shift skips it.
            Event::Unpin(item) => {
                let ask = backcord_core::application::MessageAsk::Unpin;
                let asks = !cx.modifiers.shift();
                cx.dispatch(if asks {
                    Action::AskAboutMessage { item, ask }
                } else {
                    Action::ActOnMessage { item, ask }
                });
                if asks {
                    cx.touch();
                    return operation::focus(crate::app::NOBODY);
                }
            }
            Event::OpenThread(room) => {
                // Opening first, as it may use what the list found.
                cx.dispatch(if cx.modifiers.shift() {
                    Action::OpenAside(room)
                } else {
                    Action::Open(room)
                });
                cx.dispatch(Action::ShowThreads(false));
            }
            Event::ThreadsQuery(query) => {
                let cleared = query.is_empty() && !self.threads_query.is_empty();
                self.threads_query = query;
                if cleared {
                    to_top = true;
                    cx.dispatch(Action::SearchThreads(String::new()));
                }
            }
            Event::SearchThreads => {
                let query = self.threads_query.clone();
                to_top = true;
                cx.dispatch(Action::SearchThreads(query));
            }
            Event::MoreThreads => cx.dispatch(Action::MoreThreads),
            Event::ThreadsScrolled(top, seen, whole) => {
                self.threads_offset = top;
                let more = cx
                    .state()
                    .thread_list()
                    .is_some_and(|list| list.wants_more() && !list.page_coming());
                // A scroll that asks for nothing more changes nothing to
                // take in.
                if !(more && top > 0.0 && top + seen >= whole - NEAR_END) {
                    return Task::none();
                }
                cx.dispatch(Action::MoreThreads);
            }
            Event::CreateThread => {
                cx.dispatch(Action::ShowThreads(false));
                cx.dispatch(crate::thread::start_from(
                    backcord_core::application::ThreadFrom::List,
                ));
                return operation::focus(crate::thread::FIRST);
            }
            Event::PeopleQuery(query) => {
                self.people_query.clone_from(&query);
                cx.dispatch(Action::AddPeopleQuery(query));
            }
            Event::Choose(id) => cx.dispatch(Action::ChoosePerson(id)),
            Event::Add => cx.dispatch(Action::AddPeople),
            Event::OpenGroup(room) => {
                self.close(cx);
                cx.dispatch(Action::SelectRoom(room));
            }
            Event::MakeLink => cx.dispatch(Action::GroupInviteLink),
            Event::CopyLink(link) => {
                self.link_copied = Some(link.clone());
                return iced::clipboard::write(link);
            }
            Event::ThreadMore => {}
        }
        cx.touch();
        if shown(self, cx.state()) != before {
            cx.request(Request::Focus(Focus::Default));
        }
        if to_top {
            self.threads_offset = 0.0;
            return operation::scroll_to(
                THREADS_LIST,
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(0.0),
                },
            );
        }
        Task::none()
    }

    /// Closes whichever popover is open.
    pub fn close(&mut self, cx: &mut Cx<'_>) {
        self.topic = None;
        self.link_copied = None;
        if pins_open(cx.state()) {
            cx.dispatch(Action::ShowPins(false));
        }
        if cx.state().thread_list().is_some() {
            cx.dispatch(Action::ShowThreads(false));
        }
        if people_open(cx.state()) {
            cx.dispatch(Action::CloseAddPeople);
        }
    }

    /// Whether a popover is open, for Escape.
    pub fn is_open(&self, state: &AppState) -> bool {
        pins_open(state)
            || people_open(state)
            || state.thread_list().is_some()
            || self.topic.is_some()
    }
}

impl Popovers {
    fn threads_sync(&mut self, app: &backcord_core::application::Application) {
        let Some(list) = app.state.thread_list() else {
            if self.threads_shown.take().is_some() {
                self.threads = Vec::new();
            }
            self.threads_offset = 0.0;
            return;
        };
        let sections = app.thread_sections().unwrap_or_default();
        let found = list.search.as_ref().map(|search| &search.found);
        let now = backcord_core::clock::now_ms();
        let mut hasher = std::hash::DefaultHasher::new();
        (&sections, found, now / 60_000).hash(&mut hasher);
        let shown = hasher.finish();
        if self.threads_shown == Some(shown) {
            return;
        }
        self.threads_shown = Some(shown);
        let mut rows = Vec::new();
        if let Some(Some(Ok(found))) = found {
            rows.extend(found.iter().map(|thread| thread_row(thread, now)));
        } else {
            let headed = [
                (&sections.joined, "joined thread", "joined threads"),
                (
                    &sections.other,
                    "other active thread",
                    "other active threads",
                ),
            ];
            for (threads, one, many) in headed {
                let heading = match threads.len() {
                    1 => format!("1 {one}"),
                    count => format!("{count} {many}"),
                };
                section(
                    &mut rows,
                    threads,
                    backcord_iced_kit::i18n::t(heading).to_uppercase(),
                    now,
                );
            }
            section(
                &mut rows,
                &sections.older,
                backcord_iced_kit::i18n::tr("OLDER THREADS").into(),
                now,
            );
        }
        self.threads = rows;
    }

    fn people_sync(&mut self, state: &AppState) {
        let picker = state
            .add_people
            .as_ref()
            .filter(|picker| state.selected.as_ref() == Some(&picker.room));
        let Some(picker) = picker else {
            if self.people_shown.take().is_some() {
                self.people = Vec::new();
            }
            return;
        };
        // Friends' presence changes often; the rows are built again only
        // when what they show changed.
        let friends = state.addable_friends();
        let mut hasher = std::hash::DefaultHasher::new();
        (&friends, &picker.chosen).hash(&mut hasher);
        let shown = Some(hasher.finish());
        if shown == self.people_shown {
            return;
        }
        let rows = friends
            .into_iter()
            .map(|friend| PickRow {
                id: friend.id.clone(),
                name: friend.name.clone(),
                avatar: friend.avatar.clone(),
                presence: friend.presence,
                chosen: picker.chosen.contains(&friend.id),
            })
            .collect();
        self.people = rows;
        self.people_shown = shown;
    }
}

/// Whether the open conversation's pins show.
pub(crate) fn pins_open(state: &AppState) -> bool {
    state
        .pins
        .as_ref()
        .is_some_and(|pins| state.selected.as_ref() == Some(&pins.room))
}

/// Whether Select Friends shows for the open conversation.
pub(crate) fn people_open(state: &AppState) -> bool {
    state
        .add_people
        .as_ref()
        .is_some_and(|picker| state.selected.as_ref() == Some(&picker.room))
}

/// The topic in full, while it shows: whose, where its line was, and its
/// Markdown with its line breaks, laid out as it opens and again when it
/// changes.
struct TopicShown {
    room: String,
    under: iced::Rectangle,
    body: Body,
    /// The topic laid out.
    of: std::sync::Arc<backcord_core::chat::Topic>,
}

fn topic_body(topic: &backcord_core::chat::Topic, mention: iced::Color) -> Body {
    let mut body = markdown::parse_among(
        &topic.body,
        &topic.mentions,
        &topic.emoji,
        rgb(mention),
        "topic",
        |_| true,
    );
    markdown::with_emoji(&mut body, &topic.emoji);
    body
}

/// A thread as its list shows it: an active one with its newest message,
/// an archived one with who started it, as Discord's client does.
struct ThreadRow {
    room: String,
    heading: Option<String>,
    name: String,
    private: bool,
    archived: bool,
    /// Who wrote its newest message, or started it: name, avatar, colour.
    person: Option<(String, String, Option<u32>)>,
    lead: &'static str,
    text: String,
    /// The custom emoji in its text.
    emoji: Vec<backcord_core::chat::CustomEmoji>,
    time: String,
    members: u32,
    avatars: Vec<String>,
}

/// A friend who can be added.
struct PickRow {
    id: String,
    name: String,
    avatar: Option<String>,
    presence: Option<Presence>,
    chosen: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Pins,
    Threads,
    AddPeople,
    /// The header's line of a channel's topic was clicked.
    Topic,
    Close,
    Jump(String),
    /// A pin's X: unpin it, asking first unless Shift is held.
    Unpin(String),
    /// Try again, on pins that didn't come; and Show more under those that
    /// did.
    PinsAgain,
    MorePins,
    /// A listed thread: in its place, or with Shift beside the channel.
    OpenThread(String),
    ThreadsQuery(String),
    SearchThreads,
    ThreadsScrolled(f32, f32, f32),
    /// Show more under the threads, or Try again on a page that failed.
    MoreThreads,
    CreateThread,
    PeopleQuery(String),
    Choose(String),
    Add,
    /// The group that already holds those chosen, to open in place of
    /// another.
    OpenGroup(String),
    /// A group's "Or, send an invite link": Create, and Copy.
    MakeLink,
    CopyLink(String),
    /// The header's More, for a thread open in its place.
    ThreadMore,
}

/// The header's button the last press was on, if it was on one.
pub fn header_button(app: &App) -> Option<iced::Rectangle> {
    let button = app.header_spot.get();
    button.contains(app.pressed.get()).then_some(button)
}

/// The popovers': each opens from the header's button pressed, its right
/// edge, or from the press if opened from elsewhere; a thread's More opens
/// with the menus.
pub fn popover_event(app: &mut App, event: Event) -> Task<Message> {
    if let Event::ThreadMore = event {
        let Some(room) = app.client.state().selected.clone() else {
            return Task::none();
        };
        return crate::place_menus::open_thread_more(app, &room, app.pressed.get());
    }
    let right = header_button(app).map_or(
        app.pressed.get().x + crate::header::BUTTON / 2.0,
        |button| button.x + button.width,
    );
    let under = app.call.spot.get();
    let mut cx = crate::ctx::cx!(app);
    app.popovers.update(event, right, under, &mut cx)
}

/// Whether a popover is open, for Escape.
pub fn popover_open(app: &App) -> bool {
    app.popovers.is_open(app.client.state())
}

/// Builds the open popover's rows when what they show changed, and lets
/// go of a closed one's.
pub fn popovers_sync(app: &mut App) {
    let pinned: &[backcord_core::chat::ChatMessage] = match pins_open(app.client.state())
        .then(|| app.client.state().pins.as_ref())
        .flatten()
        .and_then(|pins| pins.messages.as_ref())
    {
        Some(Ok(pinned)) => pinned,
        _ => &[],
    };
    // Those that show: a page at a time, as a channel may have 250.
    let most = PINS_SHOWN + app.popovers.pins_more;
    let pinned = &pinned[..pinned.len().min(most)];
    let laid = &app.popovers.pins;
    let same = |(found, message): (&Found, &backcord_core::chat::ChatMessage)| {
        // The same message as it reads now: a pin edited since, or whose
        // picture came, is laid out again, and it alone.
        *found.message == *message
    };
    if laid.len() != pinned.len() || !laid.iter().zip(pinned).all(same) {
        let mut laid: std::collections::HashMap<String, Found> =
            std::mem::take(&mut app.popovers.pins)
                .into_iter()
                .map(|found| (found.message.item.clone(), found))
                .collect();
        let pins: Vec<Result<Found, _>> = pinned
            .iter()
            .map(|message| {
                laid.remove(&message.item)
                    .filter(|found| *found.message == *message)
                    .ok_or_else(|| std::sync::Arc::new(message.clone()))
            })
            .collect();
        app.popovers.pins = pins
            .into_iter()
            .map(|found| found.unwrap_or_else(|message| crate::found::found(app, message)))
            .collect();
    }
    app.popovers.threads_sync(&app.client.app);
    app.popovers.people_sync(app.client.state());
    // The topic goes with its room, or with the topic.
    let state = app.client.state();
    if app.popovers.topic.as_ref().is_some_and(|topic| {
        state.selected.as_deref() != Some(topic.room.as_str()) || state.topic.is_none()
    }) {
        app.popovers.topic = None;
    }
    // Changed while it's read, it reads as the channel's line does.
    if let (Some(shown), Some(topic)) = (&mut app.popovers.topic, &state.topic)
        && shown.of != *topic
    {
        shown.body = topic_body(topic, app.theme.mention);
        shown.of = topic.clone();
    }
}

/// The pictures the open popover and the search's results show: found
/// messages' authors, threads' people, friends to pick.
pub fn popover_pictures(app: &App) -> Vec<&str> {
    let found = app.popovers.pins.iter().map(|found| &found.message);
    let results = crate::search::searching_messages(app);
    let mut urls: Vec<&str> = found
        .chain(results)
        .filter_map(|message| message.avatar.as_deref())
        .collect();
    for entry in &app.popovers.threads {
        urls.extend(entry.person.as_ref().map(|(_, avatar, _)| avatar.as_str()));
        urls.extend(entry.avatars.iter().map(String::as_str));
        urls.extend(entry.emoji.iter().map(|emoji| emoji.picture.as_str()));
    }
    urls.extend(
        app.popovers
            .people
            .iter()
            .filter_map(|person| person.avatar.as_deref()),
    );
    urls
}

/// The open popover, placed under its button.
pub fn view<'a>(
    popovers: &'a Popovers,
    name: &'a str,
    cx: Ctx<'a>,
) -> Option<Element<'a, Message>> {
    View {
        s: popovers,
        name,
        cx,
    }
    .layer()
}

/// The popovers' view: their state, the open room's name and the view
/// context.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Popovers,
    name: &'a str,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn layer(self) -> Option<Element<'a, Message>> {
        if let Some(topic) = &self.s.topic {
            return Some(self.topic_layer(topic));
        }
        let (panel, width, most) = if pins_open(self.cx.state) {
            (self.pins_view(), PINS_WIDTH, PINS_MOST)
        } else if self.cx.state.thread_list().is_some() {
            // As Discord's: 35% of the window wide, from 480 to 600 px.
            let width = (self.cx.look.window.width * 0.35).clamp(480.0, 600.0);
            (self.threads_view(), width, self.threads_height())
        } else if people_open(self.cx.state) {
            (self.people_view(), PEOPLE_WIDTH, PEOPLE_MOST)
        } else {
            return None;
        };
        let width = width.min(self.cx.look.window.width - 2.0 * MARGIN);
        let top = crate::header::HEIGHT + GAP;
        let x = (self.s.right - width)
            .min(self.cx.look.window.width - width - MARGIN)
            .max(MARGIN);
        let height = most.min(self.cx.look.window.height - top - 2.0 * MARGIN);
        let panel = container(panel).width(width).max_height(height);
        let panel = if self.cx.state.thread_list().is_some() || people_open(self.cx.state) {
            panel.height(height)
        } else {
            panel
        };
        Some(
            stack![
                controls::outside(Message::Popover(Event::Close), false),
                placed(crate::widgets::motion::grow(panel), x, top),
            ]
            .into(),
        )
    }

    /// A popover's frame: its icon, heading and detail over a line, Close,
    /// and what it holds; as tall as what it holds, or as its place with
    /// `fill`.
    pub fn frame(
        self,
        fill_place: bool,
        icon: Icon,
        heading: Element<'a, Message>,
        detail: Option<String>,
        end: Option<Element<'a, Message>>,
        body: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tall = detail.is_some();
        let mut words = column![heading].spacing(2);
        if let Some(detail) = detail {
            words = words.push(elide(detail).size(14).color(theme.muted));
        }
        let mut head = row![
            self.cx.look.glyph(icon, 20, theme.secondary),
            container(words).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(end) = end {
            head = head.push(end);
        }
        head = head.push(
            self.cx
                .look
                .icon_button(
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Close"),
                    Message::Popover(Event::Close),
                )
                .below(),
        );
        let panel_ground = theme.panel;
        let head = column![
            container(head)
                .padding(Padding::ZERO.left(16).right(10))
                .height(if tall { HEAD_DETAIL } else { HEAD } - 1.0)
                .align_y(Alignment::Center)
                .style(move |_| {
                    crate::style::rounded(
                        panel_ground,
                        crate::style::corners([RADIUS, RADIUS, 0.0, 0.0]),
                    )
                }),
            bar(theme.edge, Length::Fill, 1),
        ];
        let (ground, edge) = (theme.sidebar, theme.edge);
        let panel = container(column![head, body])
            .height(if fill_place {
                Length::Fill
            } else {
                Length::Shrink
            })
            .clip(true)
            .style(move |_| container::Style {
                shadow: raised_shadow(),
                ..crate::style::rounded(ground, RADIUS)
            });
        iced::widget::opaque(controls::edged(panel, edge, RADIUS))
    }

    fn heading(self, words: &'a str) -> Element<'a, Message> {
        elide(words)
            .size(16)
            .font(BOLD)
            .color(self.cx.look.theme.text)
            .into()
    }

    /// A small button at a list's foot, in the middle: Show more, Try again.
    fn foot(self, words: &'static str, message: Event) -> Element<'a, Message> {
        container(
            controls::action(
                self.cx.look.theme,
                words,
                Kind::Plain,
                Some(Message::Popover(message)),
            )
            .small(),
        )
        .padding(8)
        .center_x(Length::Fill)
        .into()
    }

    /// Why a list didn't come, and Try again, which sends `again`.
    fn failed(self, icon: Option<Icon>, note: String, again: Event) -> Element<'a, Message> {
        column![
            self.note(icon, note),
            container(self.foot(backcord_iced_kit::i18n::tr("Try again"), again))
                .padding(Padding::ZERO.bottom(16)),
        ]
        .into()
    }

    /// A note in a popover's place: while it loads, why it failed.
    fn note(self, icon: Option<Icon>, note: String) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut note_column = column![].spacing(12).align_x(Alignment::Center);
        if let Some(icon) = icon {
            note_column = note_column.push(self.cx.look.glyph(icon, 40, theme.faint));
        }
        note_column = note_column.push(text(note).size(14).color(theme.muted).center());
        container(note_column)
            .padding(24)
            .width(Length::Fill)
            .height(172)
            .center_x(Length::Fill)
            .center_y(172)
            .into()
    }

    /// A list on its way: the shapes of its rows, under `note`.
    fn coming(self, note: String) -> Element<'a, Message> {
        container(crate::form::coming(self.cx.look.theme, note))
            .padding(16)
            .width(Length::Fill)
            .into()
    }

    /// Discord's answer to a channel with no pins: a big pin and a line,
    /// and its tip on a lighter band under them.
    fn no_pins(self, note: String) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let place = container(
            column![
                self.cx.look.glyph(Icon::Pin, 80, theme.faint),
                text(note).size(16).font(BOLD).color(theme.text).center(),
            ]
            .spacing(20)
            .align_x(Alignment::Center),
        )
        .padding(32)
        .width(Length::Fill)
        .height(228)
        .center_x(Length::Fill)
        .center_y(228);
        let ground = theme.panel;
        let tip = container(
            column![
                text(backcord_iced_kit::i18n::tr("Protip:"))
                    .size(14)
                    .font(BOLD)
                    .color(crate::style::green(theme, 0x5eb479)),
                text(backcord_iced_kit::i18n::tr("Users with the \"Pin Messages\" permission can pin a message from its context menu."))
                    .size(14)
                    .color(theme.text)
                    .center(),
            ]
            .spacing(2)
            .align_x(Alignment::Center),
        )
        .padding(Padding {
            top: 16.0,
            right: 16.0,
            bottom: 17.0,
            left: 16.0,
        })
        .width(Length::Fill)
        .height(103)
        .center_x(Length::Fill)
        .center_y(103)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            ..Default::default()
        });
        column![place, tip].into()
    }

    fn pins_view(self) -> Element<'a, Message> {
        let state = self.cx.state;
        let pins = state.pins.as_ref().map(|pins| &pins.messages);
        let note = match pins {
            Some(None) => {
                Some(backcord_iced_kit::i18n::tr("Loading pinned messages...").to_owned())
            }
            Some(Some(Err(error))) => Some(backcord_iced_kit::i18n::t(error)),
            Some(Some(Ok(pinned))) if pinned.is_empty() => Some(
                if state.selected_room().is_some_and(|room| room.direct) {
                    backcord_iced_kit::i18n::tr(
                        "This conversation doesn't have any pinned messages yet.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "This channel doesn't have any pinned messages yet.",
                    )
                }
                .to_owned(),
            ),
            _ => None,
        };
        let none = matches!(pins, Some(Some(Ok(pinned))) if pinned.is_empty());
        let body = match note {
            Some(note) if matches!(pins, Some(None)) => self.coming(note),
            Some(note) if none => self.no_pins(note),
            Some(note) => self.failed(Some(Icon::Pin), note, Event::PinsAgain),
            None => {
                // A page at a time: a channel may have 250.
                let most = PINS_SHOWN + self.s.pins_more;
                let cards = self.s.pins.iter().take(most).map(|found| {
                    let item = &found.message.item;
                    crate::found::found_card(
                        self.cx,
                        found,
                        Message::Popover(Event::Jump(item.clone())),
                        self.cx
                            .app
                            .unpins(item)
                            .then(|| Message::Popover(Event::Unpin(item.clone()))),
                    )
                });
                let mut list = column(cards).spacing(8).padding(12);
                if matches!(pins, Some(Some(Ok(pinned))) if pinned.len() > most) {
                    list = list
                        .push(self.foot(backcord_iced_kit::i18n::tr("Show more"), Event::MorePins));
                }
                scroll_view(list).into()
            }
        };
        self.frame(
            false,
            Icon::Pin,
            self.heading(backcord_iced_kit::i18n::tr("Pinned Messages")),
            None,
            None,
            body,
        )
    }

    /// The topic in full, under its line, its left edge level with the
    /// line's; its text scrolls past 400 px or the window's room.
    fn topic_layer(self, topic: &'a TopicShown) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let width = TOPIC_WIDTH.min(self.cx.look.window.width - 2.0 * MARGIN);
        let x = topic
            .under
            .x
            .min(self.cx.look.window.width - width - MARGIN)
            .max(MARGIN);
        let top = topic.under.y + topic.under.height + GAP;
        let most = TOPIC_MOST.min(self.cx.look.window.height - top - 16.0);
        let look = crate::markdown::Look {
            size: TOPIC_TEXT,
            line_height: TOPIC_LINE,
            ink: theme.text,
        };
        let body =
            scroll_view(container(self.cx.body_view(&topic.body, usize::MAX, 0, look)).padding(16));
        let name = self.name;
        let panel = self.frame(
            false,
            Icon::Hash,
            self.heading(name),
            None,
            None,
            body.into(),
        );
        stack![
            controls::outside(Message::Popover(Event::Close), false),
            placed(
                crate::widgets::motion::grow(container(panel).width(width).max_height(most)),
                x,
                top,
            ),
        ]
        .into()
    }

    fn threads_view(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let app = &self.cx.app;
        let state = self.cx.state;
        let Some(list) = state.thread_list() else {
            return Space::new().into();
        };
        let searchable = app.may(&list.room, Permission::ReadHistory);
        let (public, private) = app.thread_starts(&list.room);
        let can_create = public || private;
        let mut heading = row![
            text(backcord_iced_kit::i18n::tr("Threads"))
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if searchable {
            heading = heading
                .push(bar(theme.line, 1, 24))
                .push(crate::search::search_field(
                    self.cx,
                    THREADS_SEARCH,
                    backcord_iced_kit::i18n::tr("Search for Thread Name"),
                    &self.s.threads_query,
                    |query| Message::Popover(Event::ThreadsQuery(query)),
                    Message::Popover(Event::SearchThreads),
                    Message::Popover(Event::ThreadsQuery(String::new())),
                ));
        }
        let create = can_create.then(|| {
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Create"),
                Kind::Primary,
                Some(Message::Popover(Event::CreateThread)),
            )
            .small()
            .into()
        });
        let sections_empty = self.s.threads.is_empty();
        let found = list.search.as_ref().map(|search| &search.found);
        let note = match found {
            Some(None) => Some(backcord_iced_kit::i18n::tr("Searching...").to_owned()),
            Some(Some(Err(error))) => Some(backcord_iced_kit::i18n::t(error)),
            Some(Some(Ok(_))) if sections_empty => {
                Some(backcord_iced_kit::i18n::tr("No results found").to_owned())
            }
            Some(Some(Ok(_))) => None,
            None if sections_empty && list.loading => {
                Some(backcord_iced_kit::i18n::tr("Loading threads...").into())
            }
            None if sections_empty => list.error.as_ref().map(backcord_iced_kit::i18n::t),
            None => None,
        };
        let body: Element<'a, Message> = if let Some(note) = note {
            match found {
                None if list.loading => self.coming(note),
                None => self.failed(None, note, Event::MoreThreads),
                Some(Some(Err(_))) => self.failed(None, note, Event::SearchThreads),
                Some(_) => self.note(None, note),
            }
        } else if sections_empty {
            let mut empty = column![
                self.cx.look.glyph(Icon::Thread, 48, theme.faint),
                text(backcord_iced_kit::i18n::tr("There are no threads."))
                    .size(18)
                    .font(BOLD)
                    .color(theme.text),
                text(backcord_iced_kit::i18n::tr(
                    "Stay focused on a conversation with a thread - a temporary text channel."
                ))
                .size(14)
                .color(theme.muted)
                .center(),
            ]
            .spacing(8)
            .align_x(Alignment::Center);
            if can_create {
                empty = empty.push(
                    container(controls::action(
                        theme,
                        backcord_iced_kit::i18n::tr("Create Thread"),
                        Kind::Primary,
                        Some(Message::Popover(Event::CreateThread)),
                    ))
                    .padding(Padding::ZERO.top(8)),
                );
            }
            container(empty).padding(32).center_x(Length::Fill).into()
        } else {
            let mut rows = column![self.thread_rows()];
            if list.page_coming() {
                rows = rows.push(
                    container(
                        text(backcord_iced_kit::i18n::tr("Loading..."))
                            .size(14)
                            .color(theme.muted),
                    )
                    .padding(8)
                    .center_x(Length::Fill),
                );
            } else if list.wants_more() {
                // For a list too short to scroll, or a page that failed.
                rows = rows.push(self.foot(
                    if list.page_error().is_some() {
                        backcord_iced_kit::i18n::tr("Try again")
                    } else {
                        backcord_iced_kit::i18n::tr("Show more")
                    },
                    Event::MoreThreads,
                ));
            }
            scroll_view(rows)
                .id(THREADS_LIST)
                .on_scroll(|viewport| {
                    Message::Popover(Event::ThreadsScrolled(
                        viewport.absolute_offset().y,
                        viewport.bounds().height,
                        viewport.content_bounds().height,
                    ))
                })
                .into()
        };
        self.frame(true, Icon::Thread, heading.into(), None, create, body)
    }

    /// The threads and their sections' headings, only those near the view
    /// built: a busy channel has thousands.
    fn thread_rows(self) -> crate::widgets::Rows<'a, Message> {
        let theme = self.cx.look.theme;
        let entries = &self.s.threads;
        let tops = thread_tops(entries);
        let total = tops.last().map_or(0.0, |top| top + THREAD_SLOT);
        // The view is no taller than the window.
        let tall = self.cx.look.window.height;
        let offset = self.s.threads_offset.min((total - tall).max(0.0));
        let (from, to) = (offset - NEAR_END, offset + tall + NEAR_END);
        let first = tops.partition_point(|top| top + THREAD_SLOT < from);
        let mut rows = crate::widgets::Rows::new(total);
        for (index, (entry, top)) in entries.iter().zip(tops).enumerate().skip(first) {
            if top > to {
                break;
            }
            if let Some(heading) = &entry.heading {
                rows.push(
                    u64::MAX - index as u64,
                    top - HEADING,
                    HEADING,
                    container(
                        elide(heading.as_str())
                            .size(12)
                            .font(BOLD)
                            .color(theme.muted),
                    )
                    .padding(Padding::ZERO.left(16).right(16))
                    .align_y(Alignment::End),
                );
            }
            rows.push(index as u64, top, THREAD_SLOT, self.thread_card(entry));
        }
        rows
    }

    /// The threads list's height, as Discord's: as tall as its rows, from
    /// 400 px to 80% of the window.
    fn threads_height(self) -> f32 {
        let rows = thread_tops(&self.s.threads)
            .last()
            .map_or(TOP, |top| top + THREAD_SLOT);
        let under = self.cx.state.thread_list().map_or(0.0, |list| {
            if list.page_coming() {
                34.0
            } else if list.wants_more() {
                MORE
            } else {
                0.0
            }
        });
        let fit = HEAD + 1.0 + rows + under;
        fit.max(400.0).min(self.cx.look.window.height * 0.8)
    }

    /// A thread's card in the list.
    fn thread_card(self, entry: &'a ThreadRow) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut name = row![].spacing(6).align_y(Alignment::Center);
        if entry.private {
            name = name.push(self.cx.look.glyph(Icon::Lock, 14, theme.muted));
        }
        name = name.push(
            elide(entry.name.as_str())
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text),
        );
        let mut line = row![].align_y(Alignment::Center);
        if let Some((person, avatar, _)) = &entry.person {
            line = line.push(self.cx.face(Face::new(
                (!avatar.is_empty()).then_some(avatar.as_str()),
                person,
                16.0,
            )));
            line = line.push(Space::new().width(6));
        } else if entry.archived {
            line = line
                .push(self.cx.look.glyph(Icon::Thread, 14, theme.muted))
                .push(Space::new().width(6));
        }
        if !entry.lead.is_empty() {
            line = line.push(text(entry.lead).size(14).color(theme.muted));
        }
        let mut said = row![].align_y(Alignment::Center);
        if let Some((person, _, color)) = &entry.person {
            said = said.push(
                elide(person.as_str())
                    .size(14)
                    .font(SEMIBOLD)
                    .color(color.map_or(theme.secondary, hex))
                    .shrink(),
            );
        }
        if !entry.text.is_empty() {
            let lead = if entry.person.is_some() { ": " } else { "" };
            said = said.push(self.cx.inline_emoji_line(
                &[lead],
                &entry.text,
                &entry.emoji,
                markdown::Look {
                    size: 14.0,
                    line_height: 18.0,
                    ink: theme.muted,
                },
                18,
                true,
            ));
        }
        // The time keeps its place after a long message cut short.
        let time = if entry.person.is_some() || !entry.text.is_empty() {
            format!(" • {}", entry.time)
        } else {
            entry.time.clone()
        };
        said = said.push(
            text(time)
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
        );
        line = line.push(container(said).width(Length::Fill));
        let mut content = row![column![name, line].spacing(6).width(Length::Fill)]
            .spacing(16)
            .align_y(Alignment::Center);
        if entry.members > 0 {
            let mut faces = stack![
                Space::new()
                    .width(12.0 * entry.avatars.len() as f32 + 8.0)
                    .height(20)
            ];
            for (index, avatar) in entry.avatars.iter().enumerate() {
                faces = faces.push(placed(
                    self.cx.face(Face::new(Some(avatar.as_str()), "", 18.0)),
                    index as f32 * 12.0 + 1.0,
                    1.0,
                ));
            }
            content = content.push(
                row![
                    faces,
                    text(entry.members.to_string())
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.muted)
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let (rest, lit, edge, edge_lit) = (theme.hover, theme.raised, theme.line, theme.active);
        let card = button(
            container(content)
                .padding([0, 16])
                .height(THREAD_CARD)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .on_press(Message::Popover(Event::OpenThread(entry.room.clone())))
        .style(crate::controls::outlined_lit_style(
            rest, lit, edge, edge_lit, 8.0,
        ));
        let card = crate::widgets::press::key_button(
            entry.name.as_str(),
            theme.text,
            8.0,
            Some(Message::Popover(Event::OpenThread(entry.room.clone()))),
            card,
        );
        container(card)
            .padding(
                Padding::ZERO
                    .left(16)
                    .right(16)
                    .bottom(THREAD_SLOT - THREAD_CARD),
            )
            .into()
    }

    fn people_view(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let Some(picker) = state.add_people.as_ref() else {
            return Space::new().into();
        };
        let room = state.group_room();
        let chosen = picker.chosen.len();
        let left = room.saturating_sub(chosen);
        let detail = match left {
            0 => backcord_iced_kit::i18n::tr("This group has no room for more.").to_owned(),
            1 => backcord_iced_kit::i18n::tr("You can add 1 more friend.").to_owned(),
            left => backcord_iced_kit::i18n::t(format!("You can add {left} more friends.")),
        };
        let field = controls::field(
            theme,
            PEOPLE_FIELD,
            backcord_iced_kit::i18n::tr("Type the name of a friend"),
            &self.s.people_query,
            false,
            true,
        )
        .size(16)
        .padding([8, 10])
        .on_input(|query| Message::Popover(Event::PeopleQuery(query)));
        let field = if chosen > 0 && !picker.adding {
            field.on_submit(Message::Popover(Event::Add))
        } else {
            field
        };
        let mut list = column![].spacing(2);
        for person in &self.s.people {
            let can_choose = !picker.adding && (person.chosen || chosen < room);
            list = list.push(self.pick_row(person, can_choose));
        }
        if self.s.people.is_empty() {
            let words = if self.s.people_query.is_empty() {
                backcord_iced_kit::i18n::tr("All your friends are here already.")
            } else {
                backcord_iced_kit::i18n::tr("No friends match.")
            };
            list = list.push(container(text(words).size(14).color(theme.secondary)).padding(8));
        }
        let mut body = column![
            field,
            scroll_view(list.padding(Padding::ZERO.right(12))).height(Length::Fill),
        ]
        .spacing(8)
        .padding(12);
        if let Some(error) = &picker.error {
            body = body.push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        if let Some((room, name)) = picker.same.as_ref().filter(|_| !picker.adding) {
            let sunken = theme.sunken;
            body = body.push(
                container(
                    row![
                        column![
                            text(backcord_iced_kit::i18n::tr(
                                "You already have a group with these people"
                            ))
                            .size(12)
                            .color(theme.secondary),
                            elide(name.as_str()).size(14).font(MEDIUM).color(theme.text),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        controls::action(
                            theme,
                            backcord_iced_kit::i18n::tr("Open"),
                            Kind::Plain,
                            Some(Message::Popover(Event::OpenGroup(room.clone()))),
                        )
                        .small(),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .style(move |_| crate::style::rounded(sunken, 8)),
            );
        }
        let label = if picker.adding {
            backcord_iced_kit::i18n::tr("Adding...")
        } else if state.one_to_one().is_some() {
            backcord_iced_kit::i18n::tr("Create Group DM")
        } else {
            backcord_iced_kit::i18n::tr("Add to Group")
        };
        body = body.push(
            controls::action(
                theme,
                label,
                Kind::Primary,
                (chosen > 0 && !picker.adding).then_some(Message::Popover(Event::Add)),
            )
            .wide(38.0),
        );
        // A group's invite link, as Discord's "Or, send an invite link".
        if state.one_to_one().is_none() {
            body = body.push(self.group_link(picker));
        }
        self.frame(
            true,
            Icon::UserPlus,
            self.heading(backcord_iced_kit::i18n::tr("Select Friends")),
            Some(detail),
            None,
            body.height(Length::Fill).into(),
        )
    }

    /// "Or, send an invite link": the link in its box with Copy once made
    /// (Copied a moment after), or Create; it lasts a day.
    fn group_link(self, picker: &'a backcord_core::application::AddPeople) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let (shown, button) = match &picker.link {
            Some(link) => {
                let copied = self.s.link_copied.as_deref() == Some(link.as_str());
                (
                    // Stream Proof: Copy still takes the link.
                    text(if crate::hide_personal::streaming(self.cx) {
                        crate::hide_personal::dots(link)
                    } else {
                        link.clone()
                    })
                    .size(14)
                    .color(theme.text),
                    controls::action(
                        theme,
                        if copied { tr("Copied") } else { tr("Copy") },
                        if copied { Kind::Plain } else { Kind::Primary },
                        Some(Message::Popover(Event::CopyLink(link.clone()))),
                    )
                    .small(),
                )
            }
            None => (
                text("https://discord.gg/example")
                    .size(14)
                    .color(theme.faint),
                controls::action(
                    theme,
                    tr("Create"),
                    Kind::Primary,
                    (!picker.making_link).then_some(Message::Popover(Event::MakeLink)),
                )
                .small(),
            ),
        };
        let sunken = theme.sunken;
        let field = container(
            row![
                container(shown.wrapping(iced::widget::text::Wrapping::None))
                    .width(Length::Fill)
                    .clip(true),
                button
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::ZERO.left(10).right(4).top(4).bottom(4))
        .style(move |_| crate::style::rounded(sunken, 8));
        let mut link = column![
            text(tr("Or, send an invite link"))
                .size(12)
                .font(BOLD)
                .color(theme.muted),
            field,
        ]
        .spacing(6);
        if picker.link.is_some() {
            link = link.push(
                text(tr("Your invite link expires in 1 day."))
                    .size(12)
                    .color(theme.muted),
            );
        }
        if let Some(error) = &picker.link_error {
            link = link.push(crate::form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        link.into()
    }

    /// A friend to choose: avatar with presence, name, and a box ticked
    /// once chosen.
    fn pick_row(self, person: &'a PickRow, can_choose: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let face = self.cx.face(
            Face::new(person.avatar.as_deref(), &person.name, 32.0).dot(
                person
                    .presence
                    .filter(|presence| *presence != Presence::Offline)
                    .map(|presence| {
                        (
                            presence,
                            crate::theme::rgb(theme.sidebar),
                            iced::Point::new(20.0, 20.0),
                        )
                    }),
            ),
        );
        let content = row![
            face,
            container(elide(person.name.as_str()).size(16).font(MEDIUM).color(
                if can_choose || person.chosen {
                    theme.text
                } else {
                    theme.faint
                }
            ))
            .width(Length::Fill),
            self.cx.look.checkbox(person.chosen, false),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let row = button(
            container(content)
                .padding([0, 8])
                .height(PERSON_ROW)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .on_press_maybe(can_choose.then(|| Message::Popover(Event::Choose(person.id.clone()))))
        .style(controls::lit_style(None, theme.hover, 6.0));
        crate::widgets::press::press(
            person.name.as_str(),
            crate::widgets::press::Role::Switch(person.chosen),
            theme.text,
            can_choose.then(|| Message::Popover(Event::Choose(person.id.clone()))),
        )
        .round(6.0, -1.0)
        .wrap(row)
    }
}

/// Where each thread's card starts in the list, its section's heading over
/// it.
fn thread_tops(threads: &[ThreadRow]) -> Vec<f32> {
    let mut next = 0.0;
    threads
        .iter()
        .enumerate()
        .map(|(index, thread)| {
            let top = next
                + match (&thread.heading, index) {
                    (Some(_), 0) => FIRST_GAP + HEADING,
                    (Some(_), _) => HEADING_GAP + HEADING,
                    (None, 0) => TOP,
                    (None, _) => 0.0,
                };
            next = top + THREAD_SLOT;
            top
        })
        .collect()
}

/// A section of a list of threads: its heading over the first.
fn section(rows: &mut Vec<ThreadRow>, threads: &[ListedThread], heading: String, now: u64) {
    for (index, thread) in threads.iter().enumerate() {
        let mut row = thread_row(thread, now);
        if index == 0 {
            row.heading = Some(heading.clone());
        }
        rows.push(row);
    }
}

fn thread_row(thread: &ListedThread, now: u64) -> ThreadRow {
    let ago = backcord_iced_kit::i18n::t(ago(thread.active_ms, now));
    let (person, lead, words, time) = match (&thread.recent, &thread.owner, thread.archived) {
        (Some(recent), _, false) => (Some(&recent.author), "", recent.text.as_str(), ago),
        (None, _, false) => (
            None,
            "",
            backcord_iced_kit::i18n::tr("No recent messages"),
            ago,
        ),
        (_, Some(owner), true) => (
            Some(owner),
            backcord_iced_kit::i18n::tr("Started by "),
            "",
            backcord_iced_kit::i18n::t(format!("Last active {ago}")),
        ),
        (_, None, true) => (
            None,
            "",
            "",
            backcord_iced_kit::i18n::t(format!("Last active {ago}")),
        ),
    };
    ThreadRow {
        room: thread.room.clone(),
        heading: None,
        name: thread.name.clone(),
        private: thread.private,
        archived: thread.archived,
        person: person.map(|person| (person.name.clone(), person.avatar.clone(), person.color)),
        lead,
        text: words.to_owned(),
        emoji: thread
            .recent
            .as_ref()
            .filter(|_| !thread.archived)
            .map(|recent| recent.emoji.clone())
            .unwrap_or_default(),
        time,
        members: thread.members,
        avatars: thread.member_avatars.clone(),
    }
}

/// How long ago, as a thread's row says it.
pub fn ago(at_ms: u64, now_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(at_ms) / 1000;
    match seconds {
        seconds if seconds < 60 => format!("{seconds}s ago"),
        seconds if seconds < 3600 => format!("{}m ago", seconds / 60),
        seconds if seconds < 86400 => format!("{}h ago", seconds / 3600),
        seconds if seconds <= 30 * 86400 => format!("{}d ago", seconds / 86400),
        seconds if seconds < 365 * 86400 => ">30d ago".into(),
        _ => ">1y ago".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{ThreadRow, ago, thread_tops};

    #[test]
    fn threads_start_under_their_sections_headings() {
        let row = |heading: Option<&str>| ThreadRow {
            room: String::new(),
            heading: heading.map(str::to_owned),
            name: String::new(),
            private: false,
            archived: false,
            person: None,
            lead: "",
            text: String::new(),
            emoji: Vec::new(),
            time: String::new(),
            members: 0,
            avatars: Vec::new(),
        };
        let sections = [row(Some("1 JOINED")), row(None), row(Some("OLDER"))];
        assert_eq!(thread_tops(&sections), [32.0, 112.0, 256.0]);
        assert_eq!(thread_tops(&[row(None), row(None)]), [16.0, 96.0]);
    }

    #[test]
    fn a_threads_time_reads_as_discords() {
        let now = 400 * 86_400_000;
        assert_eq!(ago(now - 5_000, now), "5s ago");
        assert_eq!(ago(now - 120_000, now), "2m ago");
        assert_eq!(ago(now - 3 * 3_600_000, now), "3h ago");
        assert_eq!(ago(now - 30 * 86_400_000, now), "30d ago");
        assert_eq!(ago(now - 31 * 86_400_000, now), ">30d ago");
        assert_eq!(ago(0, now), ">1y ago");
    }
}
