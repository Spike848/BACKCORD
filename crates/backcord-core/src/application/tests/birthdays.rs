//! Birthdays: written from a person's menu, kept beside the bookmarks'
//! shelf, and reminded of once.

use chrono::NaiveDate;

use super::*;
use crate::people_plus::LocalLook;

fn day(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("a day")
}

/// `discord_server` with two friends, Ann and Bob.
fn with_friends() -> Application {
    let mut app = discord_server();
    app.state.friends = [("2", "Ann"), ("3", "Bob")]
        .map(|(id, name)| chat::Friend {
            id: id.into(),
            name: name.into(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: Default::default(),
            since: None,
        })
        .into();
    app
}

fn ask(app: &mut Application, user: &str) {
    app.dispatch(Action::AskPerson {
        user: user.into(),
        ask: PersonAsk::LocalLook(LocalLook::Birthday),
        location: "ContextMenu",
    });
}

/// Says that `user`'s reminder, `lead` days before, was shown on `day`.
fn tell(app: &mut Application, day: NaiveDate, user: &str, lead: u8) {
    app.dispatch(Action::Shelf(ShelfInput::BirthdaysTold {
        day,
        of: vec![(user.into(), lead)],
    }));
}

/// Writes `written` in `user`'s dialog, which closes.
fn write(app: &mut Application, user: &str, written: &str) {
    ask(app, user);
    let effects = app.dispatch(Action::AnswerPerson(written.into()));
    assert!(effects.is_empty(), "Discord isn't told");
    assert!(app.state.person_dialog.is_none(), "{written}");
}

#[test]
fn a_birthday_is_written_changed_and_removed_from_its_dialog() {
    let mut app = with_friends();
    let known = |app: &Application| {
        let birthday = app.state.bookmarks.shelf.birthday("2");
        birthday.map(Birthday::written)
    };
    ask(&mut app, "2");
    let text = |app: &Application| {
        let dialog = app.state.person_dialog.as_ref().expect("the dialog");
        (dialog.text.clone(), dialog.error.is_some())
    };
    assert_eq!(text(&app), (Some(String::new()), false));
    // No day: it says so and stays open.
    app.dispatch(Action::AnswerPerson("31/02".into()));
    assert!(text(&app).1 && known(&app).is_none());
    app.dispatch(Action::AnswerPerson(" 4/5 ".into()));
    assert!(app.state.person_dialog.is_none());
    assert_eq!(known(&app).as_deref(), Some("04/05"));
    ask(&mut app, "2");
    assert_eq!(text(&app).0.as_deref(), Some("04/05"));
    app.dispatch(Action::AnswerPerson("05/05/1998".into()));
    assert_eq!(known(&app).as_deref(), Some("05/05/1998"));
    write(&mut app, "2", "");
    assert_eq!(known(&app), None);
}

/// An empty dialog, saved before the file was read, forgot the one kept.
#[test]
fn no_dialog_opens_until_the_birthdays_were_read() {
    let number = |effects: &[Effect]| match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::KeptShelf(number)))] => *number,
        _ => panic!("no read of the disk"),
    };
    let mut app = with_friends();
    app.dispatch(Action::Shelf(ShelfInput::Read { again: false }));
    let read = [app.ask_shelf()];
    ask(&mut app, "2");
    assert!(app.state.person_dialog.is_none() && app.state.notice.is_some());
    // Nor once it couldn't be; the window asks again then.
    app.apply(Event::KeptShelf {
        number: number(&read),
        kept: None,
    });
    assert!(app.state.bookmarks.shelf.failed());
    let read = [app.ask_shelf()];
    let mut kept = Shelf::default();
    kept.birthdays = vec![("2".into(), Birthday::parse("04/05").expect("a day"))];
    app.apply(Event::KeptShelf {
        number: number(&read),
        kept: Some(kept),
    });
    assert!(!app.state.bookmarks.shelf.failed());
    ask(&mut app, "2");
    let dialog = app.state.person_dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.text.as_deref(), Some("04/05"));
}

