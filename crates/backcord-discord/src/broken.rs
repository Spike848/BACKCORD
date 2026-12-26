//! Broken data, thrown at everything here that reads bytes other people
//! send or a disk gives back: whole samples with bits turned, numbers made
//! enormous, pieces cut, doubled and swapped. A reader may refuse them or
//! read what it can; it may not panic, go on for ever or take memory out of
//! proportion. Only for tests; backcord-core and backcord-iced build this
//! file into theirs too.
//!
//! The cases are the same at every run: each is made from its reader's name
//! and its number, which a failure tells. An everyday run throws as many as
//! fit in a second at each reader; `every_reader_for_long` goes on from
//! there. See docs/development.md.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// The tests' allocator: the system's, with what's asked of it counted.
struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// What this thread holds, and the most it held since [`from_here`].
    static HELD: Cell<(isize, isize)> = const { Cell::new((0, 0)) };
}

/// Notes that this thread holds `change` bytes more, or fewer.
fn holds(change: isize) {
    let _ = HELD.try_with(|held| {
        let (now, most) = held.get();
        let now = now.wrapping_add(change);
        held.set((now, most.max(now)));
    });
}

fn asked(size: usize) {
    ALLOCATIONS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size as u64, Relaxed);
}

// SAFETY: every call goes straight to the system allocator; what's noted
// beside it allocates nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        asked(layout.size());
        holds(layout.size() as isize);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        asked(layout.size());
        holds(layout.size() as isize);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        holds(-(layout.size() as isize));
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        asked(size);
        holds(size as isize - layout.size() as isize);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The allocations made and bytes asked for so far, by every thread.
pub fn counted() -> (u64, u64) {
    (ALLOCATIONS.load(Relaxed), BYTES.load(Relaxed))
}

/// Starts [`most_held`] again from what this thread holds now.
fn from_here() {
    HELD.with(|held| held.set((0, 0)));
}

/// The most this thread held at once since [`from_here`], in bytes.
fn most_held() -> usize {
    HELD.with(|held| held.get().1).max(0) as usize
}

/// 1 MiB, for the most a reader may hold.
pub const MIB: usize = 1024 * 1024;

/// The most cases thrown in an everyday run, and for how long at most.
const CASES: u64 = 20_000;
const LENGTH: Duration = Duration::from_secs(1);
/// How long one case may take before it counts as endless, on a machine
/// busy with every other test.
const ENDLESS: Duration = Duration::from_secs(30);
/// Set to a number of seconds, the readers get cases for that long, from
/// where everyday runs end.
const FOR_LONG: &str = "BACKCORD_BROKEN_SECONDS";
/// Set, each case's number is written as it starts: for one that ends the
/// whole process, as a fault in a C library does.
const TELL: &str = "BACKCORD_BROKEN_TELL";

/// Set to a case's number, only that one is thrown, and what it is stays in
/// the temporary folder as `broken-case`: for the reader's test run alone.
const ONE: &str = "BACKCORD_BROKEN_CASE";

fn one() -> Option<u64> {
    std::env::var(ONE).ok()?.parse().ok()
}

/// Leaves `data` to be looked at, with [`ONE`].
fn keep(data: &[u8]) {
    if one().is_some() {
        let _ = std::fs::write(std::env::temp_dir().join("broken-case"), data);
    }
}

/// Numbers in no order, the same ones at every run (SplitMix64).
pub struct Rolls(u64);

impl Rolls {
    fn new(name: &str, case: u64) -> Self {
        let named = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        });
        Self(named ^ case.wrapping_mul(0x9e37_79b9_7f4a_7c15))
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// One of `0..end`, or 0 of none.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    /// A place in `length` bytes, every other time near their start, where
    /// the headers are.
    fn place(&mut self, length: usize) -> usize {
        let near = if self.below(2) == 0 { 128 } else { length };
        self.below(length.min(near))
    }
}

/// The numbers readers trip on: ends of ranges, and sizes no file has.
const NUMBERS: [u64; 16] = [
    0,
    1,
    2,
    0x7f,
    0x80,
    0xff,
    0x7fff,
    0x8000,
    0xffff,
    0x00ff_ffff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    0x7fff_ffff_ffff_ffff,
    0x8000_0000_0000_0000,
    u64::MAX,
];

