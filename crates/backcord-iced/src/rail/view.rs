//! The rail as it's drawn: its tiles and folders, what marks them, and the
//! card with who is in voice.

use super::items::{card_people, tile_initials};
use super::{column, *};

/// What a tile shows around it.
#[derive(Default)]
struct Marks<'a> {
    /// Its name to the keyboard's reader.
    name: String,
    selected: bool,
    badge: &'a str,
    /// Its speaker, and whether this account is in a call there.
    speaker: Option<(Media, bool)>,
    /// A right click on it opens its menu.
    menu: bool,
    /// What a middle click does, and the badge's own colour (Questify's).
    middle: Option<Message>,
    badge_ground: Option<Color>,
    /// Nothing unread in it: a little dimmed.
    read: bool,
    motion: Moves,
    /// Its picture, while it's the one carried.
    picture: Option<iced::advanced::image::Handle>,
}

/// What a drag does to a tile: something held over it would go into it,
/// when something last did, and whether it's the one carried.
#[derive(Clone, Copy, Default)]
struct Moves {
    into: bool,
    kicked: Option<Instant>,
    held: bool,
}

/// Questify's count on the Quests button, in its own colour: as the
/// mention count, on the rail's ring, its digits black or white as read.
fn tinted_pill<'a>(
    theme: &crate::theme::Theme,
    count: &str,
    ground: Color,
) -> Element<'a, Message> {
    let ink = crate::questify::ink_on(ground);
    let number = text(count.to_owned())
        .size(RAIL_COUNT.size)
        .font(BOLD)
        .color(ink)
        .wrapping(iced::widget::text::Wrapping::None);
    let mut pill = container(number)
        .padding([0.0, RAIL_COUNT.pad])
        .height(RAIL_COUNT.height)
        .align_y(Alignment::Center)
        .align_x(Alignment::Center);
    if count.chars().count() < 2 {
        pill = pill.width(RAIL_COUNT.height);
    }
    let rail = theme.rail;
    container(pill.style(move |_| rounded(ground, RAIL_COUNT.height / 2.0)))
        .padding(3)
        .style(move |_| rounded(rail, RAIL_COUNT.height / 2.0 + 3.0))
        .into()
}

/// A row's tile's middle, from the row's corner.
fn middle(item: &RailItem) -> iced::Point {
    iced::Point::new(WIDTH / 2.0, ABOVE + item.side() / 2.0)
}

