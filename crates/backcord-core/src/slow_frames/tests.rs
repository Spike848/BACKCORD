use super::*;

fn date(day: &str) -> NaiveDate {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").expect("a day")
}

fn noted(days: &[&str]) -> Notes {
    let mut notes = Notes::default();
    for day in days {
        let day = notes.day(day, "1.0");
        day.frames = 100;
        day.late = 1;
        day.held_up(Cause::Part("Drawing"), 40);
    }
    notes
}

fn kept_days(notes: &Notes) -> Vec<&str> {
    notes.days.iter().map(|day| day.day.as_str()).collect()
}

#[test]
fn the_eighth_day_drops_the_first_and_a_clock_set_back_loses_nothing_more() {
    let days = [
        "2026-12-23",
        "2026-12-24",
        "2026-12-25",
        "2026-12-26",
        "2026-12-27",
        "2026-12-28",
        "2026-12-29",
    ];
    let mut notes = noted(&days);
    notes.cut(date("2026-12-29"));
    assert_eq!(kept_days(&notes), days);
    notes.day("2026-12-30", "1.0").late = 1;
    notes.cut(date("2026-12-30"));
    assert_eq!(kept_days(&notes)[0], "2026-12-24");
    assert_eq!(notes.days.len(), 7);
    // A day back, as a trip west has it, keeps all of them.
    notes.cut(date("2026-12-29"));
    assert_eq!(notes.days.len(), 7);
    // Days a wrong clock wrote go once it's right.
    let mut wrong = noted(&["2026-12-28", "2031-01-01"]);
    wrong.cut(date("2026-12-29"));
    assert_eq!(kept_days(&wrong), ["2026-12-28"]);
}

#[test]
fn a_days_causes_past_the_dearest_are_others() {
    const KINDS: [&str; 25] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y",
    ];
    let mut day = Day::default();
    for (at, kind) in KINDS.into_iter().enumerate() {
        day.held_up(Cause::Message(kind), 100 + at as u64);
    }
    let before = sum(std::slice::from_ref(&day));
    day.cut();
    assert_eq!(day.causes.len(), MOST_CAUSES);
    assert_eq!(day.causes[OTHERS].times, 6);
    assert_eq!(day.causes[OTHERS].worst, 105);
    let total = |day: &Day| day.causes.values().map(|cost| cost.total).sum::<u64>();
    assert_eq!(total(&day), total(&before), "none is lost");
    // Cut again with others there, they add up.
    day.held_up(Cause::Message("Z"), 1);
    day.cut();
    assert_eq!(day.causes.len(), MOST_CAUSES);
    assert_eq!(total(&day), total(&before) + 1);
}

#[test]
fn a_damaged_file_reads_as_nothing_and_an_edited_one_as_plain_words() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join(FILE);
    assert_eq!(Notes::read(folder.path()), Notes::default(), "none yet");
    for damaged in ["", "{", "[1]", "{\"days\": 3}"] {
        fs::write(&file, damaged).expect("written");
        assert_eq!(Notes::read(folder.path()), Notes::default(), "{damaged}");
    }
    let long = "x".repeat(500);
    let edited = serde_json::json!({
        "days": [{"day": "2026-12-29", "build": "1\n2", "causes": {long: {"times": 1}}}]
    });
    fs::write(&file, edited.to_string()).expect("written");
    let read = Notes::read(folder.path());
    assert_eq!(read.days[0].build, "12");
    assert!(read.days[0].causes.keys().all(|name| name.len() == LONGEST));
}

/// All of it through the one keeper the process has, in one test.
#[test]
fn it_notes_only_while_on_and_keeps_what_the_file_had() {
    let ms = Duration::from_millis;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join(FILE);
    let cause = Cause::Part("A test's own");
    set_on(true);
    assert!(!on(), "nothing to keep it");
    start(folder.path(), "1.0".into(), || "A card".into());
    frame(Some((ms(50), cause)), 60);
    save();
    assert!(!file.exists(), "off, it notes nothing and leaves no file");

    // An earlier run's.
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let mut before = Notes::default();
    before.day(&today, "1.0").held_up(cause, 70);
    before.day(&today, "0.9").late = 3;
    let bytes = serde_json::to_vec(&before).expect("made");
    fs::write(&file, bytes).expect("written");

    set_on(true);
    assert!(on());
    frame(None, 60);
    frame(Some((ms(20), cause)), 60);
    frame(Some((ms(50), cause)), 60);
    let days = kept(folder.path());
    let of = |days: &[Day], build: &str| {
        let found = days.iter().find(|day| day.build == build);
        found.cloned().unwrap_or_default()
    };
    let now = of(&days, "1.0");
    assert_eq!((now.frames, now.late, now.rate), (3, 2, 60));
    assert_eq!(now.card, "A card");
    let cost = now.causes["A test's own"];
    assert_eq!(
        (cost.times, cost.total, cost.worst),
        (2, 120, 70),
        "with the earlier run's, and without one too short to see"
    );
    assert_eq!(of(&days, "0.9").late, 3);
    assert_eq!(
        kept(folder.path()),
        days,
        "read again, nothing counts twice"
    );

    // The frame after a time it was stuck is late, for a cause told already.
    stuck(300, Cause::Message("Timeline"));
    frame(Some((ms(300), cause)), 60);
    let now = of(&kept(folder.path()), "1.0");
    assert_eq!(now.late, 3);
    assert_eq!(now.causes["A test's own"].times, 2);
    assert!(now.causes.contains_key("A message: Timeline"));

    let facts = crate::problem_report::Facts::default();
    let report = crate::problem_report::make(folder.path(), &facts);
    assert!(report.contains("Slow frames of the last seven days\n6 late of"));
    assert!(report.contains("  A message: Timeline: 1 times, 300 ms in all"));

    set_on(false);
    let report = crate::problem_report::make(folder.path(), &facts);
    assert!(!report.contains("Slow frames"), "only while on");
    frame(Some((ms(50), cause)), 60);
    assert_eq!(of(&kept(folder.path()), "1.0").late, 3, "it stays, no more");
    assert!(clear(folder.path()));
    assert!(!file.exists());
    assert!(kept(folder.path()).is_empty());
    assert!(clear(folder.path()), "nothing to delete is no failure");
}
