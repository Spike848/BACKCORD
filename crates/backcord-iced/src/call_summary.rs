//! Call Summary, a plug-in of `settings/pages/call_rules_page.rs`: as a call
//! ends, a small card at the top of the account's says how long it was, how
//! its line held, how often it dropped and was joined again. The card goes by
//! itself, with no sound, and the latest calls stay listed in the plug-in's
//! settings (`call_summaries` in `layout.json`), on this computer alone.
//!
//! It follows the call as the window does anyway ([`follow`]), with no clock
//! of its own: the call says as its line gets better or worse, and its
//! measures are read once, as it ends.

use std::time::{Duration, Instant};

use backcord_core::{
    call_details, clock,
    voice::{Link, Phase, Quality},
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, button, column, container, row, text, tooltip},
};

use crate::{
    app::{App, Message},
    controls,
    elide::elide,
    fonts::SEMIBOLD,
    pictures::Icon,
    settings::call_rules_page::{self as page, CallRules},
    widgets::{press::ByKeys as _, unroll},
};

/// The most calls listed, the oldest going first.
pub const KEPT: usize = 30;
/// How long the card stays.
const STAYS: Duration = Duration::from_secs(12);
/// The card's key among what folds.
const CARD: u64 = 195;

/// How a call's line held, by the time it spent worse than good.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    Good,
    Fair,
    Poor,
    /// Not measured, or a later version's.
    #[default]
    #[serde(other)]
    Unknown,
}

impl Line {
    /// From the time a call spent at each grade: a tenth of it worse than
    /// good, or bad, tells.
    fn of(fine: Duration, average: Duration, bad: Duration) -> Self {
        let all = fine + average + bad;
        if all.is_zero() {
            Self::Unknown
        } else if bad * 10 >= all {
            Self::Poor
        } else if (average + bad) * 10 >= all {
            Self::Fair
        } else {
            Self::Good
        }
    }

    fn words(self) -> Option<&'static str> {
        Some(tr(match self {
            Self::Good => "Good line",
            Self::Fair => "Fair line",
            Self::Poor => "Poor line",
            Self::Unknown => return None,
        }))
    }
}

/// A call that ended.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Summary {
    /// Its channel's name, or the DM's.
    pub name: String,
    /// When it started, in Unix milliseconds, and how long it was.
    pub at: u64,
    pub seconds: u64,
    pub line: Line,
    /// How often its connection was lost, and how often it came back.
    pub drops: u32,
    pub reconnects: u32,
    /// Its ping, on average, and the percentage of packets lost, as last
    /// measured.
    pub ping: Option<u32>,
    pub loss: Option<f32>,
}

impl Summary {
    /// How long it was, as the dock's clock writes it.
    pub fn length(&self) -> String {
        crate::call::dock::elapsed(Duration::from_secs(self.seconds))
    }

    /// All else it says, in one line.
    pub fn said(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(self.line.words().map(str::to_owned));
        parts.extend(self.ping.map(call_details::milliseconds));
        parts.extend(
            self.loss
                .map(|loss| tf("{}% lost", &[format!("{loss:.1}")])),
        );
        if self.drops == 0 {
            parts.push(tr("never dropped").to_owned());
        } else {
            parts.push(tf("{} drops", &[self.drops.to_string()]));
            parts.push(tf("{} reconnections", &[self.reconnects.to_string()]));
        }
        parts.join(" · ")
    }

    /// When it started, from `now`, in Unix milliseconds.
    pub fn when(&self, now: u64, twelve_hour: bool) -> String {
        t(clock::calendar(self.at / 1000, now / 1000, twelve_hour))
    }
}

/// The call going on.
struct Track {
    room: String,
    name: String,
    at: u64,
    since: Instant,
    /// Its connection is lost for now.
    lost: bool,
    drops: u32,
    reconnects: u32,
    /// The grade its line has, since when, and the time spent at each: good,
    /// average, bad.
    quality: Quality,
    seen: Instant,
    spent: [Duration; 3],
    /// What measures it.
    link: Option<Link>,
}

