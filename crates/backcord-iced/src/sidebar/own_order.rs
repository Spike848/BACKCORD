//! A server's list while its channels are put in an order of one's own
//! (`crate::own_order`): its categories and channels alone, without who is
//! in voice, threads or banner, on the DMs' springs (`dm_motion.rs`). What's
//! held follows the pointer and the rest make room as it goes; a category's
//! channels go into its heading while it's held. Over the list, a line says
//! that nobody else sees it.

use std::collections::{BTreeSet, HashMap};

use backcord_core::{application::AppState, chat::ChatRoom};
use backcord_iced_kit::{i18n::tr, widgets::rail_motion::Lifted};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, column, container, mouse_area, row, text},
};

use super::{
    Event as Side, GAP, INSET, ROW_RADIUS, Room, SideRow,
    rows::{Extras, Made, category_name, heading_height, room_row},
};
use crate::{
    app::Message,
    controls::{Kind, action},
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    own_order::{Event, Mode, Placed, aim, message, real_category, real_place},
    style::rounded,
    widgets::Drags,
};

/// The line's room for its words: two of them.
const WORDS: f32 = 36.0;
/// What the server's category takes of a row listed under another.
const HOME: f32 = 72.0;

/// The rows while `mode` is on, in the order `own` has them.
pub fn rows(
    state: &AppState,
    own: &Placed<'_>,
    mode: &Mode,
    collapsed: Option<&BTreeSet<String>>,
    dark: bool,
    extras: Extras,
) -> Vec<SideRow> {
    let (spots, posts) = (HashMap::new(), HashMap::new());
    let made = Made {
        dark,
        spots: &spots,
        posts: &posts,
        sets_status: None,
        extras,
        server_muted: false,
    };
    let shown: HashMap<&str, &ChatRoom> = state
        .scoped_rooms()
        .filter(|room| room.parent.is_none() && !room.unlisted)
        .map(|room| (room.id.as_str(), room))
        .collect();
    let mut rows = Vec::new();
    let mut listed = own.order.iter().peekable();
    for group in 0..=own.categories.len() {
        let mut under = None;
        let mut folded = false;
        if let Some(category) = group.checked_sub(1).map(|at| &own.categories[at]) {
            folded = collapsed.is_some_and(|folded| folded.contains(&category.id))
                || mode.holds_category(&category.id);
            let heading = SideRow::Heading {
                name: extras.shown_name(category_name(&category.name)),
                fold: category.id.clone(),
                collapsed: folded,
            };
            under = Some(heading.key());
            rows.push(heading);
        }
        while let Some((id, _)) = listed.next_if(|next| next.1 == group) {
            let Some(room) = shown.get(id) else {
                continue;
            };
            // The one held is a row wherever it goes.
            if folded && !mode.holds_room(id) {
                continue;
            }
            rows.push(SideRow::Room(Box::new(Room {
                folder: under.clone(),
                people: Vec::new(),
                voice_status: None,
                activities: Vec::new(),
                home: if mode.elsewhere(id) {
                    real_category(room)
                } else {
                    String::new()
                },
                ..room_row(state, room, &made)
            })));
        }
    }
    rows
}

impl<'a> super::View<'a> {
    /// The line over the list while its channels are arranged, with Done and
    /// the way back; nothing otherwise.
    pub(super) fn own_line(self) -> Element<'a, Message> {
        let Some(mode) = &self.s.own else {
            return Space::new().into();
        };
        let theme = self.cx.look.theme;
        let words = mode
            .held
            .as_ref()
            .filter(|held| !held.category && mode.elsewhere(&held.id))
            .map_or_else(
                || tr("Only you see this order. Drag what you want to move.").to_owned(),
                |held| {
                    let home = self.s.rows.iter().find_map(|row| match row {
                        SideRow::Room(room) if room.id == held.id => Some(room.home.as_str()),
                        _ => None,
                    });
                    real_place(home.unwrap_or_default())
                },
            );
        let back = if mode.undo.is_some() {
            (tr("Undo"), Event::Undo)
        } else {
            (tr("Back to the Server's Order"), Event::Back)
        };
        let button = |(label, event): (&'static str, Event), kind| -> Element<'a, Message> {
            action(theme, label, kind, Some(message(event)))
                .small()
                .into()
        };
        let ground = theme.raised;
        let line = column![
            container(text(words).size(13).color(theme.secondary))
                .height(WORDS)
                .width(Length::Fill)
                .clip(true),
            form::buttons([
                button((tr("Done"), Event::Done), Kind::Primary),
                button(back, Kind::Plain),
            ]),
        ]
        .spacing(6);
        container(
            container(line)
                .padding(8)
                .width(Length::Fill)
                .style(move |_| rounded(ground, 8)),
        )
        .padding(Padding {
            top: 8.0,
            bottom: 4.0,
            left: INSET,
            right: INSET,
        })
        .into()
    }

