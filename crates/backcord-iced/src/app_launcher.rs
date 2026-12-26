//! The App Launcher, the composer's Apps button, as Discord's: the open
//! channel's apps, each with its commands, and the Activities Discord
//! offers there, in one list, searched by name. A command chosen is
//! written in the composer, its options as pills, as if picked after `/`;
//! an Activity starts in the voice call this account is in on the same
//! server (or DM), and otherwise says to join one. Every text wraps inside
//! the dialog. See docs/client/writing.md.

use backcord_core::{
    activity_host::{self, Listed},
    application::{Action, SlashCommand},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind},
    ctx::Ctx,
    fonts::{BOLD, SEMIBOLD},
    style::outlined,
    widgets::scroll_view,
};

/// The dialog's width at most, and an app's icon in it.
const WIDTH: f32 = 480.0;
const ICON: f32 = 24.0;

/// The launcher, while it's open.
#[derive(Debug, Default)]
pub struct Launcher {
    /// The room it opened in.
    pub room: String,
    pub query: String,
    /// The Activities offered, once asked; none where they can't run.
    pub shelf: Option<Result<Vec<Listed>, String>>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    Search(String),
    /// The Activities offered in the room it was opened in.
    Shelf(String, Result<Vec<Listed>, String>),
    Command(SlashCommand),
    /// Start this application's Activity in the call.
    Activity(String),
}

fn launcher(event: Event) -> Message {
    Message::Launcher(event)
}

/// Whether the composer offers it: a Discord channel.
pub fn offered(ctx: Ctx<'_>) -> bool {
    ctx.state
        .selected
        .as_deref()
        .and_then(backcord_core::discord::parse_room)
        .is_some()
}

/// The voice call's server, when this account is in one on the same server
/// (or in a DM's call from a DM) as `room`: where its Activities start.
pub fn call_here(app: &App, room: &str) -> bool {
    let server =
        |room: &str| backcord_core::discord::parse_room(room).map(|(server, _)| server.to_owned());
    let call = app.client.state().voice.room.as_deref();
    crate::call::activities::offered(call) && call.and_then(server) == server(room)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open => {
            let Some(room) = app.client.state().selected.clone() else {
                return Task::none();
            };
            app.client.dispatch(Action::AskAppCommands);
            let desktop = crate::desktop::desktop().activities();
            app.composer.launcher = Some(Launcher {
                room: room.clone(),
                query: String::new(),
                shelf: None,
            });
            let guild = backcord_core::discord::parse_room(&room)
                .map(|(server, _)| server)
                .filter(|server| *server != backcord_core::discord::DM_GUILD)
                .map(str::to_owned);
            let shelf = if desktop && !app.client.state().preview {
                Task::perform(activity_host::shelf(guild), move |shelf| {
                    launcher(Event::Shelf(room, shelf))
                })
            } else {
                Task::none()
            };
            Task::batch([app.sync(), shelf])
        }
        Event::Close => {
            app.composer.launcher = None;
            app.sync()
        }
        Event::Search(typed) => {
            if let Some(open) = app.composer.launcher.as_mut() {
                open.query = typed;
            }
            app.sync()
        }
        Event::Shelf(room, shelf) => {
            // Opened again in another server, it waits for that one's.
            if let Some(open) = app
                .composer
                .launcher
                .as_mut()
                .filter(|open| open.room == room)
            {
                open.shelf = Some(shelf);
            }
            app.sync()
        }
        Event::Command(picked) => {
            app.composer.launcher = None;
            app.client.dispatch(Action::LaunchCommand(picked));
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Activity(application) => {
            let Some(open) = app.composer.launcher.as_ref() else {
                return Task::none();
            };
            if !call_here(app, &open.room) {
                return Task::none();
            }
            app.composer.launcher = None;
            crate::call::update(
                app,
                crate::call::Event::Activities(crate::call::activities::Event::Start(application)),
            )
        }
    }
}

/// Whether `words` are found in any of `fields`, ignoring case.
fn found(words: &str, fields: &[&str]) -> bool {
    let words = words.trim().to_lowercase();
    words.is_empty()
        || fields
            .iter()
            .any(|field| field.to_lowercase().contains(&words))
}

fn wrapped<'a>(
    words: impl text::IntoFragment<'a>,
    size: u32,
    color: iced::Color,
) -> text::Text<'a> {
    text(words)
        .size(size)
        .color(color)
        .wrapping(text::Wrapping::WordOrGlyph)
}

