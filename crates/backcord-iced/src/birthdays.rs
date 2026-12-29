//! Birthdays: the ones this account wrote of people (`application::Shelf`,
//! kept on this computer, encrypted), as the window shows them: a line on
//! the person's profile, the list in the plug-in's settings, and the
//! reminder that comes once, from nine in the morning of its day. Between
//! reminders nothing runs but one timer, set to the next, which wakes no
//! more than itself once an hour, as a computer that slept is late.

use std::time::Duration;

use backcord_core::{
    application::{Action, BIRTHDAY_AHEAD, Birthday, DueBirthday, ShelfInput, noon_of_day},
    calendar, clock,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use chrono::{NaiveDate, NaiveDateTime};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    futures::{SinkExt as _, Stream},
    widget::{column, row},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    ctx::Ctx,
    elide::elide,
    form,
    settings::people_plus::Switch,
};

/// The hour reminders come from.
const HOUR: u32 = 9;
/// The longest the timer sleeps at once.
const AT_MOST: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug)]
pub enum Event {
    /// Nine o'clock came on a day with a reminder.
    Due,
    /// Forget someone's, by their Discord id.
    Remove(String),
    /// Remind so many days before too, or no longer.
    Ahead(u8, bool),
}

fn message(event: Event) -> Message {
    Message::Friends(crate::friends::Event::Birthday(event))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let input = match event {
        Event::Due => return remind(app),
        Event::Remove(user) => ShelfInput::Birthday { user, day: None },
        Event::Ahead(days, on) => ShelfInput::BirthdayAhead { days, on },
    };
    app.client.dispatch(Action::Shelf(input));
    app.sync()
}

/// Whether a reminder can show now. What holds it back (App Lock, Do Not
/// Disturb, Focus Mode, Stream Proof, a shared screen) only puts it off.
fn reminds(app: &App) -> bool {
    let prefs = &app.layout.prefs;
    Switch::Birthdays.on(prefs)
        && !crate::chatwin::is_child()
        && !app.lock.locked
        && !prefs.focus_mode
        && !app.stream_proof_on()
        && !app.client.state().do_not_disturb()
        && !app.sharing_screen()
}

/// The timer to the next reminder; none while there's none to come.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    if !reminds(app) {
        return None;
    }
    let shelf = &app.client.state().bookmarks.shelf;
    let day = shelf.next_birthday_reminder(calendar::now().date())?;
    Some(Subscription::run_with(day, |day| waits(*day)).map(|()| message(Event::Due)))
}

/// Says so once nine o'clock of `day` has come, and again each hour while
/// the reminder is still to show (Quiet Hours hide it).
fn waits(day: NaiveDate) -> impl Stream<Item = ()> {
    iced::stream::channel(1, async move |mut out| {
        loop {
            let left = left_until(day, calendar::now());
            if left.is_zero() && out.send(()).await.is_err() {
                return;
            }
            let sleep = if left.is_zero() {
                AT_MOST
            } else {
                left.min(AT_MOST)
            };
            tokio::time::sleep(sleep).await;
        }
    })
}

/// How long from `now` to nine o'clock of `day`; nothing once it's past.
fn left_until(day: NaiveDate, now: NaiveDateTime) -> Duration {
    day.and_hms_opt(HOUR, 0, 0)
        .and_then(|at| (at - now).to_std().ok())
        .unwrap_or_default()
}

/// Shows today's reminders, once.
fn remind(app: &mut App) -> Task<Message> {
    let now = calendar::now();
    let hidden = crate::settings::quiet_now(&app.layout.prefs).1;
    if hidden || !reminds(app) || !left_until(now.date(), now).is_zero() {
        return Task::none();
    }
    let state = app.client.state();
    let due = state.bookmarks.shelf.birthdays_due(now.date());
    if due.is_empty() {
        return Task::none();
    }
    let alerts: Vec<_> = due
        .iter()
        .map(|one| {
            let room = state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(one.user.as_str()));
            backcord_core::chat::Alert {
                room: room.map(|room| room.id.clone()).unwrap_or_default(),
                title: "Birthday".into(),
                body: reminder(one, &name(state, &one.user)),
                picture: None,
                call: false,
                mention: false,
                relationship: false,
                friend: None,
                event: true,
                notice: None,
                english_body: false,
            }
        })
        .collect();
    let of = due.into_iter().map(|one| (one.user, one.days)).collect();
    for alert in alerts {
        app.client.notify(alert);
    }
    app.client
        .dispatch(Action::Shelf(ShelfInput::BirthdaysTold {
            day: now.date(),
            of,
        }));
    app.sync()
}

