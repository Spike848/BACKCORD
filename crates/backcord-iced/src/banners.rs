//! The lines across the top of the conversation: the preview's note that
//! its data is sample data, and what the core says needs saying
//! (`AppState::notice`), until dismissed.

use backcord_core::application::{Action, FULL_VOICE_NOTICE, SpotWait};
use iced::{
    Alignment, Element, Length, Size,
    advanced::{graphics::text::Version, layout::Limits, widget::Tree},
    widget::{container, row, text},
};
use std::{
    borrow::Cow,
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    fonts::MEDIUM,
    pictures::Icon,
    style::fill,
};

pub fn dismiss_notice(app: &mut App) -> iced::Task<Message> {
    app.client.dispatch(Action::DismissNotice);
    app.sync()
}

/// The preview's note, that the GPU failed to start or the settings
/// didn't read, Matrix's verification
/// and the core's notice, stacked over the conversation or the call.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> impl Iterator<Item = Element<'a, Message>> {
    [
        preview_banner(ctx),
        network_banner(ctx),
        offline_banner(ctx),
        gpu_banner(ctx),
        settings_banner(ctx),
        crash_banner(ctx),
        went_back_banner(ctx),
        crate::signin::verify_banner(ctx),
        required_banner(ctx),
        update_banner(ctx),
        view_as_banner(ctx),
        notice_banner(ctx),
        paced_banner(ctx, ctx.state.paced_moves.as_ref()),
        paced_banner(ctx, ctx.state.paced.as_ref()),
        spot_banner(ctx),
        crate::sysplus_safe::banner(ctx),
    ]
    .into_iter()
    .flatten()
    .chain(bring_back_banners(ctx))
}

/// The room the call's stage leaves the preview's note, a line of 14 px
/// text, and each other line, one of 16 px beside its button; more for one
/// whose words wrap ([`height`]).
const NOTE: f32 = 34.0;
const LINE: f32 = 42.0;

/// What [`height`] was worked out for: what the lines say, how many they
/// are, their width, and the fonts loaded then.
type Laid = (u64, usize, f32, Version);

thread_local! {
    /// The words of the lines built since [`height`] began, and their
    /// buttons', hashed.
    static SAID: RefCell<DefaultHasher> = RefCell::new(DefaultHasher::new());
    /// The last height worked out: it's asked for many times for each view,
    /// and as the pointer moves, and the lines seldom change.
    static LAST: RefCell<Option<(Laid, f32)>> = const { RefCell::new(None) };
    /// Lays the lines out, and draws nothing.
    static MEASURES: iced::Renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(
        crate::fonts::REGULAR,
        iced::Pixels(16.0),
    ));
}

fn said(words: &str) {
    SAID.with_borrow_mut(|hasher| words.hash(hasher));
}

/// How tall the lines `view` shows are together, `width` wide: laid out
/// as the window lays them out, since their words wrap where it's narrow.
/// The call's stage leaves them room.
pub fn height(ctx: crate::ctx::Ctx<'_>, width: f32) -> f32 {
    SAID.set(DefaultHasher::new());
    let mut lines: Vec<Element<'_, Message>> = view(ctx).collect();
    if lines.is_empty() {
        return 0.0;
    }
    // Matrix's own line says the same in one language.
    said(backcord_iced_kit::i18n::tr("Dismiss"));
    let version = iced::advanced::graphics::text::font_system()
        .read()
        .expect("font system")
        .version();
    let hash = SAID.with_borrow(Hasher::finish);
    let laid: Laid = (hash, lines.len(), width, version);
    // Safe Mode's line is made elsewhere, and its words aren't heard here.
    let heard = !crate::sysplus_safe::shows_banner(ctx);
    if heard
        && let Some((last, height)) = LAST.with_borrow(|last| *last)
        && last == laid
    {
        return height;
    }
    let limits = Limits::new(Size::ZERO, Size::new(width.max(1.0), f32::INFINITY));
    let height = MEASURES.with(|renderer| {
        lines
            .iter_mut()
            .enumerate()
            .map(|(place, line)| {
                let mut tree = Tree::new(&*line);
                let node = line.as_widget_mut().layout(&mut tree, renderer, &limits);
                let least = if place == 0 && ctx.state.preview {
                    NOTE
                } else {
                    LINE
                };
                node.size().height.max(least)
            })
            .sum()
    });
    if heard {
        LAST.set(Some((laid, height)));
    }
    height
}

