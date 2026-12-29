//! What BACKCORD itself uses of the PC, for the title bar's performance
//! readout (Appearance): its processor share (of the whole PC, as Task
//! Manager shows it), its memory (working set) and its share of the
//! graphics card (the busiest engine, as Task Manager's GPU column). Read
//! once a second on a thread of its own while asked for ([`watch`]), or every
//! five while the window isn't in front ([`set_slow`]). [`turns`] tells of a
//! reading only when it changes the readout's words.

use std::{
    sync::{
        Condvar, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::watch;

/// One reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usage {
    /// Percent of the whole processor, 0 to 100.
    pub cpu: f32,
    /// The working set, in bytes.
    pub memory: u64,
    /// Percent of the graphics card's busiest engine, when Windows tells.
    pub gpu: Option<f32>,
}

impl Usage {
    /// The readout's words for it.
    pub fn words(&self) -> String {
        let ram = self.memory / (1024 * 1024);
        match self.gpu {
            Some(gpu) => format!("CPU {:.0}%  ·  RAM {ram} MB  ·  GPU {gpu:.0}%", self.cpu),
            None => format!("CPU {:.0}%  ·  RAM {ram} MB", self.cpu),
        }
    }
}

/// How many times the readings changed what the readout shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turns {
    /// A reading came where there was none: the readout comes with it.
    pub first: u64,
    /// The readout's words became others.
    pub words: u64,
}

static TURNS: LazyLock<watch::Sender<Turns>> =
    LazyLock::new(|| watch::Sender::new(Turns::default()));

/// Follows what the readings change: it wakes only as one does.
pub fn turns() -> watch::Receiver<Turns> {
    TURNS.subscribe()
}

/// Tells `turns` of `read`, the reading after `last`, if it shows as other
/// words.
fn tell(turns: &watch::Sender<Turns>, last: Option<Usage>, read: Option<Usage>) {
    let words = |usage: Option<Usage>| usage.map(|usage| usage.words());
    turns.send_if_modified(|turns| {
        if last.is_none() && read.is_some() {
            turns.first += 1;
        } else if words(last) != words(read) {
            turns.words += 1;
        } else {
            return false;
        }
        true
    });
}

/// Whether this system gives readings: Windows only; elsewhere nothing
/// reads, so nothing is started for it.
pub const SUPPORTED: bool = cfg!(windows);

static NOW: Mutex<Option<Usage>> = Mutex::new(None);
static STARTED: AtomicBool = AtomicBool::new(false);
static PACE: Pace = Pace::new();

/// The seconds between readings while the window isn't in front.
pub const SLOW: u64 = 5;

/// Reads every [`SLOW`] seconds rather than each, while the window isn't in
/// front: Windows tells of every program's use of the graphics card to
/// tell BACKCORD's own.
pub fn set_slow(slow: bool) {
    PACE.change(|asked| asked.slow = slow);
}

/// What the readings are asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Asked {
    wanted: bool,
    slow: bool,
}

impl Asked {
    /// How much longer to sleep, `gone` after a reading; none once it's time
    /// for the next, or to stop. In one piece: slowly read, it wakes each
    /// [`SLOW`] seconds and not each second.
    fn left(self, gone: Duration) -> Option<Duration> {
        let slow = self.wanted && self.slow;
        let most = Duration::from_secs(if slow { SLOW } else { 1 });
        most.checked_sub(gone).filter(|left| !left.is_zero())
    }
}

/// What's asked, and the thread's sleep between two readings, which a change
/// of it cuts short.
struct Pace {
    asked: Mutex<Asked>,
    changed: Condvar,
}