#[test]
fn reminders_come_once_on_the_day_and_before_it_if_asked() {
    let mut app = with_friends();
    write(&mut app, "2", "04/05/1998");
    write(&mut app, "3", "10/05");
    let next = |app: &Application, today| app.state.bookmarks.shelf.next_birthday_reminder(today);
    let due = |app: &Application, today| -> Vec<(String, u8, Option<i32>)> {
        let due = app.state.bookmarks.shelf.birthdays_due(today);
        due.into_iter()
            .map(|one| (one.user, one.days, one.turns))
            .collect()
    };
    assert_eq!(next(&app, day(2028, 5, 1)), Some(day(2028, 5, 4)));
    assert!(due(&app, day(2028, 5, 3)).is_empty());
    assert_eq!(due(&app, day(2028, 5, 4)), [("2".to_owned(), 0, Some(30))]);
    // A week before too: Bob's comes on the 3rd.
    app.dispatch(Action::Shelf(ShelfInput::BirthdayAhead {
        days: 7,
        on: true,
    }));
    assert_eq!(next(&app, day(2028, 5, 1)), Some(day(2028, 5, 3)));
    assert_eq!(due(&app, day(2028, 5, 3)), [("3".to_owned(), 7, None)]);
    // Told once: the next is another day's.
    tell(&mut app, day(2028, 5, 3), "3", 7);
    assert!(due(&app, day(2028, 5, 3)).is_empty());
    assert_eq!(next(&app, day(2028, 5, 3)), Some(day(2028, 5, 4)));
    // One written after that day's were shown is told too, alone.
    write(&mut app, "2", "03/05");
    assert_eq!(next(&app, day(2028, 5, 3)), Some(day(2028, 5, 3)));
    assert_eq!(due(&app, day(2028, 5, 3)), [("2".to_owned(), 0, None)]);
    tell(&mut app, day(2028, 5, 3), "2", 0);
    assert!(due(&app, day(2028, 5, 3)).is_empty());
    // The clock set back a day repeats none.
    assert!(due(&app, day(2028, 5, 2)).is_empty());
    write(&mut app, "2", "04/05/1998");
    // A clock that was years ahead doesn't silence the ones to come.
    tell(&mut app, day(2031, 1, 1), "2", 0);
    assert_eq!(next(&app, day(2028, 5, 4)), Some(day(2028, 5, 4)));
    app.dispatch(Action::Shelf(ShelfInput::BirthdayAhead {
        days: 7,
        on: false,
    }));
    assert!(due(&app, day(2028, 5, 3)).is_empty());
}

#[test]
fn the_birthdays_are_kept_in_their_own_file() {
    let mut app = with_friends();
    write(&mut app, "3", "29/02");
    write(&mut app, "2", "04/05/1998");
    app.dispatch(Action::Shelf(ShelfInput::BirthdayAhead {
        days: 1,
        on: true,
    }));
    tell(&mut app, day(2028, 5, 3), "2", 1);
    let kept = app.state.bookmarks.shelf.clone().kept_birthdays();
    assert_eq!(kept.birthdays[0], ("3".to_owned(), "29/02".to_owned()));
    assert_eq!(kept.told.as_deref(), Some("2028-05-03"));
    assert_eq!(kept.told_of, [("2".to_owned(), 1)]);
    let back = Shelf::default().with_birthdays(kept.clone());
    assert!(back.birthday_ahead(1) && !back.birthday_ahead(7));
    assert_eq!(back.kept_birthdays(), kept);
    // The soonest first, whichever was written first.
    let shelf = &app.state.bookmarks.shelf;
    let coming = shelf.coming_birthdays(day(2028, 3, 1));
    let users: Vec<&str> = coming.iter().map(|(user, ..)| *user).collect();
    assert_eq!(users, ["2", "3"]);
}
