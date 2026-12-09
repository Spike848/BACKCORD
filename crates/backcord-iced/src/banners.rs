//! The lines across the top of the conversation: the preview's note that
//! its data is sample data, and what the core says needs saying
//! (`AppState::notice`), until dismissed.

use backcord_core::application::{Action, FULL_VOICE_NOTICE, SpotWait};
use iced::{
    Alignment, Element, Length,
    widget::{container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    fonts::MEDIUM,
    pictures::Icon,
    style::fill,
};

pub fn dismiss_notice(app: &mut App) -> iced::Task<Message> {
    app.client.dispatch(Action::DismissNotice);
    app.sync()
}

/// The preview's note, that the GPU failed to start, Matrix's verification
/// and the core's notice, stacked over the conversation or the call.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> impl Iterator<Item = Element<'a, Message>> {
    [
        preview_banner(ctx),
        gpu_banner(ctx),
        crash_banner(ctx),
        crate::signin::verify_banner(ctx),
        update_banner(ctx),
        view_as_banner(ctx),
        notice_banner(ctx),
        spot_banner(ctx),
        crate::sysplus_safe::banner(ctx),
    ]
    .into_iter()
    .flatten()
}

/// How tall the lines `view` shows are together, about: the preview's
/// note is a line of 14 px text, the others a line of 15 px beside their
/// button. The call's stage leaves them room.
pub fn height(ctx: crate::ctx::Ctx<'_>) -> f32 {
    let preview = if ctx.state.preview { 34.0 } else { 0.0 };
    let others = [
        gpu_banner(ctx).is_some(),
        crash_banner(ctx).is_some(),
        crate::signin::verify_banner(ctx).is_some(),
        update_banner(ctx).is_some(),
        view_as_banner(ctx).is_some(),
        notice_banner(ctx).is_some(),
        spot_banner(ctx).is_some(),
        crate::sysplus_safe::shows_banner(ctx),
    ]
    .into_iter()
    .filter(|shown| *shown)
    .count();
    preview + others as f32 * 42.0
}

/// That the GPU failed to start, so BACKCORD draws on the CPU, until
/// dismissed.
pub fn gpu_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.gpu_notice.then(|| {
        banner(
            ctx,
            backcord_iced_kit::i18n::tr(crate::graphics::NOTICE),
            Message::Shell(crate::shell::Event::DismissGpuNotice),
        )
    })
}

/// What the banner that BACKCORD closed unexpectedly says.
pub const CRASHED: &str = "BACKCORD closed unexpectedly last time.";

/// That BACKCORD closed unexpectedly last time, as a crash report in the
/// data folder says (`main`'s `crash`), until dismissed: Open folder shows
/// the report, Copy report copies it, to send to whoever can fix it.
/// Nothing is sent anywhere.
pub fn crash_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.crash_report?;
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let act = |act| Some(Message::Shell(crate::shell::Event::CrashReport(act)));
    Some(
        container(
            row![
                ctx.look.glyph(Icon::TriangleAlert, 18, theme.accent),
                text(backcord_iced_kit::i18n::tr(CRASHED))
                    .size(16)
                    .color(theme.text)
                    .width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Open folder"),
                    Kind::Plain,
                    act(crate::shell::CrashReport::OpenFolder),
                )
                .small(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Copy report"),
                    Kind::Primary,
                    act(crate::shell::CrashReport::Copy),
                )
                .small(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Dismiss"),
                    Kind::Ghost,
                    act(crate::shell::CrashReport::Dismiss),
                )
                .small(),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            top: 6.0,
            bottom: 6.0,
            left: 16.0,
            right: 8.0,
        })
        .width(Length::Fill)
        .style(move |_| fill(raised))
        .into(),
    )
}

/// The crash banner's buttons: the report's folder opened, the report
/// copied (as it is, read now), or the banner gone.
pub fn crash_report(app: &mut App, act: crate::shell::CrashReport) -> iced::Task<Message> {
    let Some(path) = app.shell.crash_report.clone() else {
        return iced::Task::none();
    };
    match act {
        crate::shell::CrashReport::OpenFolder => {
            if let Some(folder) = path.parent() {
                crate::browser::open_folder(folder);
            }
            iced::Task::none()
        }
        crate::shell::CrashReport::Copy => match std::fs::read_to_string(&path) {
            Ok(report) => iced::clipboard::write(report),
            Err(error) => {
                tracing::warn!(%error, "could not read the crash report to copy it");
                iced::Task::none()
            }
        },
        crate::shell::CrashReport::Dismiss => {
            app.shell.crash_report = None;
            iced::Task::none()
        }
    }
}

/// A newer BACKCORD is out: Update opens About, where it installs, until
/// dismissed for that release.
pub fn update_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = crate::updates::shown(ctx.layout)?;
    if shown.status != crate::desktop::UpdateStatus::Available
        || ctx.layout.prefs.dismissed_update.as_deref() == Some(shown.latest.as_str())
    {
        return None;
    }
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let words = backcord_iced_kit::i18n::t(format!(
        "BACKCORD {} is available. Update to get the newest fixes.",
        shown.latest
    ));
    Some(
        container(
            row![
                ctx.look.glyph(Icon::Download, 18, theme.accent),
                text(words).size(16).color(theme.text).width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Update"),
                    Kind::Primary,
                    Some(Message::Settings(crate::settings::Event::Open(
                        crate::settings::Section::About
                    ))),
                )
                .small(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Dismiss"),
                    Kind::Ghost,
                    Some(Message::Updates(crate::updates::Event::Dismiss)),
                )
                .small(),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            top: 6.0,
            bottom: 6.0,
            left: 16.0,
            right: 8.0,
        })
        .width(Length::Fill)
        .style(move |_| fill(raised))
        .into(),
    )
}

