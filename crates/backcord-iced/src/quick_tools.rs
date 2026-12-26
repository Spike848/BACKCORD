//! Three small plug-ins in the window (their settings are
//! `settings/pages/quick_tools.rs`): Quick Delete's key, which deletes this
//! account's newest message in the open channel without asking; Send
//! Timestamps' button beside the composer, its dialog that inserts a
//! Discord timestamp (`<t:SECONDS:STYLE>`) and its key that turns the times
//! written in the draft into timestamps; and Game Activity Toggle's gamepad
//! on the account card, which shares the game played or stops.

use backcord_core::{
    application::Action,
    chat::Delivery,
    network::Network,
    quick_tools::{DEFAULT_STYLE, STYLES},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, operation, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    composer::Writing,
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    pictures::Icon,
};

/// Send Timestamps' fields' ids.
pub const STAMP_DATE: &str = "stamp-date";
const STAMP_TIME: &str = "stamp-time";
/// Its width.
const WIDTH: f32 = 460.0;

/// Send Timestamps' dialog as written: the date, the time, and the style
/// by its place in [`STYLES`].
#[derive(Clone, Debug)]
pub struct Stamp {
    pub date: String,
    pub time: String,
    pub style: usize,
}

impl Stamp {
    /// The moment written, in Unix seconds, if it reads.
    fn seconds(&self) -> Option<i64> {
        backcord_core::quick_tools::local_seconds(&self.date, &self.time)
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Send Timestamps: the composer's button, the dialog's fields, its
    /// Now, a style picked, Insert and closing it.
    Open,
    Date(String),
    Time(String),
    Now,
    Style(usize),
    Insert,
    Close,
    /// Game Activity Toggle's gamepad.
    ToggleGame,
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open => {
            let (date, time) = backcord_core::quick_tools::now_fields();
            app.stamp = Some(Stamp {
                date,
                time,
                style: DEFAULT_STYLE,
            });
            operation::focus(STAMP_DATE)
        }
        Event::Date(date) => {
            if let Some(stamp) = &mut app.stamp {
                stamp.date = date;
            }
            Task::none()
        }
        Event::Time(time) => {
            if let Some(stamp) = &mut app.stamp {
                stamp.time = time;
            }
            Task::none()
        }
        Event::Now => {
            if let Some(stamp) = &mut app.stamp {
                (stamp.date, stamp.time) = backcord_core::quick_tools::now_fields();
            }
            Task::none()
        }
        Event::Style(at) => {
            if let Some(stamp) = &mut app.stamp {
                stamp.style = at.min(STYLES.len() - 1);
            }
            Task::none()
        }
        Event::Insert => {
            let Some(stamp) = &app.stamp else {
                return Task::none();
            };
            let Some(seconds) = stamp.seconds() else {
                return Task::none();
            };
            let tag = backcord_core::quick_tools::tag(seconds, STYLES[stamp.style].0);
            app.stamp = None;
            crate::composer::insert(app, Writing::Draft, &tag);
            crate::composer::refocus(app)
        }
        Event::Close => {
            app.stamp = None;
            crate::composer::refocus(app)
        }
        Event::ToggleGame => {
            let shown = app.client.state().discord_show_game;
            app.client.dispatch(Action::ShowGame(!shown));
            app.sync()
        }
    }
}

/// Quick Delete: this account's newest message in the open channel,
/// deleted at once, while the plug-in is on.
pub fn quick_delete(app: &mut App) -> Task<Message> {
    // Among older messages jumped to, the last one isn't the newest.
    if !backcord_core::quick_tools::quick_delete() || app.client.state().detached {
        return Task::none();
    }
    // One still on its way, or that didn't go, is the newest all the same:
    // the one before it isn't deleted in its place.
    let newest = app.timeline.messages.iter().rev().find(|message| {
        message.own
            && !message.deleted
            && (message.can_delete || message.delivery != Delivery::default())
    });
    let Some(item) = newest
        .filter(|message| message.can_delete && message.delivery == Delivery::default())
        .map(|message| message.item.clone())
    else {
        return Task::none();
    };
    app.client.dispatch(Action::DeleteNow(item));
    app.sync()
}

/// Send Timestamps' Alt+T: the times written in the draft turned into
/// timestamps, the caret after the text.
pub fn convert_times(app: &mut App) -> Task<Message> {
    if !backcord_core::quick_tools::convert_times() {
        return Task::none();
    }
    let draft = app.client.state().draft();
    let converted = backcord_core::quick_tools::times_to_timestamps(draft);
    if converted == draft {
        return Task::none();
    }
    let caret = converted.len();
    crate::composer::replace_text(app, Writing::Draft, converted, caret);
    crate::composer::refocus(app)
}

