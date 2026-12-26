//! Messenger Skin (`settings/pages/fun_extras_page.rs`): in Direct Messages
//! the sidebar shows a buddy list, as the old messengers did: the friend
//! groups made in Friends first, then everyone else by status, then the
//! group chats. A click opens the conversation in a window of its own
//! (Pop Out Chat, when it's on) and the buzzer sends a nudge, a message
//! [`NUDGE`] which shakes the window and buzzes for anyone with this skin
//! who sees it come.

use std::collections::{HashMap, HashSet};

use backcord_core::{
    application::{AppState, Navigation},
    chat::Presence,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length,
    widget::{button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    friends::sections::FriendGroup,
    fun_extras::{Event, NUDGE},
    layout::Prefs,
    pictures::{Icon, Mark},
    settings::fun_extras_page::{self as plugins, FunExtras},
    widgets::{
        Pic,
        press::{Listed, Role, press},
    },
};

/// Someone on the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buddy {
    /// Their user id; empty for a group chat.
    pub user: String,
    pub name: String,
    pub presence: Option<Presence>,
    /// What they're doing, or their custom status.
    pub line: Option<String>,
    /// Their DM, when there is one.
    pub room: Option<String>,
    pub unread: bool,
}

/// A part of the list: its title (a friend group's name, or English for
/// the window to translate) and who's in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    /// A friend group's, whose name isn't translated.
    pub group: bool,
    pub buddies: Vec<Buddy>,
}

/// Whether the skin shows: on, in Direct Messages, in the main window,
/// unless the classic list was asked for.
pub fn shows(prefs: &Prefs, state: &AppState) -> bool {
    plugins::is_on(prefs, FunExtras::Messenger)
        && plugins::text_of(prefs, plugins::MSN_CLASSIC) != "on"
        && matches!(state.navigation, Navigation::DirectMessages)
        && !crate::chatwin::is_child()
}

/// Whether a message's words are a nudge.
pub fn is_nudge(body: &str) -> bool {
    body.contains('📳') && body.contains("Nudge!")
}

/// The list: friend groups, then Online, Away, Busy and Offline, then the
/// group chats; each by name. Someone in a group isn't listed again by
/// status.
pub fn sections(state: &AppState, groups: &[FriendGroup]) -> Vec<Section> {
    let mut rooms: HashMap<&str, &backcord_core::chat::ChatRoom> = HashMap::new();
    let mut group_chats = Vec::new();
    for room in state.rooms.iter().filter(|room| room.direct) {
        match room.person.as_deref() {
            Some(person) => {
                rooms.insert(person, room);
            }
            None => group_chats.push(Buddy {
                user: String::new(),
                name: room.name.clone(),
                presence: None,
                line: None,
                room: Some(room.id.clone()),
                unread: room.unread > 0 || room.mentions > 0,
            }),
        }
    }
    let mut buddies: Vec<Buddy> = Vec::new();
    let mut listed = HashSet::new();
    for friend in &state.friends {
        listed.insert(friend.id.as_str());
        let room = rooms.get(friend.id.as_str());
        buddies.push(Buddy {
            user: friend.id.clone(),
            name: friend.name.clone(),
            presence: friend
                .presence
                .or_else(|| room.and_then(|room| room.presence)),
            line: friend.activity.clone(),
            room: room.map(|room| room.id.clone()),
            unread: room.is_some_and(|room| room.unread > 0 || room.mentions > 0),
        });
    }
    for (person, room) in &rooms {
        if listed.contains(person) {
            continue;
        }
        buddies.push(Buddy {
            user: (*person).to_owned(),
            name: room.name.clone(),
            presence: room.presence,
            line: room.activity.clone(),
            room: Some(room.id.clone()),
            unread: room.unread > 0 || room.mentions > 0,
        });
    }
    let by_name = |buddy: &Buddy| buddy.name.to_lowercase();
    let mut sections = Vec::new();
    let mut grouped = HashSet::new();
    for group in groups {
        let mut inside: Vec<Buddy> = buddies
            .iter()
            .filter(|buddy| group.users.contains(&buddy.user))
            .cloned()
            .collect();
        if inside.is_empty() {
            continue;
        }
        inside.sort_by_cached_key(by_name);
        grouped.extend(inside.iter().map(|buddy| buddy.user.clone()));
        sections.push(Section {
            title: group.name.clone(),
            group: true,
            buddies: inside,
        });
    }
    for (title, fits) in [
        (
            "Online",
            &(|p: Option<Presence>| matches!(p, Some(Presence::Online | Presence::Mobile)))
                as &dyn Fn(Option<Presence>) -> bool,
        ),
        ("Away", &|p| matches!(p, Some(Presence::Idle))),
        ("Busy", &|p| matches!(p, Some(Presence::DoNotDisturb))),
        ("Offline", &|p| matches!(p, None | Some(Presence::Offline))),
    ] {
        let mut inside: Vec<Buddy> = buddies
            .iter()
            .filter(|buddy| !grouped.contains(&buddy.user) && fits(buddy.presence))
            .cloned()
            .collect();
        if inside.is_empty() {
            continue;
        }
        inside.sort_by_cached_key(by_name);
        sections.push(Section {
            title: title.to_owned(),
            group: false,
            buddies: inside,
        });
    }
    if !group_chats.is_empty() {
        group_chats.sort_by_cached_key(by_name);
        sections.push(Section {
            title: "Group Chats".to_owned(),
            group: false,
            buddies: group_chats,
        });
    }
    sections
}

