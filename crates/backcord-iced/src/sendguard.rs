//! Secret Guard, Undo Send and Confirm Mass Mentions, in Plugins › Writing
//! and sending. Each starts off (`settings/pages/sendguard_settings.rs`).
//!
//! What Enter sends passes them in this order. Secret Guard looks in the
//! text for what seems a secret and asks over the window, or doesn't send
//! it. Confirm Mass Mentions asks before @everyone and @here. Undo Send
//! then holds the message a few seconds, out of the composer, under a bar
//! over the composer with Undo and Send Now. The thread's composer and an
//! edit pass the questions; only the channel's composer holds.
//!
//! See "Secret Guard", "Undo Send" and "Confirm Mass Mentions" in
//! docs/client/writing.md.

use std::time::{Duration, SystemTime};

use backcord_core::{
    application::{Action, MassMentions, SendguardAct},
    sendguard_secrets::{Found, scan},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Subscription, Task,
    widget::{Space, button, column, container, operation, row, text},
};

use crate::{
    app::{App, Message, NOBODY},
    controls::{self, Kind, action},
    ctx::Ctx,
    dialog::{CONFIRM_WIDTH, dialog},
    fonts::BOLD,
    pictures::Icon,
    settings::sendguard_settings as settings,
    style::{corners, rounded},
};

/// How often the bar counts down and what's due goes.
const BEAT: Duration = Duration::from_millis(200);
/// How long BACKCORD stays after Quit for what was held to leave.
const LEAVING: Duration = Duration::from_millis(1500);

/// The question over the window, and what Undo Send's messages wait with.
#[derive(Default)]
pub struct Sendguard {
    pub ask: Option<Ask>,
    /// Timed Messages' clock was lit when these were held: by held id, the
    /// time each is deleted after, armed as it goes.
    timed: Vec<(u64, u64)>,
    /// Send Anyway over a forward or a scheduled message: it goes on
    /// without being asked again.
    bypass: bool,
}

/// Where the text asked about is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The channel's composer.
    Draft,
    /// The thread's composer, beside the channel.
    Aside,
    /// A message of one's own, edited in its row.
    Edit,
    /// The message added to what's forwarded, as Forward To sends.
    Forward,
    /// Schedule Message's text, as it's scheduled.
    Schedule,
}

/// The questions a text was already asked, and sent anyway.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Passed {
    pub secrets: bool,
    pub mentions: bool,
    /// Double Send Guard's and Wrong Channel Guard's (`mp1.rs`).
    pub mp1: bool,
}

/// What a question is about.
pub enum What {
    /// What Secret Guard found; with `blocked`, it isn't a question.
    Secrets {
        found: Vec<Found>,
        blocked: bool,
    },
    Mentions(MassMentions),
    /// Double Send Guard's or Wrong Channel Guard's question (`mp1.rs`):
    /// its title and what it says.
    Mp1 {
        title: String,
        lines: Vec<String>,
    },
}

pub struct Ask {
    pub target: Target,
    passed: Passed,
    pub what: What,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The question's Send Anyway, and its Edit.
    Proceed,
    Back,
    /// Enter over the question: yes to mentioning, nothing to a secret.
    Enter,
    /// The bar's Undo and Send Now, by held id.
    Undo(u64),
    SendNow(u64),
    /// A beat while something is held.
    Tick,
    /// What was held as BACKCORD quit has had its time to leave.
    Leave,
}

/// Why text written outside the window, a reply from a notification or
/// an agent's message, isn't sent: Secret Guard found what seems a secret
/// in it, and no question can show over a notification. None when it may
/// go.
pub fn unasked_refusal(prefs: &crate::layout::Prefs, text: &str) -> Option<&'static str> {
    let (rules, _) = settings::secret_guard(prefs)?;
    (!scan(text, &rules).is_empty()).then_some(
        "Not sent: Secret Guard found what seems a secret in it. Send it from the conversation.",
    )
}