/// Send Timestamps' button beside the composer, in a Discord room it can
/// write in, while the plug-in is on.
pub fn composer_button(ctx: Ctx<'_>, enabled: bool) -> Option<Element<'_, Message>> {
    let discord = ctx
        .state
        .selected_room()
        .is_some_and(|room| room.network == Network::Discord);
    if !enabled || !discord || !ctx.layout.prefs.send_timestamps.unwrap_or(false) {
        return None;
    }
    Some(crate::composer::composer_button(
        ctx,
        Icon::Timestamp,
        tr("Insert a timestamp"),
        22,
        ctx.look.theme.secondary,
        Some(Message::QuickTools(Event::Open)),
    ))
}

/// Game Activity Toggle's gamepad on the account card, while the plug-in
/// is on and Discord is linked: struck through while the game isn't
/// shared. Its icon, what it says and what it sends.
pub fn game_button(ctx: Ctx<'_>, linked: bool) -> Option<(Icon, &'static str, bool, Message)> {
    if !linked || !ctx.layout.prefs.game_activity_toggle.unwrap_or(false) {
        return None;
    }
    let shown = ctx.state.discord_show_game;
    Some(if shown {
        (
            Icon::Gamepad,
            tr("Stop sharing your game activity"),
            false,
            Message::QuickTools(Event::ToggleGame),
        )
    } else {
        (
            Icon::GamepadOff,
            tr("Share your game activity"),
            true,
            Message::QuickTools(Event::ToggleGame),
        )
    })
}

fn send(event: Event) -> Message {
    Message::QuickTools(event)
}

/// Send Timestamps' dialog, while open: the date and the time, each style
/// with how it reads, and Insert.
pub fn stamp_view<'a>(stamp: Option<&'a Stamp>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let stamp = stamp?;
    let theme = ctx.look.theme;
    let close = send(Event::Close);
    let seconds = stamp.seconds();
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Insert a Timestamp"), close.clone()),
        form::note(
            theme,
            tr("Everyone sees it in their own time zone and language."),
        ),
        row![
            column![
                form::heading(theme, tr("Date")),
                form::field(theme, STAMP_DATE, "YYYY-MM-DD", &stamp.date)
                    .on_input(|date| send(Event::Date(date)))
                    .on_submit(send(Event::Insert)),
            ]
            .spacing(8),
            column![
                form::heading(theme, tr("Time")),
                form::field(theme, STAMP_TIME, "HH:MM", &stamp.time)
                    .on_input(|time| send(Event::Time(time)))
                    .on_submit(send(Event::Insert)),
            ]
            .spacing(8),
            action(theme, tr("Now"), Kind::Plain, Some(send(Event::Now))),
        ]
        .spacing(12)
        .align_y(Alignment::End)
        .into(),
        form::heading(theme, tr("FORMAT")),
    ];
    for (at, &(style, name)) in STYLES.iter().enumerate() {
        let chosen = at == stamp.style;
        let shown = seconds.map_or_else(String::new, |seconds| {
            backcord_core::clock::timestamp(seconds, style)
        });
        let line = row![
            text(tr(name))
                .size(14)
                .color(if chosen { theme.text } else { theme.secondary })
                .width(Length::Fill),
            text(shown)
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        body.push(
            button(line)
                .padding([6, 10])
                .width(Length::Fill)
                .on_press(send(Event::Style(at)))
                .style(crate::controls::lit_style(
                    chosen.then(|| theme.wash(0.12)),
                    theme.wash(0.08),
                    6.0,
                ))
                .by_keys_as(
                    tr(name),
                    crate::widgets::press::Role::Option { chosen },
                    theme.text,
                    true,
                ),
        );
    }
    match seconds {
        Some(seconds) => body.push(form::note(
            theme,
            backcord_core::quick_tools::tag(seconds, STYLES[stamp.style].0),
        )),
        None => body
            .push(form::error(theme, tr("Enter a date as YYYY-MM-DD and a time as HH:MM.")).into()),
    }
    body.push(buttons([
        action(theme, tr("Cancel"), Kind::Plain, Some(close.clone())).into(),
        action(
            theme,
            tr("Insert"),
            Kind::Primary,
            seconds.map(|_| send(Event::Insert)),
        )
        .into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, close))
}
