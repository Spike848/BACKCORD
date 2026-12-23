//! How long the window's work takes, written to the log every
//! [`EVERY`] it works: redraws a second, and building the view, laying it
//! out, stepping its animations and drawing it, on average and at worst,
//! with the moving pictures' frames that weren't decoded in time. For
//! finding what makes a frame late; it changes nothing on screen.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use iced::{Element, advanced::Shell};

use crate::widgets::{At, Hooks, Inner, Renderer, Stateless, Wrap};

/// How often a summary is written while the window works.
const EVERY: Duration = Duration::from_secs(2);

/// Frames of a moving picture asked for before its thread had them.
pub static NOT_READY: AtomicU32 = AtomicU32::new(0);

/// One kind of work's count, total and worst.
#[derive(Default, Clone, Copy)]
struct Phase {
    count: u32,
    total: Duration,
    worst: Duration,
}

impl Phase {
    fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took;
        self.worst = self.worst.max(took);
    }

    fn said(&self) -> String {
        if self.count == 0 {
            return "-".into();
        }
        format!(
            "{}x avg {:.1}ms max {:.1}ms",
            self.count,
            self.total.as_secs_f64() * 1000.0 / f64::from(self.count),
            self.worst.as_secs_f64() * 1000.0
        )
    }
}

struct Stats {
    since: Instant,
    view: Phase,
    layout: Phase,
    update: Phase,
    draw: Phase,
    /// Pictures copied to another size while the view was built.
    fit: Phase,
}

thread_local! {
    /// The last summary, as DevTools' Performance section shows it.
    static LAST: RefCell<Vec<(&'static str, String)>> = const { RefCell::new(Vec::new()) };
    static STATS: RefCell<Stats> = RefCell::new(Stats::fresh());
}

impl Stats {
    /// Nothing measured yet, from now.
    fn fresh() -> Self {
        Stats {
            since: Instant::now(),
            view: Phase::default(),
            layout: Phase::default(),
            update: Phase::default(),
            draw: Phase::default(),
            fit: Phase::default(),
        }
    }
}

fn note(phase: impl FnOnce(&mut Stats) -> &mut Phase, took: Duration) {
    STATS.with(|stats| {
        let mut stats = stats.borrow_mut();
        phase(&mut stats).add(took);
        let elapsed = stats.since.elapsed();
        if elapsed < EVERY {
            return;
        }
        let seconds = elapsed.as_secs_f64();
        let late = NOT_READY.swap(0, Ordering::Relaxed);
        // The GPU renderer's alone: none when the CPU draws.
        let (prepared, kept) = iced_wgpu::text_layers();
        LAST.with(|last| {
            *last.borrow_mut() = vec![
                (
                    "Redraws a second:",
                    format!("{:.0}", f64::from(stats.draw.count) / seconds),
                ),
                ("Building the view:", stats.view.said()),
                ("Layout:", stats.layout.said()),
                ("Updates:", stats.update.said()),
                ("Drawing:", stats.draw.said()),
                ("Pictures fitted:", stats.fit.said()),
                ("Frames late:", late.to_string()),
            ];
            if prepared + kept > 0 {
                last.borrow_mut().push((
                    "Text layers prepared:",
                    format!("{prepared} / {}", prepared + kept),
                ));
            }
        });
        tracing::debug!(
            "perf: {:.0} redraws/s | view {} | layout {} | update {} | draw {} | fits in view {} | frames late {} | text layers {prepared} prepared, {kept} kept",
            f64::from(stats.draw.count) / seconds,
            stats.view.said(),
            stats.layout.said(),
            stats.update.said(),
            stats.draw.said(),
            stats.fit.said(),
            late,
        );
        *stats = Stats::fresh();
    });
}

/// The last two seconds' measurements the window took while it worked, for
/// DevTools' Performance section: empty until it has worked that long.
pub fn last() -> Vec<(&'static str, String)> {
    let mut last = LAST.with(|last| last.borrow().clone());
    if let Some(held) = iced_wgpu::gpu_memory() {
        last.push(("GPU memory:", held));
    }
    last
}

/// A picture was copied to another size while the view was built, taking
/// `took`.
pub fn fitted_in_view(took: Duration) {
    note(|stats| &mut stats.fit, took);
}

/// How many pictures this thread copied while building views since the
/// last summary.
#[cfg(test)]
pub fn fits_in_view() -> u32 {
    STATS.with(|stats| stats.borrow().fit.count)
}

/// Building the view took `took`.
pub fn viewed(took: Duration) {
    note(|stats| &mut stats.view, took);
}

/// The window's whole view, its layout, redraws' updates and drawing
/// timed.
pub fn timed<'a, M: 'a>(root: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(root, Timed).into()
}

struct Timed;

impl<M> Hooks<M> for Timed {
    type State = Stateless;

    fn layout(
        &mut self,
        limits: &iced::advanced::layout::Limits,
        child: &mut dyn FnMut(&iced::advanced::layout::Limits) -> iced::advanced::layout::Node,
    ) -> iced::advanced::layout::Node {
        let start = Instant::now();
        let node = child(limits);
        note(|stats| &mut stats.layout, start.elapsed());
        node
    }

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if matches!(
            event,
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            let start = Instant::now();
            child.update(shell);
            note(|stats| &mut stats.update, start.elapsed());
        } else {
            child.update(shell);
        }
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let start = Instant::now();
        child(renderer);
        note(|stats| &mut stats.draw, start.elapsed());
    }
}