/// With more people than this Offline starts folded: hundreds of rows for
/// people who aren't there would bury the group chats under them.
const OFFLINE_OPEN: usize = 25;

impl Section {
    /// Its name among the folds kept: a friend group may be called Online.
    pub fn key(&self) -> String {
        format!("{}{}", if self.group { "@" } else { "" }, self.title)
    }
}

/// Whether `section` is folded shut: as chosen in `kept` (a line each, its
/// key after `-` for shut or `+` for open), else only a long Offline.
pub fn folded(kept: &str, section: &Section) -> bool {
    let key = section.key();
    kept.lines()
        .find_map(|line| {
            line.strip_prefix('-')
                .map(|name| (name, true))
                .or_else(|| line.strip_prefix('+').map(|name| (name, false)))
                .filter(|(name, _)| *name == key)
                .map(|(_, shut)| shut)
        })
        .unwrap_or(
            !section.group && section.title == "Offline" && section.buddies.len() > OFFLINE_OPEN,
        )
}

/// `kept` with the section `key` folded shut, or opened.
pub fn fold(kept: &str, key: &str, shut: bool) -> String {
    let mut lines: Vec<String> = kept
        .lines()
        .filter(|line| line.get(1..) != Some(key))
        .map(str::to_owned)
        .collect();
    lines.push(format!("{}{key}", if shut { "-" } else { "+" }));
    lines.join("\n")
}

fn dot(presence: Option<Presence>, theme: &crate::theme::Theme) -> Color {
    match presence {
        Some(Presence::Online | Presence::Mobile) => crate::style::good(theme),
        Some(Presence::Idle) => theme.idle,
        Some(Presence::DoNotDisturb) => theme.dnd,
        _ => theme.faint,
    }
}