    /// A channel's or a category's row there: it drags, and a click on a
    /// category folds it.
    pub(super) fn own_row(self, row: &'a SideRow) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (id, height, left) = match row {
            SideRow::Heading { fold, .. } => (fold, heading_height(), 0.0),
            SideRow::Room(room) => {
                let under = if room.folder.is_some() { 8.0 } else { 0.0 };
                (&room.id, room.row_height(), under)
            }
            _ => return Space::new().into(),
        };
        // Pointed at as nothing of the usual list is.
        let key = format!("own:{id}");
        let pointed = self.cx.pointed.side.as_deref() == Some(key.as_str());
        let ink = if pointed { theme.text } else { theme.muted };
        let face = match row {
            SideRow::Heading {
                name, collapsed, ..
            } => row![
                self.cx.look.chevron::<Message>(!collapsed, 12, ink),
                container(elide(name.as_str()).size(14).font(SEMIBOLD).color(ink))
                    .width(Length::Fill),
            ],
            SideRow::Room(room) => {
                let home = (!room.home.is_empty()).then(|| {
                    container(elide(room.home.as_str()).size(12).color(theme.muted)).width(HOME)
                });
                row![
                    self.cx.look.glyph(room.icon, 20, ink),
                    container(elide(room.name.as_str()).size(16).font(MEDIUM).color(ink))
                        .width(Length::Fill),
                ]
                .push(home)
            }
            _ => row![],
        };
        let ground = if pointed {
            theme.hover
        } else {
            iced::Color::TRANSPARENT
        };
        let face = container(face.spacing(8).align_y(Alignment::Center))
            .padding(Padding {
                left: 8.0 + left,
                right: 8.0,
                ..Padding::ZERO
            })
            .height(height)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| rounded(ground, ROW_RADIUS));
        let face = mouse_area(face)
            .on_enter(Message::Side(Side::Point(key.clone(), true)))
            .on_exit(Message::Side(Side::Point(key, false)));
        let face = container(face)
            .padding(Padding {
                left: INSET,
                right: INSET,
                bottom: GAP,
                top: 0.0,
            })
            .width(Length::Fill);
        let held = self.s.own.as_ref().is_some_and(|mode| mode.held.is_some());
        let mut drags = Drags::new(face)
            .head(height)
            .dropped(message(Event::Drop))
            .busy(held);
        if let SideRow::Heading { fold, .. } = row {
            drags = drags.click(Message::Side(Side::Toggle(fold.clone())));
        }
        // With Ctrl held a press starts the list's selection box.
        if self.cx.modifiers.control() {
            return drags.into();
        }
        let id = id.clone();
        drags.drag(move |_| message(Event::Take(id.clone()))).into()
    }

    /// What the row held needs to be carried.
    pub(super) fn own_lifted(self) -> Option<Lifted<'a, Message>> {
        let mode = self.s.own.as_ref()?;
        let held = mode.held.as_ref()?;
        let rows = &self.s.rows;
        Some(Lifted {
            moved: true,
            tucked: false,
            start: Message::Nothing,
            aim: Box::new(move |middle, outside| {
                if outside {
                    // Out of the list it goes back where it was.
                    return mode.strayed().then(|| message(Event::Home));
                }
                aim(rows, held, middle).map(|spot| message(Event::Over(spot)))
            }),
        })
    }
}