/// Asks about what `target` is about to send, if Secret Guard or Confirm
/// Mass Mentions has something to ask that wasn't `passed` already: the
/// question shows and nothing goes.
pub fn gate(app: &mut App, target: Target, passed: Passed) -> Option<Task<Message>> {
    let outside = matches!(target, Target::Forward | Target::Schedule);
    if outside && std::mem::take(&mut app.sendguard.bypass) {
        return None;
    }
    let prefs = &app.layout.prefs;
    let secrets = settings::secret_guard(prefs).filter(|_| !passed.secrets);
    // An edit notifies nobody; a forward's note and a scheduled message
    // are only looked in for secrets.
    let mentions = settings::confirm_mentions(prefs)
        .filter(|_| !passed.mentions && target != Target::Edit && !outside);
    if secrets.is_none() && mentions.is_none() {
        return None;
    }
    let state = app.client.state();
    let (room, written) = match target {
        Target::Draft => (state.selected.clone()?, state.draft().to_owned()),
        Target::Aside => (state.aside.as_ref()?.room.clone(), app.drafts.aside.text()),
        Target::Edit => {
            let edit = state.edit()?;
            let written = app.composer.edit.text();
            // Unchanged, it closes without being sent.
            if written.trim() == edit.original.trim() {
                return None;
            }
            (edit.room.clone(), written)
        }
        Target::Forward => (String::new(), app.forward.note(state).to_owned()),
        Target::Schedule => {
            let dialog = state.scheduled.dialog.as_ref()?;
            (dialog.room.clone(), dialog.text.clone())
        }
    };
    let found = secrets
        .map(|(rules, blocked)| (scan(&written, &rules), blocked))
        .filter(|(found, _)| !found.is_empty());
    let what = match found {
        Some((found, blocked)) => What::Secrets { found, blocked },
        None => {
            let asks = mentions?;
            let mut found = app.client.app.sendguard_mentions(&room, &written);
            if !asks.roles {
                found.roles.clear();
            }
            if asks.roles_over > 0 {
                found.roles.retain(|role| role.loaded > asks.roles_over);
            }
            if !asks.always && found.may_ping == Some(false) {
                found.everyone = false;
                found.here = false;
            }
            if !found.any() {
                return None;
            }
            What::Mentions(found)
        }
    };
    app.sendguard.ask = Some(Ask {
        target,
        passed,
        what,
    });
    Some(operation::focus(NOBODY))
}

/// Shows a question another guard asks (`mp1.rs`), as [`gate`] shows its own.
pub fn ask(app: &mut App, target: Target, passed: Passed, what: What) -> Task<Message> {
    app.sendguard.ask = Some(Ask {
        target,
        passed,
        what,
    });
    operation::focus(NOBODY)
}

/// Undo Send, on Enter in the channel's composer, or with `aside` the
/// thread's: none while it's off, when the caller sends as ever. On,
/// whether the message is held; what isn't a message to hold has gone as
/// ever. `timed` is Timed Messages' time, while its clock is lit.
pub fn hold(app: &mut App, timed: Option<u64>, aside: bool) -> Option<bool> {
    let wait = settings::undo_send(&app.layout.prefs)?;
    let before = app.client.app.sendguard_held().len();
    let until = SystemTime::now() + wait;
    app.client.dispatch(Action::Sendguard(if aside {
        SendguardAct::HoldAside(until)
    } else {
        SendguardAct::Hold(until)
    }));
    let held = app.client.app.sendguard_held();
    if held.len() <= before {
        return Some(false);
    }
    if let (Some(held), Some(after)) = (held.last(), timed) {
        app.sendguard.timed.push((held.id, after));
    }
    // Silent Message Toggle goes off with the message, as when it's sent.
    if app.client.state().silent_send && !app.layout.prefs.silent_toggle_stays.unwrap_or(false) {
        app.client.dispatch(Action::SilentSend(false));
    }
    Some(true)
}

/// Lets a held message go: now, or with Send Queue when its channel's
/// slowmode ends; without it, it waits the slowmode out, as Enter does.
fn release(app: &mut App, id: u64) {
    let Some(room) = app
        .client
        .app
        .sendguard_held()
        .iter()
        .find(|held| held.id == id)
        .map(|held| held.room.clone())
    else {
        return;
    };
    let slowmode = app
        .client
        .state()
        .rooms
        .iter()
        .find(|listed| listed.id == room)
        .map(|listed| listed.slowmode)
        .filter(|every| *every > 0);
    let cooling = slowmode.and_then(|_| app.composer.cooling(&room));
    if cooling.is_some() && !backcord_core::extras::send_queue() {
        return;
    }
    let timed = app.sendguard.timed.iter().find(|(held, _)| *held == id);
    if let Some((_, after)) = timed
        && let Some((_, channel)) = backcord_core::discord::parse_room(&room)
    {
        backcord_core::extras::arm_timed(channel, *after);
    }
    app.client
        .dispatch(Action::Sendguard(SendguardAct::Release {
            id,
            not_before: cooling.map(|left| SystemTime::now() + left),
        }));
    // Another message is on its way: this one goes on the next beat.
    if app
        .client
        .app
        .sendguard_held()
        .iter()
        .any(|held| held.id == id)
    {
        return;
    }
    app.sendguard.timed.retain(|(held, _)| *held != id);
    crate::status_plugins::sent(app);
    // The countdown is the channel's own composer's.
    if let Some(every) = slowmode
        && app.client.state().selected.as_deref() == Some(room.as_str())
        && app.client.state().sending.as_deref() == Some(room.as_str())
    {
        let until = std::time::Instant::now()
            + cooling.unwrap_or_default()
            + Duration::from_secs(every.into());
        app.composer
            .slow_until
            .retain(|(slowed, _)| *slowed != room);
        app.composer.slow_until.push((room, until));
    }
}