impl<'a> View<'a> {
    pub fn rail_view(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let viewport = self.s.scroll;
        let items = &self.s.items;
        let top: f32 = items
            .iter()
            .enumerate()
            .map(|(i, item)| item.height(i))
            .sum();
        let mut rows = Rows::new(top);
        let arrangement = self.s.arrangement();
        let dragging = matches!(arrangement, Some((_, _, true)));
        let gap = arrangement.as_ref().map(|(held, aim, _)| (held, aim.gap));
        let tops = arranged(items, gap);
        let near = |at: f32, height: f32| {
            at + height >= viewport.offset - MARGIN
                && at <= viewport.offset + viewport.height + MARGIN
        };
        // Under everything, each folder's ground, which grows as it opens.
        for (index, item) in items.iter().enumerate() {
            let Kind::Folder { open, tint, .. } = item.kind else {
                continue;
            };
            let carried = gap.is_some_and(|(held, _)| dragging && held.start == index);
            let height = if open {
                strip_height(items, &tops, index, gap)
            } else {
                FOLDER
            };
            if !near(tops[index], height) {
                continue;
            }
            let ground = Color {
                a: 0.16,
                ..hex(tint)
            };
            rows.push(
                key(&format!("ground:{}", item.id)),
                tops[index],
                height,
                stretch(
                    (tops[index], tops[index]),
                    (FOLDER, height),
                    open && !carried,
                    ground,
                    // The closed tile's own corners, which it grows from.
                    icon_radius(FOLDER_RADIUS),
                ),
            );
        }
        // Rows that went shrink away under those there.
        let now = crate::widgets::motion::moment();
        for ghost in &self.s.ghosts {
            if now.saturating_duration_since(ghost.at) > GHOSTS || !near(ghost.to, TILE) {
                continue;
            }
            let height = ghost.item.height(1);
            let row = self.rail_row(1, &ghost.item, height, Moves::default());
            let to = ghost.to - ABOVE;
            let row = drift(to, to, middle(&ghost.item))
                .shown(false)
                .start(Some(Start {
                    at: ghost.at,
                    from: None,
                }))
                .wrap(row);
            rows.push(key(&ghost.item.id), to, height + ABOVE, row);
        }
        let mut carried = None;
        for (index, item) in items.iter().enumerate() {
            let height = item.height(index);
            let held = arrangement
                .as_ref()
                .filter(|(held, _, _)| held.contains(&index));
            let leads = held.is_some_and(|(held, _, _)| held.start == index);
            let lifted = dragging && leads;
            if !lifted && !near(tops[index], height) {
                continue;
            }
            let moves = Moves {
                into: dragging
                    && arrangement
                        .as_ref()
                        .is_some_and(|(_, aim, _)| aim.into == Some(index)),
                kicked: self
                    .s
                    .kick
                    .as_ref()
                    .filter(|(id, _)| *id == item.id)
                    .map(|(_, at)| *at),
                held: lifted,
            };
            // An open folder is carried closed; what went into another
            // shrinks away into it.
            let shown = match held {
                Some((_, _, true)) => leads,
                Some((_, aim, false)) => aim.into.is_none(),
                None => true,
            };
            let to = tops[index] - ABOVE;
            // The one carried is always in view, wherever its place is.
            let at = if lifted {
                viewport.offset + viewport.height / 2.0
            } else {
                to
            };
            let arrival = self.s.arrivals.iter().find(|come| come.id == item.id);
            let row = drift(at, to, middle(item))
                .shown(shown)
                .quiet(dragging)
                .start(arrival.map(|come| come.start))
                .lifted(self.lifted(item))
                .wrap(self.rail_row(index, item, height, moves));
            // Each row reaches above its tile for the call speaker.
            let row = (key(&item.id), at, height + ABOVE, row);
            if lifted {
                carried = Some(row);
            } else {
                rows.push(row.0, row.1, row.2, row.3);
            }
        }
        if let Some((key, at, height, row)) = carried {
            rows.push(key, at, height, row);
        }
        // Always in it, so the rows keep their state as a drag starts.
        let mut rows = mouse_area(rows);
        if dragging {
            rows = rows.interaction(iced::mouse::Interaction::Grabbing);
        }
        let rows: Element<'a, Message> = rows.into();
        // Tiles that only pass under the pointer say nothing.
        let list = crate::widgets::Settle::with(
            scroll_view(rows)
                .id(LIST)
                .on_scroll(|viewport| Message::Rail(Event::Scrolled(viewport)))
                .height(Length::Fill),
            |message| match message {
                Message::Rail(Event::Scrolled(viewport)) => Some(viewport),
                _ => None,
            },
            |message| match message {
                Message::Rail(Event::Point(id, entered)) => Some(crate::widgets::Pointed {
                    of: crate::app::key(id),
                    entered: *entered,
                }),
                _ => None,
            },
            0.0,
        );
        // Something carried to the rail's ends scrolls it.
        let list: Element<'a, Message> =
            backcord_iced_kit::widgets::marquee::edge_scroll(list, dragging);
        // A box dragged from the rail's margins, or anywhere with Ctrl,
        // picks the servers it touches.
        let list =
            backcord_iced_kit::widgets::marquee::Marquee::new(list, theme.accent, |area, done| {
                Message::Rail(Event::Boxed(area, done))
            })
            .forced(self.cx.modifiers.control());
        let line = container(bar(theme.outline, 32, 1)).center_x(WIDTH);
        // Server Labels: the names beside the tiles widen the rail.
        let across = WIDTH + crate::view_extras::labels_width(&self.cx.layout.prefs);
        let mut items = column![self.home_tile()].spacing(GAP).width(across);
        // Online Friends Count: how many friends are online, under the home.
        if backcord_core::tweaks::Tweak::OnlineCount.on() {
            let online = self
                .cx
                .state
                .friends
                .iter()
                .filter(|friend| {
                    friend
                        .presence
                        .is_some_and(|presence| presence != backcord_core::chat::Presence::Offline)
                })
                .count();
            items = items.push(
                container(
                    text(backcord_iced_kit::i18n::t(format!("{online} online")))
                        .size(10)
                        .font(BOLD)
                        .color(theme.secondary),
                )
                .center_x(WIDTH),
            );
        }
        // Workspaces: which group of servers shows.
        if let Some(spaces) = crate::place_tools::buttons(self.cx, &self.s.spaces, WIDTH) {
            items = items.push(spaces);
        }
        let items = items.push(line).push(list);
        container(items.padding(Padding {
            // The focus ring's round Direct Messages.
            top: ABOVE,
            bottom: 12.0,
            ..Padding::ZERO
        }))
        .width(across)
        .height(Length::Fill)
        .into()
    }