/// The buddy list, in place of the sidebar's DMs while the skin shows.
pub fn buddy_list(cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    if !shows(&cx.layout.prefs, cx.state) {
        return None;
    }
    let theme = cx.look.theme;
    let sections = sections(cx.state, &cx.layout.friends_list.groups);
    let mut list = column![].spacing(2).padding([8, 8]);
    if sections.is_empty() {
        list = list.push(
            text(tr("No buddies yet: friends and DMs show here."))
                .size(13)
                .color(theme.muted),
        );
    }
    let (hover, active, ground, ink, faint) = (
        theme.row_hover,
        theme.active,
        theme.sidebar,
        theme.text,
        theme.muted,
    );
    let folds = plugins::text_of(&cx.layout.prefs, plugins::MSN_FOLDS);
    for section in sections {
        let title = if section.group {
            section.title.clone()
        } else {
            t(&section.title)
        };
        let shut = folded(folds, &section);
        // Shut, its heading says that someone in it wrote.
        let waiting = shut && section.buddies.iter().any(|buddy| buddy.unread);
        let heading = row![
            cx.look.glyph(
                if shut {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                12,
                theme.muted,
            ),
            elide(t(format!(
                "{} ({})",
                title.to_uppercase(),
                section.buddies.len()
            )))
            .size(12)
            .font(BOLD)
            .color(if waiting { theme.text } else { theme.secondary }),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        list = list.push(
            button(heading)
                .width(Length::Fill)
                .padding([8, 4])
                .on_press(Message::FunExtras(Event::Fold(section.key(), !shut)))
                .style(crate::controls::lit_style(None, theme.wash(0.06), 4.0))
                .by_keys(title.clone(), theme.text),
        );
        if shut {
            continue;
        }
        for buddy in section.buddies {
            let colour = dot(buddy.presence, theme);
            let mut words = column![
                elide(buddy.name.clone())
                    .size(14)
                    .font(if buddy.unread { BOLD } else { SEMIBOLD })
                    .color(ink)
            ];
            if let Some(line) = buddy.line.clone().filter(|line| !line.is_empty()) {
                words = words.push(elide(line).size(12).color(faint));
            }
            // In Colour-blind mode the status's own shape, as on an avatar.
            let shape = backcord_iced_kit::access::colour_safe()
                .then(|| {
                    let presence = match buddy.presence {
                        // The phone's picture is taller than wide.
                        Some(Presence::Online | Presence::Mobile) => Presence::Online,
                        other => other.unwrap_or(Presence::Offline),
                    };
                    cx.mark(Mark::Dot(presence, crate::theme::rgb(theme.sidebar)))
                })
                .flatten();
            let status: Element<'_, Message> = match shape {
                Some(shape) => Pic::square(shape, 14.0).into(),
                None => container(text(""))
                    .width(10)
                    .height(10)
                    .style(move |_| container::Style {
                        background: Some(colour.into()),
                        border: iced::Border::default().rounded(5.0),
                        ..Default::default()
                    })
                    .into(),
            };
            let face = row![status, words.width(Length::Fill)]
                .spacing(8)
                .align_y(Alignment::Center);
            let opens = Message::FunExtras(Event::Buddy {
                user: buddy.user.clone(),
                room: buddy.room.clone(),
            });
            let selected = buddy.room.is_some() && cx.state.selected == buddy.room;
            let open = button(face)
                .width(Length::Fill)
                .padding([4, 6])
                .on_press(opens.clone())
                .style(move |_, status| button::Style {
                    // At rest none: the list has its ground already, and a
                    // see-through one would show twice.
                    background: if selected {
                        Some(active.into())
                    } else {
                        matches!(status, button::Status::Hovered | button::Status::Pressed)
                            .then(|| hover.into())
                    },
                    border: iced::Border::default().rounded(4.0),
                    ..Default::default()
                });
            // A row of the channels' list, which F6 goes to.
            let role = Role::Row {
                list: Listed::Channels,
                selected,
            };
            let open = press(buddy.name.clone(), role, theme.text, Some(opens))
                .round(4.0, -1.0)
                .wrap(open);
            let mut line = row![open].spacing(4).align_y(Alignment::Center);
            if let Some(room) = buddy.room.clone().filter(|_| !buddy.user.is_empty()) {
                line = line.push(
                    action(
                        theme,
                        "📳",
                        Kind::Plain,
                        Some(Message::FunExtras(Event::Nudge(room))),
                    )
                    .said(tr("Nudge")),
                );
            }
            list = list.push(line);
        }
    }
    let header = row![
        text(tr("Messenger"))
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill),
        action(
            theme,
            tr("Classic List"),
            Kind::Plain,
            Some(Message::FunExtras(Event::Classic(true))),
        ),
    ]
    .padding([10, 12])
    .align_y(Alignment::Center);
    Some(
        container(column![
            header,
            crate::widgets::scroll_view(list).height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            ..Default::default()
        })
        .into(),
    )
}

/// What the nudges seen so far keep: the messages taken for one, and when
/// each conversation last shook the window.
#[derive(Default)]
pub struct Seen {
    ids: HashSet<String>,
    shook: HashMap<String, u64>,
}

/// How long a nudge counts as new, and the least time between two shakes
/// for one conversation, in seconds.
const FRESH: u64 = 60;
const APART: u64 = 5;

impl Seen {
    /// Whether `room` may shake now, `now` in Unix seconds; it's taken
    /// as shaken if so.
    pub fn may_shake(&mut self, room: &str, now: u64) -> bool {
        if self
            .shook
            .get(room)
            .is_some_and(|at| now.saturating_sub(*at) < APART)
        {
            return false;
        }
        self.shook.insert(room.to_owned(), now);
        true
    }

    /// Whether the message `id`, sent at `sent`, is a nudge not seen yet.
    pub fn fresh(&mut self, id: &str, sent: u64, now: u64) -> bool {
        if now.saturating_sub(sent) > FRESH {
            return false;
        }
        if self.ids.len() > 500 {
            self.ids.clear();
        }
        self.ids.insert(id.to_owned())
    }
}

/// A nudge in the conversation shown, from someone else, not seen yet.
pub fn heard(app: &mut App) -> bool {
    let prefs = &app.layout.prefs;
    if !plugins::is_on(prefs, FunExtras::Messenger) {
        return false;
    }
    let state = app.client.state();
    let Some(room) = state.selected.clone() else {
        return false;
    };
    // In the main window, a conversation read in its own window is that
    // window's to shake.
    if !crate::chatwin::is_child() && crate::chatwin::reading(&room) {
        return false;
    }
    let now = backcord_core::clock::now_ms() / 1000;
    let new: Vec<(String, u64)> = state
        .messages
        .iter()
        .rev()
        .take(5)
        .filter(|message| !message.own && is_nudge(&message.body))
        .map(|message| (message.id.clone(), message.timestamp))
        .collect();
    let seen = &mut app.fun_extras.nudges;
    // One its notification shook the window for already doesn't again as its
    // conversation is opened.
    let shook = seen.shook.get(&room).copied().unwrap_or(0);
    let mut any = false;
    for (id, sent) in new {
        any |= seen.fresh(&id, sent, now) && sent > shook;
    }
    any && seen.may_shake(&room, now)
}