/// As BACKCORD quits, what Undo Send holds goes; whether anything did,
/// which then needs a moment to leave.
pub fn quit(app: &mut App) -> Option<Task<Message>> {
    if app.client.app.sendguard_held().is_empty() {
        return None;
    }
    app.client.dispatch(Action::Sendguard(SendguardAct::Flush));
    app.sendguard.timed.clear();
    Some(Task::perform(tokio::time::sleep(LEAVING), |()| {
        Message::Sendguard(Event::Leave)
    }))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Proceed => {
            let Some(ask) = app.sendguard.ask.take() else {
                return Task::none();
            };
            let mut passed = ask.passed;
            match ask.what {
                What::Secrets { blocked: true, .. } => return crate::composer::refocus(app),
                What::Secrets { .. } => passed.secrets = true,
                What::Mentions(_) => passed.mentions = true,
                What::Mp1 { .. } => passed.mp1 = true,
            }
            match ask.target {
                Target::Draft => crate::composer::send_gated(app, false, passed),
                Target::Aside => crate::thread::send_aside_gated(app, passed),
                Target::Edit => crate::edit::save_edit_gated(app, passed),
                Target::Forward => {
                    app.sendguard.bypass = true;
                    app.update(Message::Forward(crate::forward::Event::Send))
                }
                Target::Schedule => {
                    app.sendguard.bypass = true;
                    crate::composing::update(
                        app,
                        crate::composing::Event::Schedule(
                            backcord_core::application::ScheduleAction::Set,
                        ),
                    )
                }
            }
        }
        Event::Enter => match app.sendguard.ask.as_ref().map(|ask| &ask.what) {
            Some(What::Mentions(_)) => update(app, Event::Proceed),
            _ => Task::none(),
        },
        Event::Back => {
            let Some(ask) = app.sendguard.ask.take() else {
                return Task::none();
            };
            match ask.target {
                Target::Draft => crate::composer::refocus(app),
                Target::Aside => {
                    operation::focus(crate::thread::field_id(crate::composer::Writing::Aside))
                }
                Target::Edit => operation::focus(crate::composer::EDIT),
                // Their dialogs are still open under the question.
                Target::Forward | Target::Schedule => Task::none(),
            }
        }
        Event::Undo(id) => {
            let aside = app.client.state().aside.as_ref().is_some_and(|aside| {
                app.client
                    .app
                    .sendguard_held()
                    .iter()
                    .any(|held| held.id == id && held.room == aside.room)
            });
            app.client
                .dispatch(Action::Sendguard(SendguardAct::Undo(id)));
            app.sendguard.timed.retain(|(held, _)| *held != id);
            let focus = if aside {
                operation::focus(crate::thread::field_id(crate::composer::Writing::Aside))
            } else {
                crate::composer::refocus(app)
            };
            Task::batch([app.sync(), focus])
        }
        Event::SendNow(id) => {
            release(app, id);
            app.sync()
        }
        Event::Tick => {
            let now = SystemTime::now();
            let due: Vec<u64> = app
                .client
                .app
                .sendguard_held()
                .iter()
                .filter(|held| held.until <= now)
                .map(|held| held.id)
                .collect();
            if due.is_empty() {
                return Task::none();
            }
            for id in due {
                release(app, id);
            }
            app.sync()
        }
        Event::Leave => iced::exit(),
    }
}

/// The beat, while something is held.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    (!app.client.app.sendguard_held().is_empty())
        .then(|| iced::time::every(BEAT).map(|_| Message::Sendguard(Event::Tick)))
}