impl Pace {
    const fn new() -> Self {
        Self {
            asked: Mutex::new(Asked {
                wanted: false,
                slow: false,
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes what's asked; what it was.
    fn change(&self, change: impl FnOnce(&mut Asked)) -> Asked {
        let mut asked = self.lock();
        let was = *asked;
        change(&mut asked);
        if *asked != was {
            self.changed.notify_all();
        }
        was
    }

    /// Sleeps from one reading to the next; whether one is still wanted.
    fn rest(&self) -> bool {
        let began = Instant::now();
        let mut asked = self.lock();
        while let Some(left) = asked.left(began.elapsed()) {
            asked = self
                .changed
                .wait_timeout(asked, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        asked.wanted
    }
}

/// Reads while `on`; the thread stops within a second of it's no longer.
pub fn watch(on: bool) {
    // Asked again after every change of the window: only a change does
    // anything.
    let was = PACE.change(|asked| asked.wanted = on).wanted;
    if !on {
        if was {
            *NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        }
        return;
    }
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("backcord-perf".to_owned())
        .spawn(|| {
            let mut reader = imp::Reader::new();
            let mut wanted = PACE.lock().wanted;
            while wanted {
                let read = reader.read();
                let last = std::mem::replace(
                    &mut *NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner()),
                    read,
                );
                tell(&TURNS, last, read);
                wanted = PACE.rest();
            }
            *NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
            STARTED.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        STARTED.store(false, Ordering::Release);
    }
}

/// The last reading, while watching.
pub fn now() -> Option<Usage> {
    *NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The busiest engine's share from GPU Engine instances' names and values,
/// those of process `pid`: each engine type summed, the highest kept.
pub fn busiest_engine<'a>(
    pid: u32,
    engines: impl IntoIterator<Item = (&'a str, f64)>,
) -> Option<f32> {
    let own = format!("pid_{pid}_");
    let mut kinds: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
    let mut any = false;
    for (name, value) in engines {
        if !name.starts_with(&own) {
            continue;
        }
        any = true;
        let kind = name.rsplit_once("engtype_").map_or("", |(_, kind)| kind);
        *kinds.entry(kind).or_default() += value;
    }
    any.then(|| {
        kinds
            .values()
            .copied()
            .fold(0.0_f64, f64::max)
            .clamp(0.0, 100.0) as f32
    })
}

#[cfg(windows)]
mod imp {
    use super::Usage;
    use windows::{
        Win32::{
            Foundation::FILETIME,
            System::{
                Performance::{
                    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
                    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
                    PdhGetFormattedCounterArrayW, PdhOpenQueryW,
                },
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
                Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessTimes},
            },
        },
        core::w,
    };

    pub struct Reader {
        last: Option<(std::time::Instant, u64)>,
        cpus: f32,
        gpu: Option<(PDH_HQUERY, PDH_HCOUNTER)>,
    }

    fn ticks(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    impl Reader {
        pub fn new() -> Self {
            Self {
                last: None,
                cpus: std::thread::available_parallelism().map_or(1, |n| n.get()) as f32,
                gpu: gpu_query(),
            }
        }

        pub fn read(&mut self) -> Option<Usage> {
            // SAFETY: the current process's pseudo handle, read only.
            let process = unsafe { GetCurrentProcess() };
            let (mut made, mut ended, mut kernel, mut user) = Default::default();
            // SAFETY: four FILETIMEs to fill.
            unsafe { GetProcessTimes(process, &mut made, &mut ended, &mut kernel, &mut user) }
                .ok()?;
            let busy = ticks(kernel) + ticks(user);
            let at = std::time::Instant::now();
            let cpu = match self.last.replace((at, busy)) {
                Some((then, before)) => {
                    let wall = at.duration_since(then).as_secs_f32() * 10_000_000.0;
                    if wall > 0.0 {
                        ((busy.saturating_sub(before)) as f32 / wall / self.cpus * 100.0)
                            .clamp(0.0, 100.0)
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            let mut counters = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                ..Default::default()
            };
            // SAFETY: a counters struct of the size it says.
            let memory = unsafe { GetProcessMemoryInfo(process, &mut counters, counters.cb) }
                .ok()
                .map_or(0, |()| counters.WorkingSetSize as u64);
            Some(Usage {
                cpu,
                memory,
                gpu: self
                    .gpu
                    .and_then(|(query, counter)| gpu_share(query, counter)),
            })
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            if let Some((query, _)) = self.gpu.take() {
                // SAFETY: the query this reader opened.
                unsafe {
                    PdhCloseQuery(query);
                }
            }
        }
    }

    fn gpu_query() -> Option<(PDH_HQUERY, PDH_HCOUNTER)> {
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: handles to fill; the counter's path is a constant.
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut counter,
            ) != 0
            {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
        }
        Some((query, counter))
    }

    fn gpu_share(query: PDH_HQUERY, counter: PDH_HCOUNTER) -> Option<f32> {
        // SAFETY: the query and counter this reader made; the buffer is
        // sized as PDH asks, as items followed by their names.
        unsafe {
            if PdhCollectQueryData(query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0_u32, 0_u32);
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 {
                return None;
            }
            // In eights, as aligned as the items are.
            let mut buffer = vec![0_u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            ) != 0
            {
                return None;
            }
            let items = std::slice::from_raw_parts(items, count as usize);
            // Every program's engines are listed: only this one's names are
            // copied.
            let own: Vec<u16> = format!("pid_{}_", GetCurrentProcessId())
                .encode_utf16()
                .collect();
            let names: Vec<(String, f64)> = items
                .iter()
                .filter(|item| !item.szName.is_null() && item.szName.as_wide().starts_with(&own))
                .map(|item| {
                    (
                        item.szName.to_string().unwrap_or_default(),
                        item.FmtValue.Anonymous.doubleValue,
                    )
                })
                .collect();
            super::busiest_engine(
                GetCurrentProcessId(),
                names.iter().map(|(name, value)| (name.as_str(), *value)),
            )
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Usage;

    pub struct Reader;

    impl Reader {
        pub fn new() -> Self {
            Self
        }

        #[allow(
            clippy::needless_pass_by_ref_mut,
            clippy::unused_self,
            reason = "the same shape as the Windows reader's, which keeps state"
        )]
        pub fn read(&mut self) -> Option<Usage> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USAGE: Usage = Usage {
        cpu: 3.4,
        memory: 300 * 1024 * 1024,
        gpu: Some(12.6),
    };

    #[test]
    fn the_performance_readout_reads_cpu_memory_and_gpu_when_told() {
        assert_eq!(USAGE.words(), "CPU 3%  ·  RAM 300 MB  ·  GPU 13%");
        let usage = Usage { gpu: None, ..USAGE };
        assert_eq!(usage.words(), "CPU 3%  ·  RAM 300 MB");
    }

    /// Behind other windows the thread woke each second to read each fifth.
    #[test]
    fn slow_readings_are_one_sleep_apart() {
        let after = Duration::from_secs;
        let asked = |wanted, slow| Asked { wanted, slow };
        assert_eq!(asked(true, true).left(after(0)), Some(after(SLOW)));
        assert_eq!(asked(true, true).left(after(SLOW)), None);
        assert_eq!(asked(true, false).left(after(0)), Some(after(1)));
        // In front again, or no longer wanted, a second after the last.
        assert_eq!(asked(true, false).left(after(2)), None);
        assert_eq!(asked(false, true).left(after(2)), None);
        assert_eq!(asked(false, true).left(after(0)), Some(after(1)));
    }

    #[test]
    fn a_window_in_front_again_is_read_at_once() {
        let pace = std::sync::Arc::new(Pace::new());
        pace.change(|asked| (asked.wanted, asked.slow) = (true, true));
        let (woke, wakes) = std::sync::mpsc::channel();
        let reader = {
            let pace = pace.clone();
            std::thread::spawn(move || {
                woke.send(pace.rest()).unwrap();
                woke.send(pace.rest()).unwrap();
            })
        };
        let begun = Instant::now();
        assert!(
            wakes.recv_timeout(Duration::from_millis(1500)).is_err(),
            "it sleeps on past the second"
        );
        pace.change(|asked| asked.slow = false);
        assert_eq!(wakes.recv_timeout(Duration::from_secs(2)), Ok(true));
        assert!(begun.elapsed() < Duration::from_secs(SLOW));
        pace.change(|asked| asked.wanted = false);
        assert_eq!(wakes.recv_timeout(Duration::from_secs(4)), Ok(false));
        reader.join().unwrap();
    }

    /// A reading that shows as the same words wakes nobody.
    #[test]
    fn only_readings_with_other_words_are_told() {
        let turns = watch::Sender::new(Turns::default());
        let mut told = turns.subscribe();
        tell(&turns, None, Some(USAGE));
        assert!(told.has_changed().expect("open"));
        assert_eq!(*told.borrow_and_update(), Turns { first: 1, words: 0 });
        let near = Usage {
            cpu: 2.9,
            memory: USAGE.memory + 4096,
            gpu: Some(13.2),
        };
        tell(&turns, Some(USAGE), Some(near));
        assert!(!told.has_changed().expect("open"), "the same words");
        let busy = Usage { cpu: 40.0, ..near };
        tell(&turns, Some(near), Some(busy));
        assert!(told.has_changed().expect("open"));
        assert_eq!(*told.borrow_and_update(), Turns { first: 1, words: 1 });
        tell(&turns, None, None);
        assert!(!told.has_changed().expect("open"));
    }

    #[test]
    fn the_busiest_engine_of_this_process() {
        let engines = [
            ("pid_7_luid_0x1_phys_0_eng_0_engtype_3D", 20.0),
            ("pid_7_luid_0x1_phys_0_eng_1_engtype_3D", 15.0),
            ("pid_7_luid_0x1_phys_0_eng_2_engtype_VideoDecode", 30.0),
            ("pid_8_luid_0x1_phys_0_eng_0_engtype_3D", 90.0),
        ];
        assert_eq!(busiest_engine(7, engines), Some(35.0));
        assert_eq!(busiest_engine(9, engines), None);
    }
}