impl Track {
    fn new(room: String, name: String, now: Instant) -> Self {
        Self {
            room,
            name,
            at: clock::now_ms(),
            since: now,
            lost: false,
            drops: 0,
            reconnects: 0,
            quality: Quality::Unknown,
            seen: now,
            spent: [Duration::ZERO; 3],
            link: None,
        }
    }

    /// The call as it is `now`: its connection lost or not, none when that
    /// can't be told, as while it's being left; and its line's grade.
    fn look(&mut self, now: Instant, lost: Option<bool>, quality: Quality) {
        let passed = now.saturating_duration_since(self.seen);
        self.seen = now;
        let grade = match self.quality {
            Quality::Fine => Some(0),
            Quality::Average => Some(1),
            Quality::Bad => Some(2),
            Quality::Unknown => None,
        };
        if let Some(grade) = grade.filter(|_| !self.lost) {
            self.spent[grade] += passed;
        }
        self.quality = quality;
        match lost {
            Some(true) if !self.lost => self.drops += 1,
            Some(false) if self.lost => self.reconnects += 1,
            _ => {}
        }
        self.lost = lost.unwrap_or(self.lost);
    }

    fn end(mut self, now: Instant) -> Summary {
        self.look(now, None, Quality::Unknown);
        let measured = self.link.as_ref().map(Link::read);
        let [fine, average, bad] = self.spent;
        Summary {
            name: self.name,
            at: self.at,
            seconds: now.saturating_duration_since(self.since).as_secs(),
            line: Line::of(fine, average, bad),
            drops: self.drops,
            reconnects: self.reconnects,
            ping: measured
                .as_ref()
                .and_then(|stats| call_details::average(&stats.pings)),
            loss: measured.as_ref().and_then(|stats| stats.loss),
        }
    }
}

/// The call followed, and the card.
#[derive(Default)]
pub struct Summaries {
    track: Option<Track>,
    /// The card shows; how many have, which tells one's time from another's.
    open: bool,
    shown: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// The time of the card counted so is up.
    Over(u64),
    /// Its cross.
    Close,
}

/// After each sync: a call starts, goes on or ends. A call that dropped and
/// is about to be joined again (Anti-Disconnect) is still the same.
pub fn follow(app: &mut App) {
    if !page::is_on(&app.layout.prefs, CallRules::CallSummary) {
        app.call.summary.track = None;
        app.call.summary.open = false;
        return;
    }
    let now = Instant::now();
    let state = app.client.state();
    let voice = &state.voice;
    let here = if voice.active() {
        voice.room.as_ref()
    } else {
        state.rejoining.as_ref()
    };
    let summaries = &mut app.call.summary;
    let ended = summaries
        .track
        .take_if(|track| here != Some(&track.room))
        .map(|track| track.end(now));
    if let Some(room) = here
        && summaries.track.is_none()
        && voice.phase == Phase::Connected
    {
        summaries.track = Some(Track::new(room.clone(), voice.name.clone(), now));
    }
    // In a call the dock is there again.
    if here.is_some() {
        summaries.open = false;
    }
    if let Some(track) = &mut summaries.track {
        let lost = match voice.phase {
            Phase::Connected => Some(false),
            Phase::Leaving => None,
            _ => Some(true),
        };
        track.look(now, lost, voice.link_quality);
        if voice.link.is_some() {
            track.link.clone_from(&voice.link);
        }
    }
    if let Some(ended) = ended {
        // Moved to another channel, or into another call, nothing shows.
        summaries.open = here.is_none();
        summaries.shown += 1;
        let kept = &mut app.layout.call_summaries;
        kept.push(ended);
        let over = kept.len().saturating_sub(KEPT);
        kept.drain(..over);
        crate::layout::store(app.client.root(), "call_summaries", &*kept);
    }
}