    /// What its row needs to be picked up, while `item` is held down.
    fn lifted(self, item: &RailItem) -> Option<Lifted<'a, Message>> {
        let drag = self.s.drag.as_ref().filter(|drag| drag.id == item.id)?;
        let items = &self.s.items;
        let held = held_span(items, &drag.id)?;
        let (aim, layout) = (drag.aim, self.cx.layout);
        Some(Lifted {
            moved: drag.moved,
            tucked: drag.moved && aim.into.is_some(),
            start: Message::Rail(Event::Lift),
            aim: Box::new(move |middle, outside| {
                let local = Local::of(layout);
                let placed = |id: &str| local.placed(id);
                let next = if outside || placed(&items[held.start].id) {
                    Aim::home(&held)
                } else {
                    aim_at(items, &held, aim, middle, &placed)
                };
                (next != aim).then_some(Message::Rail(Event::Aim(next)))
            }),
        })
    }

    /// The DM home: the app's logo, as Discord puts its own there.
    fn home_tile(self) -> Element<'a, Message> {
        let home = &self.s.home;
        let pointed = self.cx.pointed.rail.as_deref() == Some("");
        let lit = home.selected || pointed;
        let still = || {
            home_face(
                &self.cx.layout.prefs,
                self.cx.themes.look_id(self.cx.themes.chosen_id()),
                TILE as u32,
            )
        };
        let face: Element<'a, Message> = match self.cx.backdrop.moving_icon(TILE, self.cx.plays) {
            Some(moving) => moving,
            None => match still() {
                // The logo alone, on no ground.
                Some(logo) => container(Pic::square(logo, TILE)).center(TILE).into(),
                None => self.glyph_tile(Icon::Logo, lit),
            },
        };
        // Home Typing: someone typing in a DM shows on the button.
        let typing = backcord_core::tweaks::Tweak::HomeTyping.on()
            // The few rooms someone types in, not every room listed.
            && self.cx.state.typing.iter().any(|(id, names)| {
                !names.is_empty()
                    && self
                        .cx
                        .state
                        .rooms
                        .iter()
                        .any(|room| room.direct && room.id == *id)
            });
        let marks = Marks {
            name: backcord_iced_kit::i18n::tr("Direct messages").to_owned(),
            selected: home.selected,
            badge: if typing && home.badge.is_empty() {
                "•••"
            } else {
                &home.badge
            },
            ..Marks::default()
        };
        // Its badge reaches into the gap below it.
        container(self.tile_cell(
            String::new(),
            controls::tip(
                self.cx.look.theme,
                backcord_iced_kit::i18n::tr("Direct messages"),
            ),
            face,
            (TILE, 0.0),
            marks,
            Message::Rail(Event::Home),
        ))
        .height(TILE)
        .into()
    }

    /// A tile with one of the icons on the raised ground, in the accent;
    /// lit, on the accent.
    fn glyph_tile(self, icon: Icon, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, ink) = if lit {
            (theme.accent, theme.on_accent)
        } else {
            (theme.raised, theme.accent)
        };
        crate::widgets::motion::ground(
            self.cx.look.glyph(icon, 24, ink).boxed(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// The add-a-server tile: the raised ground, a step toward the rail's
    /// while at rest, with a disc of the text's colour and the rail's plus
    /// cut from it; lit, the accent, its plus cut through to it, as
    /// Phoenix's.
    fn add_face(self, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ground = if lit {
            theme.accent
        } else {
            crate::theme::mix(theme.raised, theme.rail, 0.83)
        };
        let (disc, plus) = (theme.text, if lit { theme.accent } else { theme.rail });
        let glyph = self
            .cx
            .look
            .glyph(Icon::Plus, ADD_PLUS, plus)
            .boxed(ADD_DISC);
        crate::widgets::motion::ground(
            container(
                container(glyph)
                    .center(ADD_DISC)
                    .style(move |_| rounded(disc, ADD_DISC / 2.0)),
            )
            .center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// Explore servers' tile: as Add a server's, with Phoenix's disc and
    /// its compass needle cut from it, lit in the accent.
    fn explore_face(self, lit: bool) -> Element<'a, Message> {
        self.glyph_face(Icon::Explore, lit)
    }

    /// A tile of one of Discord's glyphs, as Explore servers' and Quests'.
    fn glyph_face(self, icon: Icon, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, ink) = if lit {
            (theme.accent, theme.on_accent)
        } else {
            (
                crate::theme::mix(theme.raised, theme.rail, 0.83),
                theme.text,
            )
        };
        crate::widgets::motion::ground(
            container(self.cx.look.glyph(icon, 22, ink)).center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// The Favorites' tile: Discord's star on the raised ground, lit in the
    /// accent while open or pointed at.
    fn favorites_face(self, lit: bool) -> Element<'a, Message> {
        self.glyph_face(Icon::StarFilled, lit)
    }

    /// A server's or a DM's face: its picture, else its initials on the
    /// raised ground (the accent while lit); faded while out of reach.
    fn server_face(self, item: &RailItem, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let side = TILE as u32;
        let opacity = if item.unavailable { 0.5 } else { 1.0 };
        if let Some(picture) = item
            .icon
            .as_deref()
            .and_then(|url| self.cx.sharp_picture(url, side, true))
        {
            // A moving icon plays while pointed at, as Discord's.
            let square = iced::Size::new(TILE, TILE);
            // Whatever Messages' Animate choice is, which is of GIFs, emoji
            // and stickers; only Reduce Motion keeps it still.
            let cx = crate::ctx::Ctx {
                plays: self.cx.layout.prefs.reduce_motion != Some(true),
                ..self.cx
            };
            let moving = (self.cx.pointed.rail.as_deref() == Some(item.id.as_str()))
                .then(|| {
                    item.icon
                        .as_deref()
                        .and_then(backcord_core::chat::moving_banner)
                })
                .flatten()
                .and_then(|url| {
                    let at = iced::Rectangle::with_size(square);
                    cx.moving(&url, square, at, true)
                });
            if let Some(moving) = moving {
                return moving
                    .forever()
                    .still(Some(picture))
                    .radius(icon_radius(RADIUS))
                    .opacity(opacity)
                    .into();
            }
            return Pic::square(picture, TILE)
                .radius(icon_radius(RADIUS))
                .opacity(opacity)
                .into();
        }
        let (ground, ink) = if lit {
            (theme.accent, theme.accent_ink())
        } else {
            (theme.raised, theme.text)
        };
        let read = if is_read(item) && !lit { READ } else { 1.0 };
        let (ground, ink) = (
            crate::style::faded(ground, opacity),
            crate::style::faded(ink, opacity * read),
        );
        crate::widgets::motion::ground(
            container(text(tile_initials(item)).size(16).font(MEDIUM).color(ink)).center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// A closed folder's face: its colour, with its first four servers'
    /// icons in a square; open, the folder's own icon in its colour.
    fn folder_face(
        self,
        open: bool,
        tint: u32,
        preview: &[(String, Option<String>)],
        pointed: bool,
    ) -> Element<'a, Message> {
        let tint = hex(tint);
        // Plain Folder Icon: a closed folder is its glyph too.
        if open || backcord_core::tweaks::Tweak::PlainFolderIcon.on() {
            return self
                .cx
                .look
                .glyph(Icon::Folder, 24, tint)
                .boxed(FOLDER)
                .into();
        }
        const SMALL: f32 = 19.0;
        const STEP: f32 = 21.0;
        let raised = self.cx.look.theme.raised;
        // The stack takes the size of its first layer, so the faces after the
        // first would be squeezed out without one the folder's size.
        let mut faces = stack![Space::new().width(FOLDER).height(FOLDER)];
        for (index, (initial, icon)) in preview.iter().enumerate() {
            // Each one's outer corner is round, as the folder's.
            let mut radius = [icon_radius(4.0); 4];
            radius[[0, 1, 3, 2][index]] = icon_radius(13.0);
            let face: Element<'a, Message> = match icon
                .as_deref()
                .and_then(|url| self.cx.sharp_picture(url, SMALL as u32, true))
            {
                Some(picture) => Pic::square(picture, SMALL).radius_each(radius).into(),
                None => container(
                    text(initial.clone())
                        .size(8)
                        .font(BOLD)
                        .color(self.cx.look.theme.text),
                )
                .center(SMALL)
                .style(move |_| rounded(raised, corners(radius)))
                .into(),
            };
            let (x, y) = (
                4.0 + (index % 2) as f32 * STEP,
                4.0 + (index / 2) as f32 * STEP,
            );
            faces = faces.push(controls::placed(face, x, y));
        }
        let ground = Color {
            a: if pointed { 0.55 } else { 0.4 },
            ..tint
        };
        container(faces)
            .width(FOLDER)
            .height(FOLDER)
            .style(move |_| rounded(ground, icon_radius(FOLDER_RADIUS)))
            .into()
    }

    fn rail_row(
        self,
        index: usize,
        item: &'a RailItem,
        height: f32,
        motion: Moves,
    ) -> Element<'a, Message> {
        let pointed = self.cx.pointed.rail.as_deref() == Some(item.id.as_str());
        if item.kind == Kind::Divider {
            return if index == 0 {
                Space::new().into()
            } else {
                controls::placed(
                    bar(self.cx.look.theme.outline, 32, 1),
                    (WIDTH - 32.0) / 2.0,
                    ABOVE,
                )
            };
        }
        let lit = item.selected || pointed;
        // Questify's Quests button: its clicks and its menu.
        let questify = crate::questify::active(&self.cx.layout.prefs);
        let (face, side, message) = match &item.kind {
            Kind::Folder {
                open,
                tint,
                preview,
            } => (
                // Custom Folder Icons: a closed folder's own picture.
                (!*open)
                    .then(|| {
                        crate::look_plugins::folder_face(
                            &self.cx.layout.prefs,
                            &item.id,
                            FOLDER,
                            icon_radius(FOLDER_RADIUS),
                        )
                    })
                    .flatten()
                    .unwrap_or_else(|| self.folder_face(*open, *tint, preview, pointed)),
                FOLDER,
                // Opens once let go where it was pressed, else drags.
                Message::Rail(Event::Press(item.id.clone())),
            ),
            Kind::Dm => (
                self.server_face(item, lit),
                TILE,
                Message::Rail(Event::Dm(item.id.clone())),
            ),
            Kind::Add => (self.add_face(pointed), TILE, Message::Rail(Event::Join)),
            Kind::Explore => (
                self.explore_face(pointed || item.selected),
                TILE,
                Message::Rail(Event::Explore),
            ),
            Kind::Quests => (
                self.glyph_face(Icon::Quests, pointed || item.selected),
                TILE,
                if questify {
                    Message::Questify(crate::questify::Event::Click(0))
                } else {
                    Message::Rail(Event::Quests)
                },
            ),
            Kind::Favorites => (
                self.favorites_face(lit),
                TILE,
                Message::Rail(Event::Favorites),
            ),
            _ => (
                self.server_face(item, lit),
                TILE,
                Message::Rail(Event::Press(item.id.clone())),
            ),
        };
        let open_folder = matches!(item.kind, Kind::Folder { open: true, .. });
        let marks = Marks {
            name: item.name.clone(),
            selected: item.selected,
            badge: if open_folder { "" } else { &item.badge },
            speaker: item
                .media
                .filter(|_| !open_folder)
                .map(|media| (media, item.call)),
            menu: !matches!(item.kind, Kind::Add | Kind::Quests | Kind::Explore)
                || (questify && item.kind == Kind::Quests),
            middle: (questify && item.kind == Kind::Quests)
                .then(|| Message::Questify(crate::questify::Event::Click(1))),
            badge_ground: (item.kind == Kind::Quests)
                .then(|| crate::questify::badge_color(&self.cx.layout.prefs))
                .flatten(),
            read: is_read(item),
            motion,
            picture: item
                .icon
                .as_deref()
                .filter(|_| motion.held)
                .and_then(|url| self.cx.sharp_picture(url, TILE as u32, true)),
        };
        // A server out of reach in a Discord outage says so, besides
        // fading.
        let name = if item.unavailable {
            Cow::Owned(backcord_iced_kit::i18n::t(format!(
                "{} (unavailable in a Discord outage)",
                item.name
            )))
        } else {
            Cow::Borrowed(item.name.as_str())
        };
        // Who is in which voice channel, made only under the pointer, and
        // the first line of its note.
        let note = crate::floating_notes::first_line(&self.cx.layout.prefs, &item.id);
        let tip = if pointed && !item.busy.0.is_empty() {
            self.voice_card(name, &item.busy.0, note)
        } else {
            self.name_tip(name, note)
        };
        // Colour Labels: the dot of the colour chosen for it.
        let face = crate::colour_labels::dotted(
            &self.cx.layout.prefs,
            &item.id,
            face,
            self.cx.look.theme.rail,
        );
        // Picked with others, a ring in the accent round it.
        let face: Element<'a, Message> = if self.s.picked.contains(&item.id) {
            let accent = self.cx.look.theme.accent;
            let radius = icon_radius(if side == FOLDER {
                FOLDER_RADIUS
            } else {
                RADIUS
            });
            stack![
                face,
                container(Space::new())
                    .width(side)
                    .height(side)
                    .style(move |_| iced::widget::container::Style {
                        border: iced::Border {
                            color: accent,
                            width: 3.0,
                            radius: radius.into(),
                        },
                        ..Default::default()
                    }),
            ]
            .into()
        } else {
            face
        };
        // Server Labels: the name beside the tile, which a click opens too.
        let label = crate::view_extras::server_label(self.cx, item, side, message.clone());
        let cell = self.tile_cell(item.id.clone(), tip, face, (side, ABOVE), marks, message);
        let tile = container(cell).width(WIDTH).height(height + ABOVE);
        match label {
            Some(label) => iced::widget::row![tile, label].into(),
            None => tile.into(),
        }
    }

    /// A tile of `side` in its cell across the rail, `above` px under the
    /// cell's top: the tile under the pointer's watch, its badge and speaker, its tooltip.
    fn tile_cell(
        self,
        id: String,
        tip: Element<'a, Message>,
        face: Element<'a, Message>,
        (side, above): (f32, f32),
        marks: Marks<'a>,
        message: Message,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let left = (WIDTH - side) / 2.0;
        let face = Tile {
            radius: icon_radius(if side == FOLDER {
                FOLDER_RADIUS
            } else {
                RADIUS
            }),
            accent: theme.accent,
            bright: if marks.read { READ } else { 1.0 },
            into: marks.motion.into,
            knocked: marks.motion.kicked,
            held: marks.motion.held,
            picture: marks.picture,
            card: None,
        }
        .wrap(face);
        let mut layers = stack![];
        // A key opens at once what a press holds until it's let go.
        let opens = match &message {
            Message::Rail(Event::Press(id)) if side == FOLDER => {
                Message::Rail(Event::Folder(id.clone()))
            }
            Message::Rail(Event::Press(id)) => Message::Rail(Event::Server(id.clone())),
            other => other.clone(),
        };
        let role = Role::Row {
            list: Listed::Servers,
            selected: marks.selected,
        };
        let keys =
            press(marks.name, role, theme.text, Some(opens)).round(icon_radius(RADIUS), RING_GAP);
        let mut tile = mouse_area(face)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_enter(Message::Rail(Event::Point(id.clone(), true)))
            .on_exit(Message::Rail(Event::Point(id.clone(), false)))
            .on_press(message);
        if let Some(middle) = marks.middle {
            tile = tile.on_middle_press(middle);
        }
        // Where in the window it was pressed: the rail scrolls.
        let tile: Element<'a, Message> = if marks.menu {
            let spot = self.cx.pressed;
            RightPress::new(tile, move |_| {
                Message::Rail(Event::Menu(id.clone(), spot.get()))
            })
            .into()
        } else {
            tile.into()
        };
        let tile = tooltip(keys.wrap(tile), tip, tooltip::Position::Right)
            .gap(8)
            .snap_within_viewport(true);
        layers = layers.push(controls::placed(tile, left, above));
        // Always there, so it pops as its count comes and changes.
        let count: Element<'a, Message> = match marks.badge_ground {
            _ if marks.badge.is_empty() => Space::new().into(),
            Some(ground) => tinted_pill(theme, marks.badge, ground),
            None => count_pill(theme, marks.badge, RAIL_COUNT, Some(theme.rail)),
        };
        let counts = if marks.badge.is_empty() {
            0
        } else {
            key(marks.badge)
        };
        // Its right and bottom edges 4 px past the tile's.
        layers = layers.push(
            container(bounce(count, counts))
                .width(left + side + BELOW)
                .height(above + side + BELOW)
                .align_x(Alignment::End)
                .align_y(Alignment::End),
        );
        if let Some((media, joined)) = marks.speaker {
            layers = layers.push(controls::placed(
                self.speaker(media, joined),
                left + side + 3.0 - 20.0,
                above - 3.0,
            ));
        }
        layers.width(WIDTH).height(above + side + BELOW).into()
    }

    /// People in voice: a white speaker, camera or screen on grey, on a
    /// ring of the rail's colour; on green while this account is in the
    /// call, with a dark copy a pixel lower as its shadow, which the light
    /// green needs at this size.
    fn speaker(self, media: Media, joined: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let icon = match media {
            Media::Voice => Icon::Speaker,
            Media::Video => Icon::Video,
            Media::Screen => Icon::ScreenShare,
        };
        let rail = theme.rail;
        let ground = if joined {
            theme.live
        } else {
            theme.button_default
        };
        // The grey ground is light on a light theme.
        let ink = if joined { Color::WHITE } else { theme.text };
        let glyph = self.cx.look.glyph(icon, 12, ink);
        let face: Element<'a, Message> = if joined {
            let shadow = Color {
                a: 0.45,
                ..Color::BLACK
            };
            stack![
                controls::placed(self.cx.look.glyph(icon, 12, shadow), 0.0, 1.0),
                glyph,
            ]
            .into()
        } else {
            glyph.into()
        };
        container(
            container(face)
                .center(16)
                .style(move |_| rounded(ground, 8)),
        )
        .center(20)
        .style(move |_| rounded(rail, 10))
        .into()
    }

    /// A name's tooltip: wrapped within [`CARD_WIDTH`] + 40 px, and cut
    /// off with an ellipsis past a hundred and twenty characters, as
    /// Discord's, so a folder of many servers doesn't run across the window.
    fn name_tip(self, name: Cow<'a, str>, note: Option<String>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut name = name.into_owned();
        if name.chars().count() > 120 {
            name = name
                .chars()
                .take(120)
                .collect::<String>()
                .trim_end()
                .to_owned()
                + "…";
        }
        let mut tip = column![text(name).size(14).font(BOLD).color(theme.text)].spacing(2);
        if let Some(note) = note {
            tip = tip.push(text(note).size(13).color(theme.secondary));
        }
        container(tip)
            .padding([7, 10])
            .max_width(CARD_WIDTH + 40.0)
            .style(controls::tip_style(theme))
            .into()
    }

    /// A server's tooltip while people are in its voice channels, as
    /// Discord's: its name, then everyone in voice in one row after a
    /// speaker, and those sharing a screen in one after a screen, the first
    /// [`CARD_FACES`] faces each and how many more.
    fn voice_card(
        self,
        name: Cow<'a, str>,
        busy: &'a [Arc<ChatRoom>],
        note: Option<String>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let hidden = hidden_people(self.cx.state);
        let mut card = column![text(name).size(14).font(BOLD).color(theme.text)]
            .spacing(8)
            .width(CARD_WIDTH);
        if let Some(note) = note {
            card = card.push(text(note).size(13).color(theme.secondary));
        }
        let people: Vec<&'a VoicePerson> = card_people(busy, &hidden).collect();
        let sharing: Vec<&'a VoicePerson> = people
            .iter()
            .copied()
            .filter(|person| person.streaming)
            .collect();
        for (icon, group) in [(Icon::Speaker, &people), (Icon::ScreenShare, &sharing)] {
            if group.is_empty() {
                continue;
            }
            card = card.push(
                row![self.cx.look.glyph(icon, 16, theme.muted), self.faces(group),]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
        }
        container(card)
            .padding([10, 12])
            .style(controls::tip_style(theme))
            .into()
    }

    /// Overlapping faces, the first [`CARD_FACES`], and how many more, on
    /// rings of the tooltip's colour.
    pub(super) fn faces(self, people: &[&'a VoicePerson]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // A step from the card's own colour in every theme: the raised ground
        // is the card's in some, and near black in others.
        let (ring, ink) = (theme.tooltip, theme.text);
        let ground = crate::style::faded(ink, 0.16);
        let shown = people.len().min(CARD_FACES);
        let more = people.len() - shown;
        let count = shown + usize::from(more > 0);
        let mut layers = stack![Space::new().width(count as f32 * 20.0 + 6.0).height(26)];
        for (index, person) in people.iter().take(shown).enumerate() {
            layers = layers.push(controls::placed(
                container(
                    // On a ground: an avatar with see-through parts, or all
                    // of it, is a face still, not a hole in the card.
                    container(self.cx.avatar(
                        person.avatar.as_deref(),
                        &person.name,
                        22.0,
                        11.0,
                        1.0,
                    ))
                    .center(22)
                    .style(move |_| rounded(ground, 11)),
                )
                .center(26)
                .style(move |_| rounded(ring, 13)),
                index as f32 * 20.0,
                0.0,
            ));
        }
        if more > 0 {
            layers = layers.push(controls::placed(
                container(
                    container(
                        text(format!("+{}", more.min(99)))
                            .size(10)
                            .font(BOLD)
                            .color(ink)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .center(22)
                    .style(move |_| rounded(ground, 11)),
                )
                .center(26)
                .style(move |_| rounded(ring, 13)),
                shown as f32 * 20.0,
                0.0,
            ));
        }
        layers.into()
    }
}