/// A line's button, its label heard by [`height`].
fn action<'a>(
    theme: &crate::theme::Theme,
    label: impl Into<Cow<'a, str>>,
    kind: Kind,
    message: Option<Message>,
) -> controls::Action<'a, Message> {
    let label = label.into();
    said(&label);
    controls::action(theme, label, kind, message)
}

/// That nothing connects, as the proxy or tunnel that is on can't be used,
/// with Retry and Connect directly; that a captcha waits to be let into the
/// browser, around it; or that this run was asked to connect without it
/// (`tunnel.rs`). It stays, on the sign-in screen too.
pub fn network_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    use crate::tunnel::Event;
    let button = |label: &'static str, kind, event| -> Element<'a, Message> {
        action(
            ctx.look.theme,
            backcord_iced_kit::i18n::tr(label),
            kind,
            Some(Message::Tunnel(event)),
        )
        .small()
        .into()
    };
    if crate::tunnel::asks() {
        return Some(line(
            ctx,
            Icon::TriangleAlert,
            backcord_iced_kit::i18n::tr(crate::tunnel::ASKS).to_owned(),
            vec![
                button("Cancel", Kind::Plain, Event::LeaveCaptcha),
                button("Open in browser", Kind::Primary, Event::ShowCaptcha),
            ],
        ));
    }
    if crate::tunnel::slow() {
        return Some(line(
            ctx,
            Icon::Clock,
            backcord_iced_kit::i18n::tr(crate::tunnel::OPENING).to_owned(),
            vec![button("Connect directly", Kind::Plain, Event::Direct)],
        ));
    }
    let (words, closed) = crate::tunnel::notice(&ctx.layout.prefs)?;
    let buttons = if crate::chatwin::is_child() {
        // The way on is the main window's.
        Vec::new()
    } else if closed {
        vec![
            button("Connect directly", Kind::Plain, Event::Direct),
            button("Retry", Kind::Primary, Event::Retry),
        ]
    } else {
        vec![button(
            crate::updates::restart_backcord(ctx.state),
            Kind::Plain,
            Event::Retry,
        )]
    };
    Some(line(ctx, Icon::TriangleAlert, words, buttons))
}

/// What the network itself keeps BACKCORD from Discord by, while it does:
/// none at all (airplane mode), one without the internet, or one with a
/// sign-in page of its own. Discord being out of reach otherwise is said by
/// the account's card alone.
pub fn offline(state: &backcord_core::application::AppState) -> Option<&str> {
    use backcord_core::discord::{NO_INTERNET, OFFLINE, SIGN_IN};
    if state.preview || state.online {
        return None;
    }
    state
        .account_status
        .as_deref()
        .filter(|words| [OFFLINE, NO_INTERNET, SIGN_IN].contains(words))
}

/// Where a network's sign-in page shows: the page Windows itself opens for
/// one, which such a network answers with its own.
const NETWORK_SIGN_IN: &str = "http://www.msftconnecttest.com/redirect";

/// [`offline`], with a way on: Reconnect now, and the network's own page
/// when it has one. It goes by itself once BACKCORD connects.
pub fn offline_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let words = offline(ctx.state)?;
    let theme = ctx.look.theme;
    let mut buttons: Vec<Element<'a, Message>> = Vec::with_capacity(2);
    let signs_in = words == backcord_core::discord::SIGN_IN;
    if signs_in {
        buttons.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Open sign-in page"),
                Kind::Primary,
                Some(Message::NetworkSignIn),
            )
            .small()
            .into(),
        );
    }
    buttons.push(
        action(
            theme,
            backcord_iced_kit::i18n::tr("Reconnect"),
            if signs_in { Kind::Plain } else { Kind::Primary },
            Some(Message::Account(crate::account::Event::Reconnect)),
        )
        .small()
        .into(),
    );
    Some(line(
        ctx,
        Icon::TriangleAlert,
        backcord_iced_kit::i18n::t(words),
        buttons,
    ))
}