/// Undo Send's bar over a composer, the channel's or the thread's: a line
/// for each message held in `room`, with how long until it goes, Undo and
/// Send Now.
pub fn bar<'a>(ctx: Ctx<'a>, room: &str) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let now = SystemTime::now();
    let word = |label: &'a str, event: Event| -> Element<'a, Message> {
        button(text(label).size(14))
            .padding(0)
            .on_press(Message::Sendguard(event))
            .style(controls::ink_style(theme.link, theme.text))
            .into()
    };
    let mut lines = column![].spacing(4);
    let mut any = false;
    for held in ctx
        .app
        .sendguard_held()
        .iter()
        .filter(|held| held.room == room)
    {
        any = true;
        let left = held.until.duration_since(now).unwrap_or_default();
        let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        let words = if secs == 0 {
            tr("Sending…").to_owned()
        } else {
            t(format!("Sending in {secs}…"))
        };
        let mut what = row![
            text(held.text.as_str())
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(6);
        if held.files > 0 {
            what = what.push(ctx.look.glyph(Icon::File, 14, theme.muted));
        }
        lines = lines.push(
            row![
                ctx.look.glyph(Icon::Clock, 16, theme.muted),
                text(words).size(14).color(theme.text),
                container(what).width(Length::Fill).clip(true),
                word(tr("Undo"), Event::Undo(held.id)),
                word(tr("Send Now"), Event::SendNow(held.id)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    let ground = theme.sidebar;
    any.then(|| {
        container(lines)
            .padding(Padding::ZERO.left(14).right(14).top(6).bottom(6))
            .width(Length::Fill)
            .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
            .into()
    })
}

/// Whether the question shows.
pub fn is_open(app: &App) -> bool {
    app.sendguard.ask.is_some()
}

/// The question over the window: what was found, Edit and Send Anyway.
pub fn view<'a>(guard: &'a Sendguard, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let ask = guard.ask.as_ref()?;
    let theme = cx.look.theme;
    let say = Message::Sendguard;
    let mut blocks = false;
    let (title, lines): (&str, Vec<String>) = match &ask.what {
        What::Mp1 { title, lines } => (title.as_str(), lines.clone()),
        What::Secrets { found, blocked } => {
            blocks = *blocked;
            let title = match (blocked, ask.target) {
                (true, _) => tr("Not sent: it may contain a secret"),
                (false, Target::Edit) => tr("This edit may contain a secret"),
                (false, _) => tr("This message may contain a secret"),
            };
            let mut lines = vec![tr("Secret Guard found:").to_owned()];
            lines.extend(
                found
                    .iter()
                    .map(|found| format!("• {}: {}", tr(found.what), found.masked)),
            );
            if *blocked {
                lines.push(
                    tr("Secret Guard is set to block it: take the secret out, or change that in Plugins.")
                        .to_owned(),
                );
            }
            (title, lines)
        }
        What::Mentions(found) => {
            let mut names: Vec<String> = Vec::new();
            if found.everyone {
                names.push("@everyone".into());
            }
            if found.here {
                names.push("@here".into());
            }
            names.extend(found.roles.iter().map(|role| format!("@{}", role.name)));
            let names = names.join(", ");
            let mut lines = vec![t(format!("This message mentions {names}."))];
            if found.may_ping == Some(false) && (found.everyone || found.here) {
                lines.push(
                    tr("You may not mention everyone in this channel: it would notify nobody.")
                        .to_owned(),
                );
            } else if let Some(count) = found.notified() {
                lines.push(t(format!("About {count} people would be notified.")));
            } else if found.here && !found.everyone {
                lines.push(tr("Everyone online here would be notified.").to_owned());
            }
            // A role's holders among the members already loaded.
            for role in &found.roles {
                let (name, count) = (&role.name, role.loaded);
                lines.push(if role.partial && count == 0 {
                    t(format!(
                        "How many members @{name} has isn't known: the member list isn't loaded."
                    ))
                } else if role.partial {
                    t(format!(
                        "@{name} has at least {count} members: only part of the member list is loaded."
                    ))
                } else {
                    t(format!("@{name} has {count} members."))
                });
            }
            (tr("Mention everyone?"), lines)
        }
    };
    let mut body = column![text(title).size(20).font(BOLD).color(theme.text)]
        .spacing(12)
        .padding(20);
    for line in lines {
        body = body.push(text(line).size(16).color(theme.secondary));
    }
    let mut buttons = row![Space::new().width(Length::Fill)].spacing(8);
    if blocks {
        buttons = buttons.push(action(
            theme,
            tr("Back"),
            Kind::Primary,
            Some(say(Event::Back)),
        ));
    } else {
        buttons = buttons
            .push(action(
                theme,
                tr("Edit"),
                Kind::Ghost,
                Some(say(Event::Back)),
            ))
            .push(action(
                theme,
                tr("Send Anyway"),
                Kind::Danger,
                Some(say(Event::Proceed)),
            ));
    }
    Some(dialog(
        theme,
        body.push(buttons).into(),
        CONFIRM_WIDTH,
        say(Event::Back),
    ))
}
