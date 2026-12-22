//! A Discord server's Notification Settings (`state.notification_settings`),
//! as Discord's dialog has them: Mute with what it means, Server
//! Notification Settings' four levels, Suppress Highlights, Suppress
//! @everyone and @here, Suppress All Role @mentions, Mute New Events and
//! Mobile Push Notifications, then Notification Overrides: a channel or
//! category picked to add, and each one with a level or mute of its own,
//! its level chosen from four radios, its Mute ticked, and its X taking it
//! off. Every change goes to Discord at once, as the menus' do, and shows
//! once Discord confirms it.

use backcord_core::{
    application::NotificationPlace,
    chat::{Muting, NotificationChange, NotifyLevel},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Border, Element, Length,
    widget::{Space, button, column, container, row, text},
};

use super::{Event, View, message};
use crate::{
    app::Message,
    controls::{Kind, action, lights},
    dialog::buttons,
    elide::elide,
    fonts::SEMIBOLD,
    form,
    pictures::Icon,
    style::rounded,
};

/// The dialog's width, an override's row, and its cells: the radios'
/// and Mute's, and the X's.
const WIDTH: f32 = 600.0;
const ROW: f32 = 48.0;
const CELL: f32 = 64.0;
const REMOVE: f32 = 28.0;
const REMOVE_GLYPH: u32 = 14;
/// A radio's ring and dot, and Mute's box.
const RADIO: f32 = 20.0;
const RADIO_DOT: f32 = 10.0;
const BOX: f32 = 20.0;
const BOX_GLYPH: u32 = 14;

/// The levels, in the order the dialog offers them.
const LEVELS: [NotifyLevel; 4] = [
    NotifyLevel::All,
    NotifyLevel::Hybrid,
    NotifyLevel::Mentions,
    NotifyLevel::Nothing,
];

/// A level as Server Notification Settings words it.
fn level_name(level: NotifyLevel) -> &'static str {
    match level {
        NotifyLevel::All => tr("All Messages"),
        NotifyLevel::Hybrid => tr("@mentions + Unreads"),
        NotifyLevel::Mentions => tr("Only @mentions"),
        NotifyLevel::Nothing => tr("Nothing"),
    }
}

/// A level as Notification Overrides' columns word it.
fn column_name(level: NotifyLevel) -> &'static str {
    match level {
        NotifyLevel::All => tr("All"),
        NotifyLevel::Hybrid => tr("Mentions + Unreads"),
        NotifyLevel::Mentions => tr("Mentions"),
        NotifyLevel::Nothing => tr("Nothing"),
    }
}