/// Opens the network's sign-in page in the browser.
pub fn network_sign_in() {
    crate::browser::open(NETWORK_SIGN_IN);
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

/// That the settings didn't read, and which BACKCORD goes on with
/// (`layout::recover`), until dismissed.
pub fn settings_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.settings_notice.map(|recovered| {
        banner(
            ctx,
            recovered.words(),
            Message::Shell(crate::shell::Event::DismissSettingsNotice),
        )
    })
}

/// That a new version kept failing, so the one before is back
/// (`main`'s `update::trial`), until dismissed.
pub fn went_back_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.went_back.map(|words| {
        banner(
            ctx,
            words,
            Message::Shell(crate::shell::Event::DismissWentBack),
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
    let act = |act| Some(Message::Shell(crate::shell::Event::CrashReport(act)));
    Some(line(
        ctx,
        Icon::TriangleAlert,
        backcord_iced_kit::i18n::tr(CRASHED),
        [
            action(
                theme,
                backcord_iced_kit::i18n::tr("Open folder"),
                Kind::Plain,
                act(crate::shell::CrashReport::OpenFolder),
            )
            .small()
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Copy report"),
                Kind::Primary,
                act(crate::shell::CrashReport::Copy),
            )
            .small()
            .into(),
            dismiss(
                ctx,
                Message::Shell(crate::shell::Event::CrashReport(
                    crate::shell::CrashReport::Dismiss,
                )),
            ),
        ],
    ))
}

/// The crash banner's buttons: the report's folder opened, the report
/// copied (as it is, read now, off the window's thread as the disk may be
/// slow), or the banner gone.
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
        crate::shell::CrashReport::Copy => {
            let read = async move {
                tokio::task::spawn_blocking(move || std::fs::read_to_string(path))
                    .await
                    .unwrap_or_else(|error| Err(error.into()))
                    .map_err(|error| error.to_string())
            };
            iced::Task::perform(read, |report| report).then(|report| match report {
                Ok(report) => iced::clipboard::write(report),
                Err(error) => {
                    tracing::warn!(%error, "could not read the crash report to copy it");
                    iced::Task::done(Message::RiskyNotice(backcord_iced_kit::i18n::t(format!(
                        "Couldn't read the file: {error}"
                    ))))
                }
            })
        }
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
    let words = backcord_iced_kit::i18n::t(format!(
        "BACKCORD {} is available. Update to get the newest fixes.",
        shown.latest
    ));
    let update = action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Update"),
        Kind::Primary,
        Some(Message::Settings(crate::settings::Event::Open(
            crate::settings::Section::About,
        ))),
    )
    .small();
    Some(line(
        ctx,
        Icon::Download,
        words,
        [
            update.into(),
            dismiss(ctx, Message::Updates(crate::updates::Event::Dismiss)),
        ],
    ))
}

/// While a Discord server is viewed as some of its roles
/// (`AppState::view_as`), as Discord's client says so, with Back to Roles
/// Settings, which stops it.
pub fn view_as_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let view = ctx.state.view_as.as_ref()?;
    let words = match view.roles.len() {
        0 => backcord_iced_kit::i18n::tr("You are viewing this server as @everyone.").to_owned(),
        1 => backcord_iced_kit::i18n::tr("You are viewing this server as 1 role.").to_owned(),
        roles => {
            backcord_iced_kit::i18n::t(format!("You are viewing this server as {roles} roles."))
        }
    };
    let back = action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Back to Roles Settings"),
        Kind::Primary,
        Some(Message::StopViewingAs),
    )
    .small();
    Some(line(ctx, Icon::Eye, words, [back.into()]))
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

