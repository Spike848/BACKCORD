use super::*;

fn stretch(ms: u64, step: Step) -> Stretch {
    Stretch {
        ms,
        step,
        what: "Timeline",
    }
}

/// A look at the `work`th piece, still in hand after `ms`.
fn at_it(work: u64, ms: u64) -> Look {
    Look {
        works: work,
        hand: Some(Over {
            work,
            took: stretch(ms, Step::View),
        }),
        ..Look::default()
    }
}

/// A look after the `work`th piece, which took `ms`.
fn done(work: u64, ms: u64) -> Look {
    Look {
        works: work,
        over: Some(Over {
            work,
            took: stretch(ms, Step::View),
        }),
        ..Look::default()
    }
}

#[test]
fn two_seconds_without_an_answer_are_noted_and_less_isnt() {
    let mut eye = Eye::default();
    assert_eq!(eye.look(&at_it(1, 1_900)), None);
    assert_eq!(
        eye.look(&at_it(1, 2_000)),
        Some((stretch(2_000, Step::View), false)),
        "while it's stuck"
    );
    assert_eq!(
        eye.look(&at_it(1, 4_000)),
        Some((stretch(4_000, Step::View), false)),
        "the same, longer"
    );
    assert_eq!(
        eye.look(&done(1, 5_300)),
        Some((stretch(5_300, Step::View), true))
    );
    assert_eq!(eye.look(&at_it(2, 10)), None, "the next is another");
    assert_eq!(
        eye.look(&done(3, 2_500)),
        Some((stretch(2_500, Step::View), true)),
        "one that ended between two looks"
    );
}

#[test]
fn time_the_process_stood_still_isnt_the_windows() {
    let mut eye = Eye::default();
    let look = Look {
        overslept: 58_000,
        ..at_it(1, 59_000)
    };
    assert_eq!(eye.look(&look), None);
    assert_eq!(eye.look(&at_it(1, 59_900)), None, "remembered");
    assert_eq!(eye.look(&done(1, 59_950)), None);
    assert!(
        eye.look(&at_it(2, 2_000)).is_some(),
        "the next has its own time"
    );
}

#[test]
fn a_debugger_and_a_window_nobody_sees_are_spared() {
    let mut eye = Eye::default();
    let held = Look {
        debugged: true,
        ..at_it(1, 9_000)
    };
    assert_eq!(eye.look(&held), None);
    assert_eq!(eye.look(&done(1, 12_000)), None, "let go of meanwhile");

    let shown = |unseen, step| Look {
        unseen,
        over: Some(Over {
            work: 2,
            took: stretch(3_000, step),
        }),
        works: 2,
        ..Look::default()
    };
    assert_eq!(eye.look(&shown(true, Step::Present)), None);
    assert!(eye.look(&shown(true, Step::Message)).is_some());
    assert!(
        Eye::default().look(&shown(false, Step::Present)).is_some(),
        "in sight it counts"
    );
}

#[test]
fn it_rests_once_nothing_happened_since_the_last_look() {
    let mut eye = Eye::default();
    let work = at_it(4, 5);
    assert!(!eye.rests(&work));
    let _ = eye.look(&work);
    let still = Look {
        works: 4,
        ..Look::default()
    };
    assert!(eye.rests(&still));
    let more = Look {
        works: 9,
        ..Look::default()
    };
    assert!(!eye.rests(&more), "work came and went");
}

#[test]
fn the_step_that_took_longest_names_the_work() {
    let mut hand = Hand::new(100);
    hand.goes_on(110, Step::Message, "Timeline");
    hand.goes_on(2_400, Step::View, "");
    hand.goes_on(2_500, Step::Draw, "");
    assert_eq!(hand.over(2_600), stretch(2_500, Step::Message));
}

/// The real thread: it sleeps without a timer until work comes, and again
/// after it, and short work leaves no file.
#[test]
fn the_watcher_sleeps_while_the_window_rests() {
    let folder = tempfile::tempdir().expect("a folder");
    let rested = || {
        for _ in 0..500 {
            if RESTS.load(Ordering::SeqCst) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    };
    begins();
    assert_eq!(WORKS.load(Ordering::SeqCst), 0, "nothing without a watcher");
    assert!(install(folder.path(), "test".into()));
    assert!(rested(), "from the start");
    for _ in 0..3 {
        begins();
        assert!(!RESTS.load(Ordering::SeqCst), "woken");
        step(Step::View, "");
        step(Step::Window, "");
        assert_eq!(BEGAN.load(Ordering::SeqCst), 0, "one that opens has time");
        // As if all of it had taken long: its first view, layout and frame.
        for first in [Step::View, Step::Layout, Step::Draw, Step::Present] {
            step(first, "");
            assert_eq!(BEGAN.load(Ordering::SeqCst), 0, "{first:?} opens it too");
        }
        let mut hand = HAND.get().expect("work in hand");
        assert_eq!(hand.step, Step::Window);
        hand.began = hand.began.saturating_sub(LIMIT * 2);
        HAND.set(Some(hand));
        ends();
        assert!(lock(&OVER).is_none(), "not noted as it ends");
        assert!(rested(), "after the work");
        // The next piece counts again.
        begins();
        step(Step::Message, "Timeline");
        assert_ne!(BEGAN.load(Ordering::SeqCst), 0);
        ends();
        assert!(rested());
    }
    assert!(kept(folder.path()).is_empty());
}

#[test]
fn a_file_reads_back_and_only_the_newest_stay() {
    let folder = tempfile::tempdir().expect("a folder");
    let now = chrono::Local::now();
    let told = words("1.2.3", now, stretch(4_150, Step::Message), true);
    for day in 1..=7 {
        let name = format!("{PREFIX}2026010{day}-101112.txt");
        fs::write(folder.path().join(name), &told).expect("written");
    }
    fs::write(folder.path().join("crash-20260101-101112.txt"), "another's").expect("written");
    keep_newest(folder.path());
    let found = kept(folder.path());
    assert_eq!(found.len(), KEPT);
    assert!(folder.path().join("crash-20260101-101112.txt").exists());
    let newest = &found[0];
    assert!(newest.path.ends_with("hang-20260107-101112.txt"));
    assert_eq!(
        (newest.seconds().as_str(), newest.over, newest.step),
        ("4.1", true, Step::Message)
    );
    assert_eq!(newest.kind, "Timeline");
    assert!((now.timestamp() - newest.began - 4).abs() <= 1);
    assert!(newest.line().ends_with(": 4.1 s, A message (Timeline)"));
}

#[test]
fn a_file_someone_wrote_in_shows_no_more_than_a_word() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("hang-20260101-101112.txt");
    let told = words(
        "1.2.3",
        chrono::Local::now(),
        stretch(2_000, Step::View),
        false,
    );
    let told = told.replace("Kind: Timeline", "Kind: See you at 8, Mario");
    fs::write(&path, told).expect("written");
    let found = kept(folder.path());
    assert_eq!(found[0].kind, "See");
    assert!(!found[0].over);
    fs::write(&path, "nothing of the kind").expect("written");
    assert!(kept(folder.path()).is_empty());
}

#[test]
fn every_step_is_read_by_its_name() {
    for step in Step::ALL {
        assert_eq!(Step::named(step.name()), Some(step));
    }
}