/// A notification of a nudge, in the main window.
pub fn alerted(app: &mut App, room: &str, body: &str) -> bool {
    if !plugins::is_on(&app.layout.prefs, FunExtras::Messenger)
        || crate::chatwin::is_child()
        || !is_nudge(body)
    {
        return false;
    }
    let now = backcord_core::clock::now_ms() / 1000;
    app.fun_extras.nudges.may_shake(room, now)
}

/// Where the window is put at each step of a shake, from where it was.
pub fn shake_offset(step: u8) -> (f32, f32) {
    const STEPS: [(f32, f32); 12] = [
        (-10.0, 0.0),
        (10.0, -4.0),
        (-8.0, 4.0),
        (8.0, 0.0),
        (-6.0, -3.0),
        (6.0, 3.0),
        (-4.0, 0.0),
        (4.0, -2.0),
        (-2.0, 2.0),
        (2.0, 0.0),
        (-1.0, 0.0),
        (0.0, 0.0),
    ];
    STEPS.get(usize::from(step)).copied().unwrap_or((0.0, 0.0))
}

/// The shake's steps.
pub const SHAKE_STEPS: u8 = 12;

/// The nudge's buzz: two short low buzzes, 48 kHz stereo.
pub fn buzz() -> Vec<i16> {
    const RATE: f32 = 48_000.0;
    let mut samples = Vec::new();
    for burst in 0..2 {
        let length = (RATE * 0.16) as usize;
        for n in 0..length {
            let time = n as f32 / RATE;
            let fade = (1.0 - n as f32 / length as f32)
                .min(n as f32 / 400.0)
                .min(1.0);
            let tone = if (time * 150.0).fract() < 0.5 {
                1.0
            } else {
                -1.0
            };
            let wobble = 0.6 + 0.4 * (time * 2.0 * std::f32::consts::PI * 30.0).sin();
            let value = (tone * wobble * fade * 0.35 * f32::from(i16::MAX)) as i16;
            samples.push(value);
            samples.push(value);
        }
        if burst == 0 {
            samples.extend(std::iter::repeat_n(0, (RATE * 0.08) as usize * 2));
        }
    }
    samples
}

/// The nudge's message: what's sent.
pub fn nudge_words() -> String {
    format!("{NUDGE} {}", tr("sent you a nudge."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nudges_are_told_once_and_only_while_new() {
        let mut seen = Seen::default();
        assert!(is_nudge(&nudge_words()));
        assert!(!is_nudge("Nudge! without the buzzer"));
        assert!(seen.fresh("1", 1000, 1010));
        assert!(!seen.fresh("1", 1000, 1011), "seen once");
        assert!(!seen.fresh("2", 1000, 1000 + FRESH + 1), "too old");
        assert!(seen.may_shake("room", 2000));
        assert!(!seen.may_shake("room", 2002), "not twice at once");
        assert!(seen.may_shake("other", 2002));
        assert!(seen.may_shake("room", 2000 + APART));
    }

    #[test]
    fn sections_fold_as_chosen_and_a_long_offline_by_itself() {
        let section = |title: &str, group: bool, people: usize| Section {
            title: title.to_owned(),
            group,
            buddies: vec![
                Buddy {
                    user: "1".into(),
                    name: "Ann".into(),
                    presence: None,
                    line: None,
                    room: None,
                    unread: false,
                };
                people
            ],
        };
        let (few, many) = (section("Offline", false, 3), section("Offline", false, 300));
        assert!(!folded("", &few));
        assert!(folded("", &many));
        assert!(!folded("", &section("Online", false, 300)));
        let kept = fold("", &many.key(), false);
        assert!(!folded(&kept, &many), "opened by hand");
        // A friend group with a status's name is another section.
        let group = section("Online", true, 2);
        let kept = fold(&kept, &group.key(), true);
        assert!(folded(&kept, &group));
        assert!(!folded(&kept, &section("Online", false, 2)));
        assert!(!folded(&fold(&kept, &group.key(), false), &group));
        assert_eq!(fold(&kept, &group.key(), true).lines().count(), 2);
    }

    #[test]
    fn the_shake_ends_where_it_began_and_the_buzz_is_short() {
        assert_eq!(shake_offset(SHAKE_STEPS - 1), (0.0, 0.0));
        assert_eq!(shake_offset(SHAKE_STEPS + 5), (0.0, 0.0));
        let buzz = buzz();
        assert!(!buzz.is_empty() && buzz.len() < 48_000 * 2);
        assert_eq!(buzz.len() % 2, 0, "stereo");
    }
}