/// What Discord asks of the account before it may go on (READY's
/// `required_action`), as Discord's own "Verification Required" asks it:
/// add or verify the email address, add or verify a phone number, or agree
/// to the new terms; one it doesn't know opens Discord in the browser. It
/// stays until Discord says it's done (USER_REQUIRED_ACTION_UPDATE).
pub fn required_banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    use backcord_core::application::{REQUIRED_AGREEMENTS, REQUIRED_PASSWORD};
    let required = ctx.app.required_action()?;
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let email = required.contains("EMAIL");
    let phone = required.contains("PHONE");
    let again = |part: &str| required.contains(&format!("REVERIFIED_{part}"));
    let password = required == REQUIRED_PASSWORD;
    let words = match (email, phone) {
        _ if password => tr(
            "Discord needs you to change your password: it was found in a data breach elsewhere.",
        ),
        _ if required == REQUIRED_AGREEMENTS => tr(
            "Discord updated its Terms of Service and Privacy Policy. Accept them to keep using Discord.",
        ),
        (true, true) => tr(
            "Discord needs you to verify your email address or add a phone number before you can keep using Discord.",
        ),
        (true, false) if again("EMAIL") => tr(
            "Discord needs you to verify your email address again before you can keep using Discord.",
        ),
        (true, false) => tr(
            "Discord needs you to add and verify an email address before you can keep using Discord.",
        ),
        (false, true) if again("PHONE") => tr(
            "Discord needs you to verify your phone number again before you can keep using Discord.",
        ),
        (false, true) => {
            tr("Discord needs you to add a phone number before you can keep using Discord.")
        }
        (false, false) => {
            tr("Discord needs you to verify your account before you can keep using Discord.")
        }
    };
    let button = |label: &'static str, kind, step| -> Element<'a, Message> {
        action(theme, tr(label), kind, Some(Message::RequiredAction(step)))
            .small()
            .into()
    };
    let mut buttons = vec![];
    if required == REQUIRED_AGREEMENTS {
        buttons.push(
            action(
                theme,
                if ctx.state.accepting_agreements {
                    tr("Accepting...")
                } else {
                    tr("Accept")
                },
                Kind::Primary,
                (!ctx.state.accepting_agreements)
                    .then_some(Message::RequiredAction(Required::Agreements)),
            )
            .small()
            .into(),
        );
    }
    if email {
        buttons.push(if ctx.app.has_email() {
            button("Resend Verification Email", Kind::Primary, Required::Email)
        } else {
            button("Add Email", Kind::Primary, Required::Email)
        });
    }
    if phone {
        buttons.push(button(
            if again("PHONE") {
                "Verify Phone"
            } else {
                "Add Phone"
            },
            if email { Kind::Plain } else { Kind::Primary },
            Required::Phone,
        ));
    }
    if password {
        buttons.push(button("Change Password", Kind::Primary, Required::Password));
    } else if required != REQUIRED_AGREEMENTS {
        buttons.push(button("Open Discord", Kind::Plain, Required::Browser));
    }
    Some(line(ctx, Icon::TriangleAlert, words.to_owned(), buttons))
}

/// What a required action's banner does ([`required_banner`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Required {
    /// Verify the email again, or add one: its dialog in Account Info.
    Email,
    /// Add or verify a phone number: its dialog in Account Info.
    Phone,
    /// Agree to Discord's new terms.
    Agreements,
    /// Change the password Discord wants changed: its dialog in My Account.
    Password,
    /// Discord, in the browser, for an action BACKCORD can't take.
    Browser,
}