/// `sample` broken in one to six places, with pieces of `others` in it.
fn broken(rolls: &mut Rolls, sample: &[u8], others: &[Vec<u8>]) -> Vec<u8> {
    let mut data = sample.to_vec();
    for _ in 0..=rolls.below(6) {
        if data.is_empty() {
            data.push(rolls.next() as u8);
        }
        let at = rolls.place(data.len());
        let some = 1 + rolls.below(64);
        let end = data.len().min(at + some);
        match rolls.below(10) {
            0 | 1 => data[at] ^= 1 << rolls.below(8),
            2 => data[at] = rolls.next() as u8,
            // A number of one, two, four or eight bytes, either way round.
            3..=5 => {
                let number = NUMBERS[rolls.below(NUMBERS.len())];
                let size = 1 << rolls.below(4);
                let bytes = if rolls.below(2) == 0 {
                    number.to_le_bytes()[..size].to_vec()
                } else {
                    number.to_be_bytes()[8 - size..].to_vec()
                };
                for (to, from) in data[at..].iter_mut().zip(bytes) {
                    *to = from;
                }
            }
            6 => {
                data.drain(at..end);
            }
            7 => {
                let piece = data[at..end].to_vec();
                let to = rolls.place(data.len());
                for _ in 0..=rolls.below(8) {
                    data.splice(to..to, piece.iter().copied());
                }
            }
            8 => {
                let other = &others[rolls.below(others.len())];
                let from = rolls.place(other.len());
                let piece = &other[from..other.len().min(from + some)];
                data.splice(at..end, piece.iter().copied());
            }
            // Cut short, as a download or a write that stopped.
            _ => data.truncate(rolls.below(data.len() + 1)),
        }
    }
    data
}

/// The values JSON's readers trip on: of the wrong kind, or out of range.
fn odd(rolls: &mut Rolls) -> Value {
    match rolls.below(14) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(-1),
        3 => json!(0),
        4 => json!(u64::MAX),
        5 => json!(i64::MIN),
        6 => json!(1.0e308),
        7 => json!(""),
        8 => json!(u64::MAX.to_string()),
        9 => json!("9".repeat(400)),
        // Cut by bytes, it falls inside a character.
        10 => json!("é💥\u{202e}\0".repeat(1 + rolls.below(40))),
        11 => json!([]),
        12 => json!({}),
        _ => json!([[[{"id": {"id": [null]}}]], -0.5, "1"]),
    }
}

/// The values in `value`, itself among them.
fn values(value: &Value) -> usize {
    1 + match value {
        Value::Array(items) => items.iter().map(values).sum(),
        Value::Object(items) => items.values().map(values).sum(),
        _ => 0,
    }
}

/// Changes the `nth` value in `value`, counted as [`values`] does.
fn change(value: &mut Value, nth: &mut usize, rolls: &mut Rolls) {
    if *nth == 0 {
        match (rolls.below(4), &mut *value) {
            (0, Value::Array(items)) if !items.is_empty() => {
                let item = items[rolls.below(items.len())].clone();
                let times = 1 + rolls.below(20);
                items.extend(std::iter::repeat_n(item, times));
            }
            (1, Value::Array(items)) if !items.is_empty() => {
                items.remove(rolls.below(items.len()));
            }
            (0 | 1, Value::Object(items)) if !items.is_empty() => {
                let key = items.keys().nth(rolls.below(items.len())).cloned();
                items.remove(&key.unwrap_or_default());
            }
            _ => *value = odd(rolls),
        }
        *nth = usize::MAX;
        return;
    }
    *nth -= 1;
    let mut next = |item: &mut Value| {
        if *nth != usize::MAX {
            change(item, nth, rolls);
        }
    };
    match value {
        Value::Array(items) => items.iter_mut().for_each(&mut next),
        Value::Object(items) => items.values_mut().for_each(&mut next),
        _ => {}
    }
}

/// Throws broken forms of `samples` at `read`, which may hold `most` bytes
/// at once on its own thread, the samples themselves first. `name` tells
/// the reader apart and picks its cases.
pub fn throw(
    name: &'static str,
    samples: Vec<Vec<u8>>,
    most: usize,
    mut read: impl FnMut(&[u8]) + Send + 'static,
) {
    let make = move |rolls: &mut Rolls, case: u64| {
        if let Some(sample) = samples.get(case as usize) {
            return sample.clone();
        }
        let sample = &samples[rolls.below(samples.len())];
        broken(rolls, sample, &samples)
    };
    run(name, most, make, move |data: Vec<u8>| {
        keep(&data);
        read(&data);
    });
}