/// The dialog, over the window, while it's open.
pub fn view<'a>(ctx: Ctx<'a>, open: &'a Launcher, call_here: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let ground = theme.sunken;
    let search = container(
        iced::widget::text_input(tr("Search apps and commands"), &open.query)
            .size(16)
            .padding(0)
            .on_input(|typed| launcher(Event::Search(typed)))
            .style(move |_, _| iced::widget::text_input::Style {
                background: iced::Color::TRANSPARENT.into(),
                border: iced::Border::default(),
                icon: ink,
                placeholder: hint,
                value: ink,
                selection,
            }),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(move |_| outlined(ground, iced::Color::TRANSPARENT, 8.0));
    let mut list = column![].spacing(6);
    // The apps' commands, under each app, in the index's order.
    let commands = ctx.app.slash_commands(&open.room, "");
    let mut apps: Vec<(String, String, Option<String>)> = Vec::new();
    for command in &commands {
        if !apps.iter().any(|(id, ..)| *id == command.app) {
            apps.push((
                command.app.clone(),
                command.app_name.clone(),
                command.app_icon.clone(),
            ));
        }
    }
    let heading = |label: &'a str| wrapped(label, 12, theme.secondary).font(BOLD);
    list = list.push(heading(tr("Commands")));
    let mut any = false;
    for (id, name, icon) in apps {
        let mine: Vec<&SlashCommand> = commands
            .iter()
            .filter(|command| command.app == id)
            .filter(|command| found(&open.query, &[&command.name, &command.description, &name]))
            .collect();
        if mine.is_empty() {
            continue;
        }
        any = true;
        list = list.push(
            row![
                ctx.avatar(icon.as_deref(), &name, ICON, 6.0, 1.0),
                container(wrapped(name.clone(), 14, theme.text).font(SEMIBOLD)).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        for command in mine {
            let mut words =
                column![wrapped(format!("/{}", command.name), 14, theme.text).font(SEMIBOLD)];
            if !command.description.is_empty() {
                words = words.push(wrapped(command.description.clone(), 12, theme.secondary));
            }
            let hover = theme.hover;
            list = list.push(
                button(words.spacing(2).width(Length::Fill))
                    .padding([6, 10])
                    .width(Length::Fill)
                    .on_press(launcher(Event::Command(command.clone())))
                    .style(controls::lit_style(None, hover, 6.0))
                    .by_keys(format!("/{}", command.name), theme.text),
            );
        }
    }
    if !any {
        let loading = ctx.state.app_commands.loading(&open.room);
        list = list.push(wrapped(
            if loading {
                tr("Loading...")
            } else {
                tr("No apps with commands here.")
            },
            14,
            theme.muted,
        ));
    }
    // The Activities Discord offers here.
    if let Some(shelf) = &open.shelf {
        list = list
            .push(Space::new().height(6))
            .push(heading(tr("Activities")));
        match shelf {
            Ok(activities) => {
                if !call_here {
                    list = list.push(wrapped(
                        tr("Join a voice channel here to start an Activity."),
                        14,
                        theme.muted,
                    ));
                }
                for activity in activities
                    .iter()
                    .filter(|activity| found(&open.query, &[&activity.name, &activity.description]))
                {
                    let mut words =
                        column![wrapped(activity.name.as_str(), 14, theme.text).font(SEMIBOLD)];
                    if !activity.description.is_empty() {
                        words =
                            words.push(wrapped(activity.description.as_str(), 12, theme.secondary));
                    }
                    list = list.push(
                        row![
                            ctx.avatar(activity.icon.as_deref(), &activity.name, ICON, 6.0, 1.0),
                            container(words.spacing(2)).width(Length::Fill),
                            controls::action(
                                theme,
                                tr("Start"),
                                Kind::Plain,
                                call_here.then(|| launcher(Event::Activity(
                                    activity.application.clone()
                                ))),
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    );
                }
            }
            Err(error) => {
                list = list.push(wrapped(
                    backcord_iced_kit::i18n::t(error.clone()),
                    14,
                    theme.muted,
                ));
            }
        }
    }
    let width = crate::shop::dialog_width(WIDTH, ctx.look.window.width);
    let body = column![
        row![
            container(wrapped(tr("Apps"), 20, theme.text).font(BOLD)).width(Length::Fill),
            controls::action(
                theme,
                tr("Close"),
                Kind::Ghost,
                Some(launcher(Event::Close))
            ),
        ]
        .align_y(Alignment::Center),
        search,
        scroll_view(list).height(Length::Shrink),
    ]
    .spacing(12)
    .padding(20)
    .width(width);
    let body = container(body).max_height(ctx.look.window.height - 48.0);
    crate::dialog::dialog(theme, body.into(), width, launcher(Event::Close))
}