impl<'a> View<'a> {
    /// The open server's Notification Settings.
    pub(super) fn notifications_view(self) -> Option<Element<'a, Message>> {
        let state = self.cx.state;
        let server = state.notification_settings.as_ref()?;
        let app = self.cx.app;
        let known = app.server_notifications(server)?;
        let theme = self.cx.look.theme;
        let name = state
            .servers
            .iter()
            .find(|listed| listed.id == *server)
            .map(|listed| listed.name.clone())
            .unwrap_or_default();
        let change = |change| message(Event::Notify(server.clone(), change));
        let own = known.own;
        let level = own.level.unwrap_or(own.inherited);
        let mute = if own.muted {
            Muting::Off
        } else {
            Muting::Always
        };
        let mute_switch = form::switch(
            t(format!("Mute {name}")),
            own.muted,
            Some(change(NotificationChange::Mute(mute))),
        )
        .description(tr(
            "Muting a server prevents unread indicators and notifications from appearing unless you are mentioned.",
        ));
        let until = own.muted_until.map(|until| {
            let twelve = self.cx.layout.prefs.twelve_hour_clock;
            form::note(
                theme,
                t(format!(
                    "Muted until {}",
                    crate::place_menus::until(until / 1000, twelve)
                )),
            )
        });
        let levels = form::options(
            theme,
            LEVELS
                .iter()
                .map(|level| form::Choice {
                    title: level_name(*level).into(),
                    description: "".into(),
                    colour: None,
                    offered: true,
                })
                .collect(),
            LEVELS.iter().position(|known| *known == level),
            true,
            move |index| change(NotificationChange::Level(Some(LEVELS[index]))),
        );
        let switch = |label: &'static str, on: bool, to: NotificationChange| {
            form::switch(tr(label), on, Some(change(to)))
        };
        let mut body: Vec<Element<'a, Message>> = vec![
            self.cx
                .look
                .dialog_head(tr("Notification Settings"), message(Event::CloseNotify)),
            form::note(theme, name),
            mute_switch.view(self.cx.look),
        ];
        body.extend(until);
        body.extend([
            form::rule(theme),
            form::heading(theme, tr("SERVER NOTIFICATION SETTINGS")),
            levels,
            form::rule(theme),
            switch(
                "Suppress Highlights",
                known.suppress_highlights,
                NotificationChange::SuppressHighlights(!known.suppress_highlights),
            )
            .description(tr(
                "Highlights provide occasional updates when your friends are chatting in busy servers, and more.",
            ))
            .view(self.cx.look),
            switch(
                "Suppress @everyone and @here",
                known.suppress_everyone,
                NotificationChange::SuppressEveryone(!known.suppress_everyone),
            )
            .view(self.cx.look),
            switch(
                "Suppress All Role @mentions",
                known.suppress_roles,
                NotificationChange::SuppressRoles(!known.suppress_roles),
            )
            .view(self.cx.look),
            switch(
                "Mute New Events",
                known.mute_events,
                NotificationChange::MuteEvents(!known.mute_events),
            )
            .view(self.cx.look),
            switch(
                "Mobile Push Notifications",
                known.mobile_push,
                NotificationChange::MobilePush(!known.mobile_push),
            )
            .view(self.cx.look),
            form::rule(theme),
            form::heading(theme, tr("NOTIFICATION OVERRIDES")),
            form::note(
                theme,
                tr("Add a channel to override its default notification settings"),
            ),
        ]);
        let places = app.notification_places(server);
        let (overridden, others): (Vec<_>, Vec<_>) =
            places.into_iter().partition(|place| place.overridden);
        let rooms: Vec<String> = others.iter().map(|place| place.room.clone()).collect();
        body.push(
            form::dropdown(
                others.iter().map(place_label).collect(),
                None,
                self.s.notify_pick,
                message(Event::NotifyPick),
                move |index| message(Event::NotifyAdd(rooms[index].clone())),
            )
            .face(tr("Select a channel or category").to_owned())
            .enabled(!others.is_empty())
            .view(self.cx.look),
        );
        if !overridden.is_empty() {
            body.push(self.override_head());
            for place in overridden {
                body.push(self.override_row(place));
            }
        }
        body.push(buttons([action(
            theme,
            tr("Done"),
            Kind::Primary,
            Some(message(Event::CloseNotify)),
        )
        .into()]));
        Some(
            self.cx
                .look
                .framed(body, WIDTH, message(Event::CloseNotify)),
        )
    }

    /// Notification Overrides' column headings.
    fn override_head(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let small = |words: &'static str| {
            container(
                text(words)
                    .size(11)
                    .font(SEMIBOLD)
                    .color(theme.secondary)
                    .center(),
            )
            .center_x(CELL)
        };
        let mut head = row![
            text(tr("Channel or Category"))
                .size(11)
                .font(SEMIBOLD)
                .color(theme.secondary)
                .width(Length::Fill)
        ]
        .align_y(Alignment::Center);
        for level in LEVELS {
            head = head.push(small(column_name(level)));
        }
        head.push(small(tr("Mute")))
            .push(Space::new().width(REMOVE))
            .into()
    }

    /// An override: its name, with a category's channel count or a
    /// channel's category, its level's radios, Mute, and its X.
    fn override_row(self, place: NotificationPlace) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let room = place.room.clone();
        let settings = place.settings;
        let level = settings.level.unwrap_or(settings.inherited);
        let detail = if place.category {
            if place.channels == 1 {
                tr("1 channel").to_owned()
            } else {
                t(format!("{} channels", place.channels))
            }
        } else {
            match &place.under {
                Some(category) => t(format!("in {category}")),
                None => tr("No Category").to_owned(),
            }
        };
        let change = |change| message(Event::Notify(room.clone(), change));
        let mut line = row![
            column![
                elide(place_label(&place))
                    .size(15)
                    .font(SEMIBOLD)
                    .color(theme.text),
                elide(detail).size(12).color(theme.secondary),
            ]
            .spacing(1)
            .width(Length::Fill)
        ]
        .align_y(Alignment::Center);
        for choice in LEVELS {
            line = line.push(
                container(self.radio(
                    choice == level,
                    change(NotificationChange::Level(Some(choice))),
                ))
                .center_x(CELL),
            );
        }
        let muting = if settings.muted {
            Muting::Off
        } else {
            Muting::Always
        };
        line = line
            .push(
                container(self.tick(settings.muted, change(NotificationChange::Mute(muting))))
                    .center_x(CELL),
            )
            .push(
                self.cx
                    .look
                    .icon_button(
                        Icon::X,
                        t(format!("Remove notification override for {}", place.name)),
                        Some(change(NotificationChange::Clear)),
                    )
                    .size(REMOVE, REMOVE_GLYPH),
            );
        container(line).center_y(ROW).width(Length::Fill).into()
    }

    /// A radio of an override's row, lit when chosen.
    fn radio(self, on: bool, press: Message) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (accent, ring) = (theme.accent, theme.secondary);
        let dot: Element<'a, Message> = if on {
            container(Space::new())
                .width(RADIO_DOT)
                .height(RADIO_DOT)
                .style(move |_| rounded(accent, RADIO_DOT / 2.0))
                .into()
        } else {
            Space::new().into()
        };
        let face = container(dot)
            .center(RADIO)
            .style(move |_| container::Style {
                border: Border {
                    color: if on { accent } else { ring },
                    width: 2.0,
                    radius: (RADIO / 2.0).into(),
                },
                ..Default::default()
            });
        bare(face, press, theme.wash(0.06))
    }

    /// Mute's box of an override's row, ticked while it's muted.
    fn tick(self, on: bool, press: Message) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (accent, ring) = (theme.accent, theme.secondary);
        let inside: Element<'a, Message> = if on {
            self.cx
                .look
                .glyph(Icon::Check, BOX_GLYPH, theme.on_accent)
                .into()
        } else {
            Space::new().into()
        };
        let face = container(inside)
            .center(BOX)
            .style(move |_| container::Style {
                background: on.then(|| accent.into()),
                border: Border {
                    color: if on { accent } else { ring },
                    width: 2.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
        bare(face, press, theme.wash(0.06))
    }
}

/// A press on `face`, on `wash` under the pointer.
fn bare<'a>(
    face: impl Into<Element<'a, Message>>,
    press: Message,
    wash: iced::Color,
) -> Element<'a, Message> {
    button(face)
        .padding(4)
        .on_press(press)
        .style(move |_, status| button::Style {
            background: lights(status).then(|| wash.into()),
            border: Border::default().rounded(6),
            ..Default::default()
        })
        .into()
}

/// A channel's or category's name as the dialog lists it: a category's in
/// capitals, a text channel's after its `#`.
fn place_label(place: &NotificationPlace) -> String {
    if place.category {
        place.name.to_uppercase()
    } else if place.voice {
        place.name.clone()
    } else {
        format!("#{}", place.name)
    }
}
