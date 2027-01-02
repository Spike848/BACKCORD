//! A server's rows: headings, links, channels with their threads under
//! them, and their faces and inks.

use std::collections::HashMap;

use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, column, container, mouse_area, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{Message, key},
    controls::{self, ROW_COUNT, bar, count_pill},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::Icon,
    style::{corners, faded, rounded},
    widgets::{
        Drags, Passing, RightPress, Rows,
        press::{Listed, Press, Role, press},
    },
};

use super::{
    CHAT_BUTTON, Event, GAP, INSET, PERSON, ROW_RADIUS, Room, STATUS, SideRow, VOICE_CARD_GAP,
    room_tall,
};

impl<'a> super::View<'a> {
    pub(super) fn side_row(self, row: &'a SideRow, place: Option<usize>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // A pinned channel, which has no place, that this account could
        // move but for the pin.
        let pinned_drag = place.is_none()
            && matches!(row, SideRow::Room(room) if !room.direct && !room.thread
                && self.cx.app.held_by_pin(&room.id));
        let inner: Element<'a, Message> = match row {
            SideRow::Screens {
                friends,
                requests,
                shop,
                apps,
                events,
                badge,
            } => column![
                // The people seen in the servers, found by some of a name.
                self.link_row(
                    (
                        "screen:find",
                        Icon::Search,
                        backcord_iced_kit::i18n::tr("Find a conversation")
                    ),
                    false,
                    "",
                    Message::Switcher(crate::switcher::Event::FindConversation),
                    true
                ),
                self.link_row(
                    (
                        "screen:friends",
                        Icon::Users,
                        backcord_iced_kit::i18n::tr("Friends")
                    ),
                    *friends,
                    "",
                    Message::Side(Event::Friends),
                    true
                ),
                self.link_row(
                    (
                        "screen:requests",
                        Icon::Inbox,
                        backcord_iced_kit::i18n::tr("Requests")
                    ),
                    *requests,
                    badge,
                    Message::Side(Event::Requests),
                    true
                ),
                // Discord's Shop, below them as in Discord's.
                self.link_row(
                    (
                        "screen:shop",
                        Icon::Shop,
                        backcord_iced_kit::i18n::tr("Shop")
                    ),
                    *shop,
                    "",
                    Message::Side(Event::Shop),
                    true
                ),
                // Discord's App Directory, of apps to add.
                self.link_row(
                    (
                        "screen:apps",
                        Icon::Explore,
                        backcord_iced_kit::i18n::tr("App Directory")
                    ),
                    *apps,
                    "",
                    Message::Side(Event::Apps),
                    true
                ),
            ]
            // All Events, while it's on.
            .push(events.map(|open| {
                self.link_row(
                    (
                        "screen:events",
                        Icon::CalendarFilled,
                        backcord_iced_kit::i18n::tr("All Events"),
                    ),
                    open,
                    "",
                    Message::Side(Event::AllEvents),
                    true,
                )
            }))
            .spacing(GAP)
            .padding(Padding {
                top: 9.0,
                bottom: 6.0,
                ..Padding::ZERO
            })
            .into(),
            SideRow::DmHeading => row![
                text(backcord_iced_kit::i18n::tr("Direct Messages"))
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.muted)
                    .width(Length::Fill),
                self.cx
                    .look
                    .icon_button(
                        Icon::UserPlus,
                        backcord_iced_kit::i18n::tr("Add a friend"),
                        Message::Friends(crate::friends::Event::OpenAdd)
                    )
                    .size(24.0, 16)
                    .below(),
                self.cx
                    .look
                    .icon_button(
                        Icon::SquarePen,
                        backcord_iced_kit::i18n::tr("New message"),
                        Message::Switcher(crate::switcher::Event::OpenNewDm)
                    )
                    .size(24.0, 16)
                    .below(),
                self.cx
                    .look
                    .icon_button(
                        Icon::Ellipsis,
                        backcord_iced_kit::i18n::tr("Clean Up Inactive Group DMs"),
                        Message::ServerDialog(crate::server_dialogs::Event::CleanUp(
                            backcord_core::application::CleanUpInput::Open
                        ))
                    )
                    .size(24.0, 16)
                    .below(),
            ]
            .spacing(4)
            .padding(Padding {
                left: 8.0,
                ..Padding::ZERO
            })
            .height(40)
            .align_y(Alignment::Center)
            .into(),
            // The banner shows behind it, from the sidebar; a right click
            // on it opens the server's menu, as on the name.
            SideRow::Banner => {
                let spot = self.cx.pressed;
                let room = container(Space::new())
                    .width(Length::Fill)
                    .height(super::BANNER + super::UNDER_BANNER - GAP);
                RightPress::new(room, move |_| Message::Side(Event::HeaderAt(spot.get()))).into()
            }
            SideRow::Goal(goal) => self.goal_row(*goal),
            SideRow::LeadSpace => Space::new().height(4).into(),
            SideRow::LiveStage { room, label } => self.link_row(
                ("screen:live-stage", Icon::Stage, label.as_str()),
                false,
                "",
                Message::Side(Event::Voice(room.clone())),
                false,
            ),
            SideRow::Events { label } => self.link_row(
                ("screen:events", Icon::CalendarFilled, label.as_str()),
                self.cx.state.events_dialog.is_some(),
                "",
                Message::Side(Event::Events),
                false,
            ),
            SideRow::EventPrompt(prompt) => self.event_prompt(prompt),
            SideRow::ServerGuide => self.link_row(
                (
                    "screen:server-guide",
                    Icon::Explore,
                    backcord_iced_kit::i18n::tr("Server Guide"),
                ),
                false,
                "",
                Message::Side(Event::ServerGuide),
                false,
            ),
            SideRow::ChannelsRoles => self.link_row(
                (
                    "screen:channels-roles",
                    Icon::ListSearch,
                    backcord_iced_kit::i18n::tr("Channels & Roles"),
                ),
                // Its dialog leads to Browse Channels, which has no row of
                // its own here.
                self.cx.state.membership.is_some() || self.cx.state.browse.is_some(),
                "",
                Message::Side(Event::ChannelsRoles),
                false,
            ),
            SideRow::Browse { open } => self.link_row(
                (
                    "screen:browse",
                    Icon::ListSearch,
                    backcord_iced_kit::i18n::tr("Browse channels"),
                ),
                *open,
                "",
                Message::Side(Event::Browse),
                false,
            ),
            SideRow::Members { label } => self.link_row(
                ("screen:server-members", Icon::Users, label.as_str()),
                false,
                "",
                Message::Side(Event::Members),
                false,
            ),
            SideRow::Pinned | SideRow::Suggested => container(
                text(if matches!(row, SideRow::Pinned) {
                    backcord_iced_kit::i18n::tr("PINNED CHANNELS")
                } else {
                    backcord_iced_kit::i18n::tr("SUGGESTED")
                })
                .size(12)
                .font(BOLD)
                .color(theme.muted),
            )
            .padding(Padding {
                left: 16.0,
                ..Padding::ZERO
            })
            .height(36)
            .align_y(Alignment::Center)
            .into(),
            SideRow::PinnedEnd | SideRow::SuggestedEnd => {
                container(bar(theme.line, Length::Fill, 1))
                    .height(9)
                    .align_y(Alignment::Center)
                    .into()
            }
            SideRow::LeadLine => container(bar(theme.line, Length::Fill, 1))
                .height(super::lead::LINE)
                .padding(Padding {
                    top: 4.0,
                    ..Padding::ZERO
                })
                .into(),
            // Nearer the channels' heading, which has room over it.
            SideRow::LeadEnd => container(bar(theme.line, Length::Fill, 1))
                .height(9)
                .align_y(Alignment::End)
                .into(),
            SideRow::Heading {
                name,
                fold,
                collapsed,
            } => self.heading(name, fold, *collapsed, place),
            SideRow::DmFolder { .. } => self.dm_folder_row(row),
            SideRow::Room(room) => self.room_rows(room, place.is_some() || pinned_drag),
            SideRow::Top(top) => self.tree_top(top),
            SideRow::Empty(words) => container(text(*words).size(14).color(theme.muted))
                .padding(8)
                .into(),
        };
        // A DM in a folder is set in under its heading.
        let left = match row {
            SideRow::Room(room) if room.folder.is_some() => INSET + super::IN_FOLDER,
            _ => INSET,
        };
        let inset = container(inner)
            .padding(Padding {
                left,
                right: INSET,
                bottom: GAP,
                top: 0.0,
            })
            .width(Length::Fill);
        // A row that may be dragged: where it would land marked by a line
        // across its top (dragged up) or its foot (dragged down).
        let inset: Element<'a, Message> = match self.s.drop_line(place) {
            Some(below) => {
                // From 8 px into the row to its end.
                let line = container(self.drop_line_view()).padding(Padding {
                    left: 2.0 * INSET,
                    right: INSET,
                    ..Padding::ZERO
                });
                let y = if below {
                    row.height() - crate::arrange::LINE
                } else {
                    0.0
                };
                stack![inset, controls::placed(line, 0.0, y)].into()
            }
            None => inset.into(),
        };
        // Where someone dragged from a voice channel would drop: outlined in
        // the drop line's green; a DM picked with Ctrl, in the accent.
        // DMs on the DM home, and any conversation in the Favorites.
        let favorites =
            self.cx.state.navigation == backcord_core::application::Navigation::Favorites;
        let dm_target = match row {
            SideRow::Room(room) if room.direct || favorites => {
                Some(crate::arrange::DmTarget::Room(room.id.clone()))
            }
            SideRow::DmFolder { id, .. } => Some(crate::arrange::DmTarget::Folder(id.clone())),
            SideRow::DmHeading => Some(crate::arrange::DmTarget::Loose),
            _ => None,
        };
        let outline = match row {
            SideRow::Room(room) if self.s.move_aimed(&room.id) => Some(theme.live),
            SideRow::Room(room) if self.s.dm_picked.contains(&room.id) => Some(theme.accent),
            _ => None,
        };
        let inset: Element<'a, Message> = match outline {
            Some(live) => {
                let outline = container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_| iced::widget::container::Style {
                        border: iced::Border {
                            color: live,
                            width: 2.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    });
                stack![
                    inset,
                    container(outline).padding(Padding {
                        left,
                        right: INSET,
                        bottom: GAP,
                        top: 0.0,
                    })
                ]
                .into()
            }
            _ => inset,
        };
        // While someone is dragged, a voice channel's row says when the
        // pointer comes onto it, a folded category's busy one too.
        let onto = match row {
            SideRow::Room(room) if room.voice => Some(room.id.as_str()),
            _ => None,
        };
        let moving = self.s.moving_person.is_some();
        let over = move |place: Option<usize>, over: bool| match (onto, place) {
            (Some(room), _) if moving => {
                Message::Arrange(crate::arrange::Event::Onto(room.to_owned(), over))
            }
            (_, Some(place)) if !moving => {
                Message::Arrange(crate::arrange::Event::Over(place, over))
            }
            _ => Message::Nothing,
        };
        let inset: Element<'a, Message> = match place {
            Some(place) => {
                let click = match row {
                    SideRow::Heading { fold, .. } => Message::Side(Event::Toggle(fold.clone())),
                    SideRow::Room(room) if room.voice => {
                        Message::Side(Event::Voice(room.id.clone()))
                    }
                    SideRow::Room(room) => Message::Side(Event::Select(room.id.clone())),
                    _ => return inset,
                };
                let head = match row {
                    SideRow::Room(room) => room.row_height(),
                    _ => super::rows::heading_height(),
                };
                let drags = Drags::new(inset)
                    .click(click)
                    .head(head)
                    .dropped(Message::Arrange(crate::arrange::Event::Drop))
                    .tracking(self.s.dragging(), move |on| over(Some(place), on));
                // With Ctrl held a press starts the list's selection box.
                if self.cx.modifiers.control() {
                    drags.into()
                } else {
                    drags
                        .drag(move |grab| {
                            Message::Arrange(crate::arrange::Event::Start(place, grab))
                        })
                        .into()
                }
            }
            // A pinned channel this account could move otherwise asks why
            // it can't, as Discord's does, when it's dragged.
            None if pinned_drag => {
                let SideRow::Room(room) = row else {
                    return inset;
                };
                let id = room.id.clone();
                // A voice channel's click joins it, and someone dragged may
                // drop on it, as where it isn't pinned.
                let click = if room.voice {
                    Event::Voice(room.id.clone())
                } else {
                    Event::Select(room.id.clone())
                };
                let drags = Drags::new(inset)
                    .click(Message::Side(click))
                    .head(room.row_height())
                    .tracking(moving && onto.is_some(), move |on| over(None, on));
                // With Ctrl held a press starts the list's selection box.
                if self.cx.modifiers.control() {
                    drags.into()
                } else {
                    drags
                        .drag(move |_| Message::Arrange(crate::arrange::Event::Refused(id.clone())))
                        .into()
                }
            }
            None if onto.is_some() => Drags::new(inset)
                .tracking(moving, move |on| over(None, on))
                .into(),
            None if dm_target.is_some() => self.dm_drags(row, inset),
            None => inset,
        };
        // The keys on it, as a click.
        let (name, keyed, selected) = match row {
            SideRow::Heading { name, fold, .. } => (
                name.clone(),
                Some(Message::Side(Event::Toggle(fold.clone()))),
                false,
            ),
            SideRow::DmFolder { id, name, .. } => (
                name.clone(),
                Some(Message::Side(Event::ToggleFolder(id.clone()))),
                false,
            ),
            SideRow::Room(room) => (
                room.name.clone(),
                Some(Message::Side(if room.voice {
                    Event::Voice(room.id.clone())
                } else {
                    Event::Select(room.id.clone())
                })),
                room.selected,
            ),
            SideRow::Top(top) => (top.name.clone(), Some(top.opens()), top.open),
            _ => (String::new(), None, false),
        };
        let inset = self.keyed(name, selected, keyed).wrap(inset);
        match row {
            // Unread activity is marked at the sidebar's edge, a thread's
            // too.
            SideRow::Room(room) if room.unread && !room.selected => {
                let ink = theme.text;
                let mark = container(Space::new())
                    .width(4)
                    .height(8)
                    .style(move |_| rounded(ink, corners([0.0, 4.0, 4.0, 0.0])));
                stack![
                    inset,
                    controls::placed(mark, 0.0, (room.row_height() - 8.0) / 2.0)
                ]
                .into()
            }
            _ => inset,
        }
    }

    /// The Terminal theme's top row: `→ Direct Messages` or `→ server`,
    /// its mentions as `(2)` at the end in endcord's red, unread bold, muted
    /// grey; a click opens it, a server's right click its menu.
    fn tree_top(self, top: &'a crate::terminal::Top) -> Element<'a, Message> {
        use crate::terminal::{CATEGORY, words};
        let theme = self.cx.look.theme;
        let key = format!("top:{}", top.id);
        let pointed = self.cx.pointed.side.as_deref() == Some(key.as_str());
        let ink = if top.mentions > 0 && !top.id.is_empty() {
            theme.danger_text
        } else if top.muted {
            crate::terminal::STAMP
        } else if pointed {
            theme.text
        } else {
            theme.link
        };
        let font = if top.unread || top.open { BOLD } else { MEDIUM };
        let mut line = row![
            words(CATEGORY, 15.0, ink),
            container(elide(top.name.as_str()).size(15).font(font).color(ink))
                .width(Length::Fill)
                .clip(true),
        ]
        .align_y(Alignment::Center);
        if top.mentions > 0 {
            line = line.push(words(format!("({})", top.mentions), 15.0, ink));
        }
        let area = mouse_area(
            container(line)
                .height(room_tall())
                .width(Length::Fill)
                .align_y(Alignment::Center),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_enter(Message::Side(Event::Point(key.clone(), true)))
        .on_exit(Message::Side(Event::Point(key, false)))
        .on_press(top.opens());
        if top.id.is_empty() {
            return area.into();
        }
        let (server, spot) = (top.id.clone(), self.cx.pressed);
        RightPress::new(area, move |_| {
            Message::Rail(crate::rail::Event::Menu(server.clone(), spot.get()))
        })
        .into()
    }

    /// A category's heading: 17 px above its name, the chevron after it
    /// turned while folded; a click folds it or opens it, and a Discord
    /// category's opens its menu on a right click.
    pub(super) fn heading(
        self,
        name: &'a str,
        fold: &'a str,
        collapsed: bool,
        place: Option<usize>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let id = format!("heading:{fold}");
        let pointed = self.cx.pointed.side.as_deref() == Some(id.as_str());
        let ink = if pointed {
            theme.secondary
        } else {
            theme.channel_read
        };
        // While a drag is on, as a text channel's row.
        let ink = if self.s.arrange_dimmed(None, false) {
            faded(ink, crate::arrange::DIM)
        } else {
            ink
        };
        let terminal = crate::terminal::on(theme);
        let face: Element<'a, Message> = if terminal {
            // endcord's: its branch, the pointer and the name in its light
            // blue, a folded one marked.
            let ink = if pointed { theme.text } else { theme.link };
            let lead = self.s.tree.get(&id).map_or("├──→ ", String::as_str);
            row![
                crate::terminal::words(lead, 14.0, crate::terminal::LINES),
                elide(name).size(14).font(SEMIBOLD).color(ink),
                crate::terminal::words(
                    if collapsed { " [+]" } else { "" },
                    14.0,
                    crate::terminal::LINES
                ),
            ]
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                elide(name).size(14).font(SEMIBOLD).color(ink),
                self.cx.look.chevron::<Message>(!collapsed, 12, ink),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into()
        };
        // The name takes the row up to the end's "+", as Discord's does: in a
        // container that fills, so no other filling part halves its room
        // (`Elide` fills its row).
        let mut face = row![container(face).width(Length::Fill)].align_y(Alignment::Center);
        // Discord's "+", while the pointer is over a category this account
        // may make channels in.
        if pointed && self.cx.app.may_create_channel(fold) {
            face = face.push(
                self.cx
                    .look
                    .icon_button(
                        Icon::Add,
                        backcord_iced_kit::i18n::tr("Create Channel"),
                        Message::Side(Event::CreateIn(fold.to_owned())),
                    )
                    .size(CHAT_BUTTON, 16),
            );
        }
        let area = mouse_area(
            container(face)
                .padding(Padding {
                    left: if terminal { 0.0 } else { 8.0 },
                    right: 8.0,
                    top: if terminal { 0.0 } else { 17.0 },
                    bottom: 0.0,
                })
                .height(super::rows::heading_height())
                .width(Length::Fill)
                .align_y(Alignment::Center),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_enter(Message::Side(Event::Point(id.clone(), true)))
        .on_exit(Message::Side(Event::Point(id, false)));
        // One that may be dragged folds on a click, not a press (`Drags`).
        let area = if place.is_none() {
            area.on_press(Message::Side(Event::Toggle(fold.to_owned())))
        } else {
            area
        };
        if !self.cx.state.is_category(fold) {
            return area.into();
        }
        // Where in the window it was pressed: the list's own space is under
        // the header, and scrolled.
        let (room, spot) = (fold.to_owned(), self.cx.pressed);
        RightPress::new(area, move |_| {
            Message::Side(Event::Menu(room.clone(), spot.get()))
        })
        .into()
    }

    /// A row that opens one of the DM home's screens or Browse Channels; the
    /// screens' rows are `tall`, Discord's 38 px with its own greys.
    /// The prompt Discord shows an event's host: "Upcoming Event" before
    /// its time, "Start Event" once it's come, when it's scheduled, Start
    /// Event, and a cross to put it away.
    fn event_prompt(self, prompt: &'a super::EventPrompt) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let title = if prompt.due {
            backcord_iced_kit::i18n::t(format!("Start Event: \"{}\"", prompt.name))
        } else {
            backcord_iced_kit::i18n::t(format!("Upcoming Event: \"{}\"", prompt.name))
        };
        let close = self
            .cx
            .look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Close"),
                Message::Side(Event::DismissPrompt(prompt.event.clone())),
            )
            .size(20.0, 14);
        let raised = theme.raised;
        container(
            column![
                row![
                    container(
                        crate::elide::elide(title)
                            .size(14)
                            .font(SEMIBOLD)
                            .color(theme.text)
                    )
                    .width(Length::Fill),
                    close,
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                text(backcord_iced_kit::i18n::t(format!(
                    "Scheduled for {}",
                    prompt.when
                )))
                .size(12)
                .color(theme.muted),
                crate::controls::action(
                    theme,
                    backcord_iced_kit::i18n::tr("Start Event"),
                    crate::controls::Kind::Primary,
                    Some(Message::Side(Event::PromptStart(prompt.event.clone()))),
                )
                .small(),
            ]
            .spacing(6),
        )
        .padding(10)
        .width(Length::Fill)
        .height(100.0 - GAP)
        .style(move |_| crate::style::rounded(raised, 8))
        .into()
    }

    /// The keyboard's hold on a row of the list, ringed inside it.
    pub(super) fn keyed(
        self,
        name: String,
        selected: bool,
        message: Option<Message>,
    ) -> Press<Message> {
        press(
            name,
            Role::Row {
                list: Listed::Channels,
                selected,
            },
            self.cx.look.theme.text,
            message,
        )
        .round(ROW_RADIUS, -1.0)
    }

    pub(super) fn link_row(
        self,
        (id, icon, label): (&'static str, Icon, &'a str),
        selected: bool,
        badge: &str,
        message: Message,
        tall: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let pointed = self.cx.pointed.side.as_deref() == Some(id);
        let (open, read) = if tall {
            (theme.nav_open, theme.nav_read)
        } else {
            (theme.text, theme.muted)
        };
        let ink = if selected {
            open
        } else if pointed {
            theme.secondary
        } else {
            read
        };
        let icon_ink = match (selected, tall) {
            (true, _) => open,
            (false, true) => theme.nav_read,
            (false, false) => theme.faint,
        };
        let mut face = row![
            self.cx.look.glyph(icon, 20, icon_ink),
            // One line, however narrow the sidebar's dragged.
            elide(label).size(16).font(MEDIUM).color(ink)
        ]
        .spacing(if tall { 13 } else { 8 })
        .align_y(Alignment::Center);
        if !badge.is_empty() {
            face = face.push(count_pill(theme, badge, ROW_COUNT, None));
        }
        let height = if tall { super::NAV_ROW } else { room_tall() };
        let keys = self.keyed(label.to_owned(), selected, Some(message.clone()));
        keys.wrap(self.row_face(
            id.into(),
            face.into(),
            height,
            selected,
            Some(message),
            None,
        ))
    }

    /// A row's face: lit while selected or pointed at, a press (unless a
    /// click is the row's `Drags`) and a right click on it.
    pub(super) fn row_face(
        self,
        id: String,
        face: Element<'a, Message>,
        height: f32,
        selected: bool,
        message: Option<Message>,
        menu: Option<String>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let pointed = self.cx.pointed.side.as_deref() == Some(id.as_str());
        let ground = if selected {
            theme.active
        } else if pointed {
            theme.hover
        } else {
            Color::TRANSPARENT
        };
        let body = container(face)
            .padding([0, 8])
            .height(height)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| rounded(ground, ROW_RADIUS));
        self.row_presses(id, body.into(), message, menu)
    }

    /// What a row's face takes: the pointer over it, a press (unless a
    /// click is the row's `Drags`) and a right click on it.
    pub(super) fn row_presses(
        self,
        id: String,
        body: Element<'a, Message>,
        message: Option<Message>,
        menu: Option<String>,
    ) -> Element<'a, Message> {
        let area = mouse_area(body)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_enter(Message::Side(Event::Point(id.clone(), true)))
            .on_exit(Message::Side(Event::Point(id, false)));
        let area = match message {
            Some(message) => area.on_press(message),
            None => area,
        };
        match menu {
            Some(room) => {
                let spot = self.cx.pressed;
                // A middle click opens it in a new tab, as Discord's does.
                let area = area.on_middle_press(Message::Bar(crate::window_bar::Event::Tabs(
                    crate::tabs::Event::OpenNew(room.clone()),
                )));
                RightPress::new(area, move |_| {
                    Message::Side(Event::Menu(room.clone(), spot.get()))
                })
                .into()
            }
            None => area.into(),
        }
    }

    /// A conversation's row, with its thread line, and who is in it for a
    /// busy voice channel.
    pub(super) fn room_rows(self, room: &'a Room, dragged: bool) -> Element<'a, Message> {
        let line = self.room_row(room, dragged);
        let line: Element<'a, Message> = if room.thread {
            row![self.thread_line(room.thread_continues), line].into()
        } else {
            line
        };
        // A busy voice channel's status, as Discord shows it under the name;
        // in the one this account is in, where it may set it, "Set a
        // channel status" until it has one.
        let line: Element<'a, Message> = match room.voice_status.as_deref() {
            Some(status) => column![line, self.status_line(room, status)].into(),
            None if room.sets_status => column![line, self.status_offer(room)].into(),
            None => line,
        };
        // Its Activities, as Discord lists them under the channel.
        let line: Element<'a, Message> = if room.activities.is_empty() {
            line
        } else {
            let mut lines = column![line];
            for activity in &room.activities {
                lines = lines.push(self.activity_line(room, activity));
            }
            lines.into()
        };
        // A live stage's card, as Discord lists it under its channel.
        let line: Element<'a, Message> = match &room.stage {
            Some(live) => column![line, self.stage_card(room, live)].into(),
            None => line,
        };
        // Those who joined or left just now, on their way.
        let moving = self
            .s
            .unfold
            .playing()
            .and_then(|moves| Some((moves, moves.people(&room.id)?)));
        if room.people.is_empty() && moving.is_none() {
            return line;
        }
        // The call this account is in shows who speaks, in the call's
        // order: this account first.
        let voice = &self.cx.state.voice;
        let call = voice.active() && voice.room.as_deref() == Some(room.id.as_str());
        // Where each is among the call's, by either of their ids.
        let mut places: HashMap<&str, usize> = HashMap::new();
        if call {
            for (place, live) in voice.participants.iter().enumerate() {
                places.entry(live.person.as_str()).or_insert(place);
                places.entry(live.id.as_str()).or_insert(place);
            }
        }
        let mut listed: Vec<_> = room
            .people
            .iter()
            .map(|person| (places.get(person.id.as_str()).copied(), person))
            .collect();
        if call {
            listed.sort_by_key(|(live, _)| live.unwrap_or(usize::MAX));
        }
        // Only those near the list's viewport are built: a stage's crowd is
        // hundreds. The one dragged is too wherever the list scrolls: their
        // row hears the drop.
        let (first, last) = {
            let top = self.people_top(room);
            self.s.viewport().range(listed.len(), PERSON, top)
        };
        let dragged = self
            .s
            .moving_person
            .as_ref()
            .and_then(|moving| listed.iter().position(|(_, one)| one.id == moving.user));
        let keys: Vec<u64> = listed.iter().map(|(_, person)| key(&person.id)).collect();
        let ways = moving.map(|(moves, moved)| (moves, moved.ways(&keys)));
        let glides = ways.as_ref().map(|(_, (glides, _))| glides);
        self.s.unfold.drew(&room.id, &keys, glides);
        let mut people = Rows::new(listed.len() as f32 * PERSON);
        for (index, (live, person)) in listed.into_iter().enumerate() {
            if !(first..last).contains(&index) && dragged != Some(index) {
                continue;
            }
            let live = live.map(|place| &voice.participants[place]);
            let (id, top) = (keys[index], index as f32 * PERSON);
            let face = self.voice_person(&room.id, person, live);
            match glides {
                Some(glides) => {
                    let mut glide = glides.get(&id).copied().unwrap_or_default();
                    // Drawn over the list, on their way from another.
                    if moving.is_some_and(|(moves, _)| moves.awaits(&room.id, &person.id)) {
                        glide.passing = Passing::Awaited;
                    }
                    people.push_gliding(id, top, PERSON, glide, face);
                }
                // Gone from a channel that went with them: drawn on the way.
                None if self
                    .s
                    .unfold
                    .playing()
                    .is_some_and(|moves| moves.flown(&room.id, &person.id)) => {}
                None => people.push(id, top, PERSON, face),
            }
        }
        // Those who left, shrinking as the others close over their place.
        if let Some((moves, (_, leaving))) = &ways {
            for &(person, top, glide) in leaving {
                let face = self.voice_person(&room.id, person, None);
                people.push_gliding(key(&person.id), top, PERSON, glide, face);
            }
            people = people.since(moves.start).lasting(moves.lasts).popping();
        }
        let people = container(people).padding(Padding {
            left: 32.0,
            bottom: 4.0,
            ..Padding::ZERO
        });
        column![line, people].spacing(GAP).into()
    }

    /// Where the people under `room`'s row start in the list.
    fn people_top(self, room: &Room) -> f32 {
        if let Some(top) = self.s.unfold.playing().and_then(|moves| moves.leaves(room)) {
            return top + room.people_offset();
        }
        let above: f32 = self
            .s
            .rows
            .iter()
            .take_while(|row| !matches!(row, SideRow::Room(at) if std::ptr::eq(&**at, room)))
            .map(SideRow::height)
            .sum();
        above + room.people_offset()
    }

    /// A voice channel's status, as Discord's list shows it: one line with
    /// its bold and the like and its custom emoji's pictures, moving while
    /// pictures play, cut with "…" at the list's edge.
    fn status_line(
        self,
        room: &'a Room,
        status: &'a crate::markdown::Body,
    ) -> Element<'a, Message> {
        let look = crate::markdown::Look {
            size: 12.0,
            line_height: STATUS,
            ink: self.cx.look.theme.muted,
        };
        self.status_press(room, self.cx.body_line(status, look, STATUS as u32))
    }

    /// "Set a channel status", muted, with a pencil after it, as Discord's
    /// list offers it under the voice channel this account is in.
    fn status_offer(self, room: &'a Room) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let line = row![
            crate::elide::elide(backcord_iced_kit::i18n::tr("Set a channel status"))
                .size(12)
                .color(theme.muted),
            self.cx.look.glyph(Icon::Pencil, 12, theme.muted),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        self.status_press(room, line.into())
    }

    /// A status line in its place under the name; where this account may
    /// set the status, a click opens the dialog that sets it.
    fn status_press(self, room: &'a Room, line: Element<'a, Message>) -> Element<'a, Message> {
        let line = container(line)
            .padding(Padding {
                left: 32.0,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .height(STATUS)
            .align_y(Alignment::Center)
            .clip(true);
        if !room.sets_status {
            return line.into();
        }
        let set = Message::Side(Event::SetStatus(room.id.clone()));
        let line = iced::widget::mouse_area(line)
            .on_press(set.clone())
            .interaction(iced::mouse::Interaction::Pointer);
        let words = backcord_iced_kit::i18n::tr("Set a channel status");
        self.keyed(format!("{words}, {}", room.name), false, Some(set))
            .wrap(line)
    }

    /// An Activity going on in a voice channel: its icon, its name once
    /// Discord has given it, how many are in it and their faces, with
    /// "Participants - N" over them as Discord's popout; a click opens the
    /// channel in Discord, where it runs, as BACKCORD can't run one, and
    /// where this account may invite, its invite button opens "Invite
    /// friends to" the Activity.
    pub(super) fn activity_line(
        self,
        room: &'a Room,
        activity: &'a backcord_core::chat::VoiceActivity,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let side = 14_u32;
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        let icon = backcord_core::chat::application_icon(&activity.application);
        match icon.and_then(|icon| self.cx.sharp_picture(&icon, side, false)) {
            Some(handle) => {
                line = line.push(
                    iced::widget::image(handle)
                        .width(Length::Fixed(side as f32))
                        .height(Length::Fixed(side as f32)),
                );
            }
            None => line = line.push(self.cx.look.glyph(Icon::Gamepad, 14, theme.muted)),
        }
        let name = backcord_core::chat::application_name(&activity.application)
            .unwrap_or_else(|| tr("An Activity").to_owned());
        line = line.push(
            elide(format!("{name} ({})", activity.users.len()))
                .size(12)
                .color(theme.muted),
        );
        let known = crate::activities::participants(self.cx, &room.id, &room.people, activity);
        if !known.is_empty() {
            line = line.push(
                iced::widget::tooltip(
                    crate::activities::faces(self.cx, &known, 14.0),
                    crate::activities::popout(self.cx, &known, activity),
                    iced::widget::tooltip::Position::Top,
                )
                .gap(4),
            );
        }
        // The accent, or as near it as reads on the list.
        let ink = crate::theme::legible(theme.accent, theme.sidebar, theme.text);
        line = line.push(text(tr("Join Activity")).size(12).color(ink));
        let line = iced::widget::mouse_area(
            container(line)
                .width(Length::Fill)
                .height(STATUS)
                .align_y(Alignment::Center)
                .clip(true),
        )
        .on_press(Message::Side(Event::JoinActivity(room.id.clone())))
        .interaction(iced::mouse::Interaction::Pointer)
        .by_keys(tr("Join Activity"), theme.text);
        let mut whole = row![line].spacing(4).align_y(Alignment::Center);
        if self.s.header.invite {
            let invite = Message::Side(Event::InviteToActivity(
                room.id.clone(),
                activity.application.to_string(),
            ));
            whole = whole.push(
                iced::widget::tooltip(
                    iced::widget::mouse_area(self.cx.look.glyph(Icon::UserPlus, 14, theme.muted))
                        .on_press(invite)
                        .interaction(iced::mouse::Interaction::Pointer)
                        .by_keys(
                            backcord_iced_kit::i18n::t(format!("Invite friends to {name}")),
                            theme.text,
                        ),
                    crate::controls::tip(
                        theme,
                        backcord_iced_kit::i18n::t(format!("Invite friends to {name}")),
                    ),
                    iced::widget::tooltip::Position::Top,
                )
                .gap(4),
            );
        }
        container(whole)
            .padding(Padding {
                left: 32.0,
                right: 8.0,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .height(STATUS)
            .align_y(Alignment::Center)
            .into()
    }

    /// A live stage's card under its channel, as Discord's: Live Now, its
    /// topic, how many speak and listen, and Listen In, which joins it.
    fn stage_card(
        self,
        room: &'a Room,
        live: &'a backcord_core::application::LiveStage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let t = backcord_iced_kit::i18n::t;
        let tr = backcord_iced_kit::i18n::tr;
        let card = column![
            row![
                self.cx.look.glyph(Icon::Stage, 14, theme.live),
                text(tr("Live Now"))
                    .size(12)
                    .font(backcord_iced_kit::fonts::BOLD)
                    .color(theme.live),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
            backcord_iced_kit::elide::elide(live.topic.as_str())
                .size(14)
                .font(backcord_iced_kit::fonts::BOLD)
                .color(theme.text),
            row![
                // Cut short with "…" where Listen In needs the room.
                container(
                    backcord_iced_kit::elide::elide(format!(
                        "{} · {}",
                        t(format!("{} speaking", live.speakers)),
                        t(format!("{} in audience", live.audience)),
                    ))
                    .size(12)
                    .color(theme.muted)
                )
                .width(Length::Fill)
                .clip(true),
                crate::controls::action(
                    theme,
                    tr("Listen In"),
                    crate::controls::Kind::Primary,
                    Some(Message::Side(Event::Voice(room.id.clone()))),
                )
                .small(),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        ]
        .spacing(2);
        container(
            container(card)
                .padding([6, 8])
                .width(Length::Fill)
                .clip(true)
                .style(move |_| rounded(theme.raised, ROW_RADIUS)),
        )
        .padding(Padding {
            left: 32.0,
            top: GAP,
            ..Padding::ZERO
        })
        .height(super::rows::STAGE_CARD)
        .into()
    }

    /// The line from a channel to its thread, 28 px wide: down from the
    /// channel and round into the thread, on down while another follows.
    pub(super) fn thread_line(self, continues: bool) -> Element<'a, Message> {
        let faint = self.cx.look.theme.faint;
        let down = bar(
            faint,
            1.5,
            if continues {
                room_tall() + GAP
            } else {
                13.0 + GAP
            },
        );
        let round = container(Space::new())
            .width(10.75)
            .height(7.5)
            .style(move |_| iced::widget::container::Style {
                border: iced::Border {
                    color: faint,
                    width: 1.5,
                    radius: corners([0.0, 0.0, 0.0, 6.0]),
                },
                ..Default::default()
            });
        container(stack![
            controls::placed(down, 17.25, 0.0),
            controls::placed(round, 17.25, 12.75),
        ])
        .width(28)
        .height(room_tall())
        .into()
    }

    /// A conversation's row; one that may be `dragged` is clicked through
    /// its `Drags`.
    pub(super) fn room_row(self, room: &'a Room, dragged: bool) -> Element<'a, Message> {
        if room.direct {
            return self.dm_row(room);
        }
        let theme = self.cx.look.theme;
        let pointed = self.cx.pointed.side.as_deref() == Some(room.id.as_str());
        let (ink, opacity) = self.row_ink(room, pointed);
        // While a drag is on, rows it can't land among dim.
        let (ink, opacity) = if self.s.arrange_dimmed(Some(&room.id), room.voice) {
            (
                faded(ink, crate::arrange::DIM),
                opacity * crate::arrange::DIM,
            )
        } else {
            (ink, opacity)
        };
        let terminal = crate::terminal::on(theme);
        let mut face = row![]
            .spacing(if terminal { 0 } else { 8 })
            .align_y(Alignment::Center);
        if terminal && !room.thread {
            // endcord's tree: the branch, and a voice channel's ring.
            use crate::terminal::{BRANCH, LAST, LINES, VOICE, words};
            let lead = self
                .s
                .tree
                .get(&room.id)
                .map_or(if room.tree_last { LAST } else { BRANCH }, String::as_str);
            face = face.push(words(lead, 15.0, faded(LINES, opacity)));
            if room.voice {
                face = face.push(words(VOICE, 16.0, faded(ink, opacity)));
            }
        } else if !room.thread {
            // As Phoenix's, the speaker is lit (green in Discord Phoenix, the
            // theme's own `live` in another) in the voice channel this
            // account is in.
            let voice = &self.cx.state.voice;
            let joined =
                room.voice && voice.active() && voice.room.as_deref() == Some(room.id.as_str());
            let icon_ink = if joined {
                theme.live
            } else if room.selected {
                theme.channel_white
            } else if room.unread {
                theme.secondary
            } else {
                theme.channel_read
            };
            // Only that channel's in Neon icons and text's glow.
            let look = if joined {
                crate::pictures::neon_on(self.cx.look, &self.cx.layout.prefs)
            } else {
                self.cx.look
            };
            face = face.push(look.glyph(room.icon, 20, faded(icon_ink, opacity)));
        }
        // Local Edits: the colour chosen here for its name, faded as the
        // row is (muted, or dimmed while a drag is on).
        let ink = crate::settings::localedit::channel_ink(&room.id)
            .map_or(ink, |chosen| faded(chosen, opacity));
        // Terminal: a channel that mentions this account in endcord's red,
        // an unread one bold.
        let (ink, weight) = if terminal && !room.badge.is_empty() {
            (faded(theme.danger_text, opacity), BOLD)
        } else if terminal && room.unread && !room.selected {
            (ink, BOLD)
        } else {
            (ink, MEDIUM)
        };
        let name = elide(room.name.as_str()).size(16).font(weight).color(ink);
        face = face.push(column![name].width(Length::Fill));
        // Channel Badges: its kind's, small, after its name.
        for kind in &room.kinds {
            let ground = if *kind == "NSFW" {
                theme.danger
            } else {
                theme.raised
            };
            let words = if *kind == "NSFW" {
                theme.danger_ink()
            } else {
                theme.secondary
            };
            face = face.push(
                container(
                    text(backcord_iced_kit::i18n::tr(kind))
                        .size(10)
                        .font(BOLD)
                        .color(faded(words, opacity))
                        .wrapping(text::Wrapping::None),
                )
                .padding([1, 4])
                .style(move |_| rounded(ground, 4.0)),
            );
        }
        // Someone else typing in it, as dots before its counts, who in
        // their tooltip.
        if !room.voice
            && let Some(dots) = crate::typing::row_typing(&self.cx, &room.id, theme.secondary)
        {
            face = face.push(dots);
        }
        // Call Timer: how long a voice channel's call has gone on.
        if crate::call::dock::call_timer(&self.cx.layout.prefs)
            && !room.people.is_empty()
            && let Some(started) = room.voice_started
        {
            face = face.push(
                crate::call::dock::call_clock(started)
                    .figures()
                    .size(12)
                    .color(faded(theme.muted, opacity)),
            );
        }
        // How many are in a voice channel of how many it takes.
        if room.voice_limit > 0 || !room.people.is_empty() {
            let limit = if room.voice_limit > 0 {
                room.voice_limit.to_string()
            } else {
                "\u{221e}".to_owned()
            };
            let full = room.voice_limit > 0 && room.people.len() >= room.voice_limit as usize;
            let (ground, ink) = (
                theme.raised,
                if full {
                    theme.danger_text
                } else {
                    theme.secondary
                },
            );
            face = face.push(
                container(
                    text(format!("{}/{limit}", room.people.len()))
                        .size(12)
                        .font(crate::fonts::SEMIBOLD)
                        .color(ink),
                )
                .padding([1, 6])
                .style(move |_| crate::style::rounded(ground, 8)),
            );
        }
        // Unread Count Badge: how many are unread, in the nav grey, before
        // the mentions.
        if !room.count.is_empty() && !room.selected {
            let (ground, ink) = (theme.raised, theme.secondary);
            face = face.push(
                container(
                    text(room.count.as_str())
                        .size(12)
                        .font(crate::fonts::SEMIBOLD)
                        .color(ink),
                )
                .padding([1, 6])
                .style(move |_| crate::style::rounded(ground, 8)),
            );
        }
        if !room.badge.is_empty() {
            face = face.push(count_pill(theme, &room.badge, ROW_COUNT, None));
        } else if !room.posts.is_empty() {
            // The forum's unread posts, a bold number in the nav grey.
            face = face.push(
                text(room.posts.as_str())
                    .size(12)
                    .font(BOLD)
                    .color(theme.nav_read),
            );
        }
        // The row's buttons in Neon icons and text's glow.
        let neon = self
            .cx
            .look
            .neon(crate::pictures::neon(&self.cx.layout.prefs));
        // Discord's invite button on a channel's row, under the pointer or
        // while it's selected, for one who may invite.
        // Fast Delete Channels: a trash can under the pointer, which asks.
        if pointed
            && !room.thread
            && crate::mod_tools::fast_delete(&self.cx.layout.prefs, self.cx.app, &room.id)
        {
            face = face.push(
                neon.icon_button(
                    Icon::Trash,
                    backcord_iced_kit::i18n::tr("Delete channel"),
                    Message::Side(Event::FastDelete(room.id.clone())),
                )
                .size(CHAT_BUTTON, 16),
            );
        }
        if self.s.header.invite && !room.thread && (pointed || room.selected) {
            face = face.push(
                neon.icon_button(
                    Icon::UserPlus,
                    backcord_iced_kit::i18n::tr("Create invite"),
                    Message::Side(Event::InviteTo(room.id.clone())),
                )
                .size(CHAT_BUTTON, 16),
            );
        }
        // A voice channel's chat opens without joining it, from a button
        // shown under the pointer or while it's selected, as in Discord.
        if room.chat && (pointed || room.selected) {
            face = face.push(
                neon.icon_button(
                    Icon::Forum,
                    backcord_iced_kit::i18n::tr("Open chat"),
                    Message::Side(Event::OpenChat(room.id.clone())),
                )
                .size(CHAT_BUTTON, 16),
            );
        }
        let message = if room.voice {
            Message::Side(Event::Voice(room.id.clone()))
        } else {
            Message::Side(Event::Select(room.id.clone()))
        };
        let row = self.row_face(
            room.id.clone(),
            face.into(),
            room.row_height(),
            room.selected,
            (!dragged).then_some(message),
            Some(room.id.clone()),
        );
        // A busy voice channel's card beside it, under the pointer.
        if pointed && room.voice && !room.people.is_empty() && !self.s.voice_card_off {
            return iced::widget::tooltip(
                row,
                self.voice_channel_card(&room.people),
                iced::widget::tooltip::Position::Right,
            )
            .gap(VOICE_CARD_GAP)
            .snap_within_viewport(true)
            .into();
        }
        // Channel Preview: a text channel's last kept messages beside it.
        if pointed
            && !room.voice
            && let Some(card) = crate::channel_extras::preview_card(self.cx, &room.id)
        {
            return iced::widget::tooltip(row, card, iced::widget::tooltip::Position::Right)
                .gap(VOICE_CARD_GAP)
                .snap_within_viewport(true)
                .into();
        }
        row
    }

    /// A row's ink, and its opacity: a muted one is faint until it's
    /// selected or pointed at.
    pub(super) fn row_ink(self, room: &Room, pointed: bool) -> (Color, f32) {
        let theme = self.cx.look.theme;
        let ink = if room.locked {
            if room.selected {
                theme.muted
            } else {
                theme.faint
            }
        } else if room.selected || room.unread {
            // Discord's channel list inks; a DM keeps the text colours.
            if room.direct {
                theme.text
            } else {
                theme.channel_white
            }
        } else if pointed {
            theme.secondary
        } else if room.direct {
            theme.muted
        } else {
            theme.channel_read
        };
        // Colour Labels: the name in the colour chosen for it.
        let ink = crate::colour_labels::ink(&self.cx.layout.prefs, &room.id).unwrap_or(ink);
        let opacity = if room.muted && !room.selected && !pointed {
            0.5
        } else {
            1.0
        };
        (faded(ink, opacity), opacity)
    }
}