/// As [`throw`], of JSON already read: still JSON, with values of the wrong
/// kind, missing, repeated and out of range.
pub fn throw_json(
    name: &'static str,
    samples: Vec<Value>,
    most: usize,
    mut read: impl FnMut(&Value) + Send + 'static,
) {
    let make = move |rolls: &mut Rolls, case: u64| {
        if let Some(sample) = samples.get(case as usize) {
            return sample.clone();
        }
        let mut value = samples[rolls.below(samples.len())].clone();
        for _ in 0..=rolls.below(4) {
            let mut nth = rolls.below(values(&value));
            change(&mut value, &mut nth, rolls);
        }
        value
    };
    run(name, most, make, move |value: Value| {
        if one().is_some() {
            keep(value.to_string().as_bytes());
        }
        read(&value);
    });
}

fn run<T: 'static>(
    name: &'static str,
    most: usize,
    make: impl Fn(&mut Rolls, u64) -> T + Send + 'static,
    mut read: impl FnMut(T) + Send + 'static,
) {
    let long = std::env::var(FOR_LONG)
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .map(Duration::from_secs);
    let (first, last, length) = match long {
        Some(length) => (CASES, u64::MAX, length),
        None => (0, CASES, LENGTH),
    };
    let (first, last) = one().map_or((first, last), |case| (case, case + 1));
    let tell = std::env::var_os(TELL).is_some();
    let case = Arc::new(AtomicU64::new(first));
    let (ended, end) = mpsc::channel();
    let at = case.clone();
    let reader = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let started = Instant::now();
            let mut number = first;
            while number < last && started.elapsed() < length {
                at.store(number, Relaxed);
                if tell {
                    use std::io::Write;
                    let _ = writeln!(std::io::stderr(), "{name}: case {number}");
                }
                let data = make(&mut Rolls::new(name, number), number);
                from_here();
                read(data);
                let held = most_held();
                assert!(held <= most, "it held {held} bytes of the {most} it may");
                number += 1;
            }
            let _ = ended.send(());
        })
        .expect("a thread for the reader");
    let mut before = None;
    loop {
        match end.recv_timeout(ENDLESS) {
            Ok(()) => break,
            Err(RecvTimeoutError::Disconnected) => {
                panic!("{name}: case {} broke it", case.load(Relaxed));
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Some(case.load(Relaxed));
                assert!(now != before, "{name}: case {now:?} never ends");
                before = now;
            }
        }
    }
    reader.join().expect("it ended well");
    if long.is_some() {
        println!("{name}: up to case {}", case.load(Relaxed));
    }
}

/// Every reader of this crate, each with half a minute of cases no everyday
/// run comes to. Their tests are named `broken_data_...`.
#[test]
#[ignore = "takes minutes: run it after changing a reader, or before a release"]
fn every_reader_for_long() {
    let seconds = std::env::var(FOR_LONG).unwrap_or_else(|_| "30".into());
    let ended = std::process::Command::new(std::env::current_exe().expect("this test"))
        .args(["broken_data_", "--nocapture"])
        .env(FOR_LONG, seconds)
        .status()
        .expect("the readers' tests start");
    assert!(ended.success(), "{ended}");
}

/// The same cases at every run, none like the last, and what a reader holds
/// is counted.
#[test]
fn the_cases_are_the_same_at_every_run() {
    let samples = vec![vec![7; 300], b"another".to_vec()];
    let made = |case| broken(&mut Rolls::new("a reader", case), &samples[0], &samples);
    assert_eq!(made(5), made(5));
    assert_ne!(made(5), made(6));
    let value = json!({"a": [1, 2, {"b": "c"}]});
    assert_eq!(values(&value), 6);
    for nth in 0..6 {
        let changed = |mut value: Value| {
            change(&mut value, &mut { nth }, &mut Rolls::new("json", 1));
            value
        };
        assert_eq!(changed(value.clone()), changed(value.clone()));
        assert_ne!(changed(value.clone()), value, "{nth}");
    }
    from_here();
    drop(Vec::<u8>::with_capacity(3 * MIB));
    assert!((3 * MIB..4 * MIB).contains(&most_held()));
}
