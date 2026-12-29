//! What each thing that moves costs the processor, counted only while someone
//! looks (Settings' Performance): how many times it was painted, and how long
//! that took. Nobody looking costs a look at one flag each time, and the
//! count ends by itself, with no timer.

use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// Too short a count says nothing of a second.
const LEAST: Duration = Duration::from_secs(3);

/// One thing that moves, whoever draws it: a source file's path, for what
/// gives no name of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub who: &'static str,
    pub times: u32,
    pub took: Duration,
}

struct Count {
    since: Instant,
    until: Instant,
    costs: Vec<Cost>,
}

thread_local! {
    /// One for each thread, as the windows are drawn on one.
    static COUNT: RefCell<Option<Count>> = const { RefCell::new(None) };
    static COUNTS: Cell<bool> = const { Cell::new(false) };
}

/// Whether anyone looks.
pub fn counts() -> bool {
    COUNTS.get()
}

/// What was counted since this was last asked at `now`, and for how long; none
/// while that says too little. It goes on being counted for `lasts`.
pub fn look(now: Instant, lasts: Duration) -> Option<(Duration, Vec<Cost>)> {
    COUNTS.set(true);
    COUNT.with_borrow_mut(|count| {
        let counted = match count {
            Some(count) if count.until >= now => {
                count.until = now + lasts;
                let long = now.saturating_duration_since(count.since);
                if long < LEAST {
                    return None;
                }
                Some((long, std::mem::take(&mut count.costs)))
            }
            _ => None,
        };
        *count = Some(Count {
            since: now,
            until: now + lasts,
            costs: Vec::new(),
        });
        counted
    })
}

/// Nobody looks any more.
pub fn stop() {
    COUNTS.set(false);
    COUNT.set(None);
}

/// `who` was drawn `times` more, which took `took`.
pub fn add(who: &'static str, times: u32, took: Duration) {
    if !counts() {
        return;
    }
    let over = COUNT.with_borrow_mut(|count| {
        let Some(count) = count.as_mut().filter(|count| count.until >= Instant::now()) else {
            return true;
        };
        match count.costs.iter_mut().find(|cost| cost.who == who) {
            Some(cost) => {
                cost.times += times;
                cost.took += took;
            }
            None => count.costs.push(Cost { who, times, took }),
        }
        false
    });
    if over {
        stop();
    }
}

/// Runs `does`, one more time `who` is drawn.
pub fn timed<T>(who: &'static str, does: impl FnOnce() -> T) -> T {
    if !counts() {
        return does();
    }
    let started = Instant::now();
    let done = does();
    add(who, 1, started.elapsed());
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const LASTS: Duration = Duration::from_secs(20);

    #[test]
    fn it_counts_only_while_someone_looks() {
        let start = Instant::now();
        timed("fire", || ());
        assert!(!counts());
        assert_eq!(look(start, LASTS), None, "from now on");
        add("fire", 1, LEAST);
        add("snow", 1, LEAST);
        add("fire", 2, LEAST);
        assert_eq!(look(start + LEAST / 2, LASTS), None, "too soon to say");
        let (long, costs) = look(start + LEAST, LASTS).expect("counted");
        assert_eq!(long, LEAST);
        let cost = |who, times| Cost {
            who,
            times,
            took: LEAST * if times == 3 { 2 } else { 1 },
        };
        assert_eq!(costs, [cost("fire", 3), cost("snow", 1)]);
        let (_, costs) = look(start + LEAST * 2, LASTS).expect("anew");
        assert!(costs.is_empty());
        stop();
        add("fire", 1, LEAST);
        assert_eq!(look(start + LEAST * 3, LASTS), None);
        stop();
    }

    /// Nobody asked again: the first thing drawn past the time ends it.
    #[test]
    fn it_ends_by_itself() {
        look(Instant::now(), Duration::ZERO);
        std::thread::sleep(Duration::from_millis(2));
        assert!(counts());
        add("fire", 1, LEAST);
        assert!(!counts());
    }
}