/// Does what a required action's banner asked.
pub fn required_action(app: &mut crate::app::App, required: Required) -> iced::Task<Message> {
    use backcord_core::application::{AccountDialog, SecurityInput};
    let dialog = match required {
        Required::Agreements => {
            app.client.dispatch(Action::AcceptDiscordAgreements);
            return app.sync();
        }
        Required::Browser => {
            crate::browser::open("https://discord.com/app");
            return iced::Task::none();
        }
        Required::Email if app.client.app.has_email() => AccountDialog::VerifyEmail,
        Required::Email => AccountDialog::Email,
        Required::Phone => AccountDialog::Phone,
        Required::Password => AccountDialog::Password,
    };
    let opened = app.open_settings(crate::settings::Section::Account);
    app.client
        .dispatch(Action::Security(SecurityInput::Edit(Some(dialog))));
    iced::Task::batch([opened, app.sync()])
}

/// About how long a job of `left` seconds still takes: by fives, then in
/// minutes, so it doesn't change at each step.
fn time_left(left: u64) -> String {
    use backcord_iced_kit::i18n::tf;
    if left <= 55 {
        let seconds = left.max(1).div_ceil(5) * 5;
        tf("About {} s left", &[seconds.to_string()])
    } else {
        tf("About {} min left", &[left.div_ceil(60).to_string()])
    }
}

/// While a bulk action on many picked goes, how far it is and about how
/// long the rest takes, with its own Stop: people's moves go beside the
/// others.
fn paced_banner<'a>(
    ctx: crate::ctx::Ctx<'a>,
    run: Option<&backcord_core::application::PacedRun>,
) -> Option<Element<'a, Message>> {
    use backcord_core::chat::PacedKind;
    let run = run?;
    let gone = run.done + run.failed;
    let counts = [gone.to_string(), run.total.to_string()];
    let words = backcord_iced_kit::i18n::tf(
        match run.kind {
            PacedKind::Delete => "Deleting messages: {} of {}…",
            PacedKind::Move => "Moving members: {} of {}…",
            PacedKind::Members => "Changing members: {} of {}…",
            PacedKind::Servers => "Changing servers: {} of {}…",
            PacedKind::Channels => "Changing channels: {} of {}…",
        },
        &counts,
    );
    let words = match run.left {
        Some(left) => format!("{words} {}", time_left(left)),
        None => words,
    };
    let stop = action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Stop"),
        Kind::Ghost,
        Some(Message::StopPaced(run.kind)),
    )
    .small();
    Some(line(ctx, Icon::Clock, words, [stop.into()]))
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

/// For each server whose people are to be brought back to a voice channel,
/// in how many minutes, or that the time passed without it (`crowd.rs`).
fn bring_back_banners<'a>(ctx: crate::ctx::Ctx<'a>) -> impl Iterator<Item = Element<'a, Message>> {
    use crate::crowd::Event;
    use backcord_iced_kit::i18n::{tf, tr};
    let now = backcord_core::clock::now_ms();
    ctx.state.bring_backs().map(move |back| {
        let words = if back.late {
            tf(
                "The time to bring people back to {} has passed.",
                std::slice::from_ref(&back.name),
            )
        } else {
            tf(
                "Back to {} in {} min",
                &[back.name.clone(), back.minutes(now).to_string()],
            )
        };
        let button = |label: &'static str, kind, event| -> Element<'a, Message> {
            action(ctx.look.theme, tr(label), kind, Some(Message::Crowd(event)))
                .small()
                .into()
        };
        let to = || back.to.clone();
        let buttons = [
            button("Bring back now", Kind::Primary, Event::BackNow(to())),
            button("+5 min", Kind::Plain, Event::BackLater(to())),
            button("Cancel", Kind::Ghost, Event::BackCancel(to())),
        ];
        line(ctx, Icon::Clock, words, buttons)
    })
}

/// A line with its icon, its words and its buttons.
fn line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    words: impl iced::widget::text::IntoFragment<'a>,
    buttons: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let words = words.into_fragment();
    said(&words);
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
    let icon = if backcord_core::application::all_went(words) {
        Icon::Check
    } else {
        Icon::TriangleAlert
    };
    line(
        ctx,
        icon,
        backcord_iced_kit::i18n::t(words),
        [dismiss(ctx, dismissed)],
    )
}