/// While a Discord server is viewed as some of its roles
/// (`AppState::view_as`), as Discord's client says so, with Back to Roles
/// Settings, which stops it.
pub fn view_as_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let view = ctx.state.view_as.as_ref()?;
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let words = match view.roles.len() {
        0 => backcord_iced_kit::i18n::tr("You are viewing this server as @everyone.").to_owned(),
        1 => backcord_iced_kit::i18n::tr("You are viewing this server as 1 role.").to_owned(),
        roles => {
            backcord_iced_kit::i18n::t(format!("You are viewing this server as {roles} roles."))
        }
    };
    Some(
        container(
            row![
                ctx.look.glyph(Icon::Eye, 18, theme.accent),
                text(words).size(16).color(theme.text).width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Back to Roles Settings"),
                    Kind::Primary,
                    Some(Message::StopViewingAs),
                )
                .small(),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            top: 6.0,
            bottom: 6.0,
            left: 16.0,
            right: 8.0,
        })
        .width(Length::Fill)
        .style(move |_| fill(raised))
        .into(),
    )
}

/// The core's notice, while there's one. A join refused for a full voice
/// channel offers to wait for a spot in it instead.
pub fn notice_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let notice = ctx.state.notice.as_deref()?;
    let state = ctx.state;
    let full = state.full_voice.as_ref().filter(|room| {
        notice == FULL_VOICE_NOTICE && state.spot_wait.is_none() && state.voice_full(room)
    });
    let Some(room) = full else {
        return Some(banner(ctx, notice, Message::DismissNotice));
    };
    let theme = ctx.look.theme;
    let wait = action(
        theme,
        backcord_iced_kit::i18n::tr("Wait for a spot"),
        Kind::Primary,
        Some(Message::WaitForSpot(Some(SpotWait {
            room: room.clone(),
            join: true,
        }))),
    )
    .small();
    Some(line(
        ctx,
        Icon::TriangleAlert,
        backcord_iced_kit::i18n::t(notice),
        [wait.into(), dismiss(ctx, Message::DismissNotice)],
    ))
}

/// While a full voice channel is waited on for a spot, which one, with
/// Stop waiting.
pub fn spot_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let wait = ctx.state.spot_wait.as_ref()?;
    let room = ctx.state.rooms.iter().find(|room| room.id == wait.room)?;
    let words = if wait.join {
        backcord_iced_kit::i18n::t(format!(
            "Waiting for a spot in {}: you'll join as soon as there is room.",
            room.name
        ))
    } else {
        backcord_iced_kit::i18n::t(format!(
            "Waiting for a spot in {}: you'll be told when one frees up.",
            room.name
        ))
    };
    let stop = action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Stop waiting"),
        Kind::Ghost,
        Some(Message::WaitForSpot(None)),
    )
    .small();
    Some(line(ctx, Icon::Clock, words, [stop.into()]))
}

/// A line with its icon, its words and its buttons.
fn line<'a, const N: usize>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    words: String,
    buttons: [Element<'a, Message>; N],
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let raised = theme.raised;
    container(
        row![
            ctx.look.glyph(icon, 18, theme.accent),
            text(words).size(16).color(theme.text).width(Length::Fill),
        ]
        .extend(buttons)
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(iced::Padding {
        top: 6.0,
        bottom: 6.0,
        left: 16.0,
        right: 8.0,
    })
    .width(Length::Fill)
    .style(move |_| fill(raised))
    .into()
}

/// A line's Dismiss button.
fn dismiss<'a>(ctx: crate::ctx::Ctx<'a>, dismissed: Message) -> Element<'a, Message> {
    action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Dismiss"),
        Kind::Ghost,
        Some(dismissed),
    )
    .small()
    .into()
}

/// The preview's note, which stays.
pub fn preview_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    if !ctx.state.preview {
        return None;
    }
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let note = container(
        row![
            ctx.look.glyph(Icon::TriangleAlert, 16, theme.accent),
            text(backcord_iced_kit::i18n::tr(
                "Local preview: sample data. Nothing leaves this computer."
            ))
            .size(14)
            .font(MEDIUM)
            .color(theme.secondary)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([7, 16])
    .width(Length::Fill)
    .style(move |_| fill(raised))
    .into();
    Some(note)
}

/// A notice with its Dismiss button (`dismissed`).
pub fn banner<'a>(
    ctx: crate::ctx::Ctx<'a>,
    words: &'a str,
    dismissed: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let raised = theme.raised;
    container(
        row![
            ctx.look.glyph(Icon::TriangleAlert, 18, theme.accent),
            text(backcord_iced_kit::i18n::t(words))
                .size(16)
                .color(theme.text)
                .width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Dismiss"),
                Kind::Ghost,
                Some(dismissed)
            )
            .small(),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(iced::Padding {
        top: 6.0,
        bottom: 6.0,
        left: 16.0,
        right: 8.0,
    })
    .width(Length::Fill)
    .style(move |_| fill(raised))
    .into()
}