/// What a reminder says, in English: the notification translates it.
fn reminder(due: &DueBirthday, name: &str) -> String {
    let when = match due.days {
        0 => "today",
        1 => "tomorrow",
        _ => "in a week",
    };
    match due.turns {
        Some(age) => format!("{name} turns {age} {when}."),
        None => format!("{name}'s birthday is {when}."),
    }
}

/// Someone's name, as the friends list or their DM has it; their id when
/// neither knows them.
pub(crate) fn name(state: &backcord_core::application::AppState, user: &str) -> String {
    let friend = state.friends.iter().find(|friend| friend.id == user);
    friend
        .map(|friend| friend.name.clone())
        .or_else(|| {
            state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(user))
                .map(|room| room.name.clone())
        })
        .or_else(|| state.person(user).map(|member| member.name))
        .unwrap_or_else(|| user.to_owned())
}

/// When the next one is: today, or its date; and how old they turn then.
fn words(birthday: Birthday, next: NaiveDate, today: NaiveDate) -> String {
    let when = if next == today {
        tr("Today").to_owned()
    } else {
        t(clock::day(noon_of_day(next)))
    };
    match birthday.turns(next) {
        Some(age) => format!("{when} · {}", tf("turns {}", &[age.to_string()])),
        None => when,
    }
}

/// The next birthday of the person of a profile, while Birthdays is on and
/// this account wrote it.
pub fn on_profile(ctx: Ctx<'_>, user: &str) -> Option<String> {
    if !Switch::Birthdays.on(&ctx.layout.prefs) {
        return None;
    }
    let birthday = ctx.state.bookmarks.shelf.birthday(user)?;
    let today = calendar::now().date();
    Some(words(birthday, birthday.next(today)?, today))
}

/// The plug-in's settings: when to be reminded, and the birthdays kept,
/// the next first.
pub fn dialog<'a>(ctx: Ctx<'a>) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let shelf = &ctx.state.bookmarks.shelf;
    let (name_of_it, about) = Switch::Birthdays.card();
    let mut parts: Vec<Element<'a, Message>> = vec![
        form::heading(theme, tr("WHEN TO REMIND ME")),
        form::note(
            theme,
            tr("From 9:00 on the day, once. Do Not Disturb and Focus Mode put it off."),
        ),
    ];
    for days in BIRTHDAY_AHEAD {
        let on = shelf.birthday_ahead(days);
        let label = if days == 1 {
            tr("Also the day before")
        } else {
            tr("Also a week before")
        };
        parts.push(form::switch(label, on, Some(message(Event::Ahead(days, !on)))).view(ctx.look));
    }
    parts.push(form::heading(theme, tr("BIRTHDAYS")));
    let today = calendar::now().date();
    let coming = shelf.coming_birthdays(today);
    if coming.is_empty() {
        parts.push(form::note(
            theme,
            tr("None yet. Choose Birthday in a person's menu to write theirs."),
        ));
    }
    for (user, birthday, next) in coming {
        parts.push(
            row![
                column![
                    elide(name(ctx.state, user)).size(16).color(theme.text),
                    elide(words(birthday, next, today))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                controls::action(
                    theme,
                    tr("Remove"),
                    Kind::Danger,
                    Some(message(Event::Remove(user.to_owned()))),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    (tr(name_of_it), tr(about), parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_is_set_to_nine_of_its_day() {
        let day = NaiveDate::from_ymd_opt(2027, 5, 4).expect("a day");
        let at = |day: NaiveDate, hour| day.and_hms_opt(hour, 0, 0).expect("an hour");
        let hours = |hours: u64| Duration::from_secs(hours * 3600);
        assert_eq!(left_until(day, at(day, 7)), hours(2));
        assert_eq!(left_until(day, at(day, 9)), Duration::ZERO);
        assert_eq!(left_until(day, at(day, 21)), Duration::ZERO);
        let before = day.pred_opt().expect("the day before");
        assert_eq!(left_until(day, at(before, 9)), hours(24));
    }

    #[test]
    fn a_reminder_says_whose_when_and_how_old_in_both_languages() {
        let due = |days, turns| DueBirthday {
            user: "2".into(),
            days,
            turns,
        };
        assert_eq!(reminder(&due(0, None), "Ann"), "Ann's birthday is today.");
        assert_eq!(
            reminder(&due(7, Some(30)), "Ann"),
            "Ann turns 30 in a week."
        );
        let _italian = backcord_iced_kit::i18n::italian_here();
        for days in [0, 1, 7] {
            for turns in [None, Some(30)] {
                let said = reminder(&due(days, turns), "Ann");
                let italian = t(said.as_str());
                assert!(italian.contains("Ann") && italian != said, "{italian}");
            }
        }
    }
}