/// The card's time, while it shows.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let summaries = &app.call.summary;
    summaries.open.then(|| {
        iced::time::every(STAYS)
            .with(summaries.shown)
            .map(|(shown, _)| {
                Message::CallRules(crate::call_rules::Event::Summary(Event::Over(shown)))
            })
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let summaries = &mut app.call.summary;
    match event {
        Event::Over(shown) if shown != summaries.shown => {}
        Event::Over(_) | Event::Close => summaries.open = false,
    }
    Task::none()
}

/// The card over the account's row, with the line under it in `edge`: it
/// unrolls as a call ends and folds away again. None while the plug-in is off.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>, edge: iced::Color) -> Option<Element<'a, Message>> {
    if !page::is_on(&ctx.layout.prefs, CallRules::CallSummary) {
        return None;
    }
    let open = ctx.call.summary.open;
    let card: Element<'a, Message> = match ctx.layout.call_summaries.last() {
        Some(last) => column![card(ctx, last), controls::bar(edge, Length::Fill, 1)].into(),
        None => Space::new().into(),
    };
    Some(unroll::fold(card, open, CARD))
}

fn card<'a>(ctx: crate::ctx::Ctx<'a>, last: &'a Summary) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let close = tooltip(
        button(container(ctx.look.glyph(Icon::X, 16, theme.secondary)).center(24))
            .padding(0)
            .on_press(Message::CallRules(crate::call_rules::Event::Summary(
                Event::Close,
            )))
            .style(controls::lit_style(None, theme.hover, 6.0))
            .by_keys(tr("Dismiss"), theme.text),
        controls::tip(theme, tr("Dismiss")),
        tooltip::Position::Top,
    )
    .gap(6);
    let head = row![
        container(
            elide(tr("Call ended"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
        )
        .width(Length::Fill)
        .clip(true),
        text(last.length()).size(14).color(theme.secondary),
        close,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    container(
        column![
            head,
            elide(last.name.as_str()).size(12).color(theme.secondary),
            text(last.said()).size(12).color(theme.secondary),
        ]
        .spacing(4),
    )
    .padding(10)
    .width(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calls_line_is_told_by_the_time_it_was_worse() {
        let of = |fine, average, bad| {
            Line::of(
                Duration::from_secs(fine),
                Duration::from_secs(average),
                Duration::from_secs(bad),
            )
        };
        assert_eq!(of(0, 0, 0), Line::Unknown);
        assert_eq!(of(95, 5, 0), Line::Good);
        assert_eq!(of(80, 15, 5), Line::Fair);
        assert_eq!(of(80, 0, 20), Line::Poor);
    }

    #[test]
    fn drops_and_reconnections_count_once_each() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut track = Track::new("a".into(), "Lounge".into(), start);
        track.look(at(0), Some(false), Quality::Fine);
        track.look(at(60), Some(true), Quality::Fine);
        track.look(at(61), Some(true), Quality::Fine);
        track.look(at(90), Some(false), Quality::Bad);
        track.look(at(100), Some(true), Quality::Bad);
        // Left while the line was lost.
        track.look(at(101), None, Quality::Unknown);
        let ended = track.end(at(102));
        assert_eq!((ended.drops, ended.reconnects), (2, 1));
        assert_eq!(ended.seconds, 102);
        assert_eq!(ended.line, Line::Poor, "10 of its 70 seconds measured");
        assert_eq!(ended.length(), "1:42");
    }

    #[test]
    fn a_summary_says_what_was_measured() {
        let quiet = Summary::default();
        assert_eq!(quiet.said(), "never dropped");
        let rough = Summary {
            line: Line::Fair,
            ping: Some(48),
            loss: Some(1.25),
            drops: 2,
            reconnects: 1,
            ..Summary::default()
        };
        assert_eq!(
            rough.said(),
            format!(
                "Fair line · {} · {:.1}% lost · 2 drops · 1 reconnection",
                call_details::milliseconds(48),
                1.25
            )
        );
        // A later version's line doesn't lose the list.
        let read: Summary = serde_json::from_str(r#"{"line":"superb"}"#).expect("a summary");
        assert_eq!(read.line, Line::Unknown);
    }
}
