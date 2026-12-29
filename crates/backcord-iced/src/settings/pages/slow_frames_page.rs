//! Performance's Slow frames: the switch that has them noted, the last days'
//! and what held them up most (`backcord_core::slow_frames`). They're read as
//! the page opens (`usage.rs`).

use backcord_core::{
    hang_watch::Step,
    slow_frames::{self, Cost, Day},
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Element, Length,
    widget::{column, text},
};

use super::{
    Pref,
    usage::{Event, bar, line_text, message},
};
use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    settings::Page,
};

/// How many causes show, the dearest.
const SHOWN: usize = 5;

/// What a cause is called on the page; one the program doesn't write (another
/// version's) as it was kept.
fn cause_name(kept: &str) -> String {
    if let Some(kind) = kept.strip_prefix(slow_frames::MESSAGE) {
        return format!("{} ({kind})", tr("A message"));
    }
    crate::perf::PARTS
        .iter()
        .map(|(_, name)| *name)
        .chain(Step::ALL.into_iter().map(Step::name))
        .chain([slow_frames::ELSE, slow_frames::OTHERS])
        .find(|name| *name == kept)
        .map_or_else(|| kept.to_owned(), |name| tr(name).to_owned())
}

impl<'a> Page<'a> {
    /// The switch, a line for each day, the newest first, and a bar for each
    /// of what held the window up most.
    pub(in crate::settings) fn slow_frames(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let on = self.cx.layout.prefs.slow_frames.unwrap_or(false);
        let mut parts = vec![
            form::heading(theme, tr("SLOW FRAMES")),
            self.flip(
                tr("Note slow frames for a week"),
                tr(
                    "Counts the frames that come late while something moves, and what held them up: only kinds of work, the graphics card and the screen's rate, no messages, names or ids. The last seven days stay on this computer and are sent nowhere.",
                ),
                on,
                Pref::SlowFrames,
            ),
        ];
        let days = &self.s.usage.slow;
        if days.is_empty() {
            if on {
                parts.push(form::note(theme, tr("None noted when this page opened.")));
            }
            return form::group(parts);
        }
        if !on {
            parts.push(form::note(
                theme,
                tr("It's off. What was noted stays until you delete it."),
            ));
        }
        for day in days.iter().rev() {
            let date = day.noon().map_or_else(
                || day.day.clone(),
                |noon| backcord_core::clock::timestamp(noon, 'D'),
            );
            let card = if day.card == slow_frames::PROCESSOR {
                tr(slow_frames::PROCESSOR)
            } else {
                &day.card
            };
            let small = |words: String| text(words).size(13).color(theme.secondary);
            parts.push(
                column![
                    line_text(date, theme.text),
                    small(counts(day)),
                    small(format!("{card}, {} Hz", day.rate)),
                    small(day.build.clone()),
                ]
                .spacing(2)
                .width(Length::Fill)
                .into(),
            );
        }
        let all = slow_frames::sum(days);
        let causes = all.dearest();
        let whole: u64 = causes.iter().map(|(_, cost)| cost.total).sum();
        for &(
            name,
            Cost {
                times,
                total,
                worst,
            },
        ) in causes.iter().take(SHOWN)
        {
            let cost = tf(
                "×{0}, {1} ms in all, the longest {2} ms",
                &[times.to_string(), total.to_string(), worst.to_string()],
            );
            let share = total as f32 / whole.max(1) as f32;
            parts.push(
                column![
                    line_text(cause_name(name), theme.text),
                    text(cost).size(13).color(theme.secondary),
                    bar(share, theme.accent, theme.sunken),
                ]
                .spacing(4)
                .into(),
            );
        }
        if !causes.is_empty() {
            parts.push(form::note(
                theme,
                tr(
                    "Waiting for the graphics card is often the screen's own pace and nothing slow. Unexplained is time that none of the window's own work took, often another program's.",
                ),
            ));
        }
        let button = |label, does| action(theme, label, Kind::Plain, Some(message(does))).small();
        parts.push(form::buttons([
            button(tr("Copy report"), Event::CopySlow).into(),
            button(tr("Delete"), Event::DeleteSlow).into(),
        ]));
        form::group(parts)
    }
}

fn counts(day: &Day) -> String {
    tf(
        "Late: {0}% of {1} frames. Stuck: {2}. The longest: {3} ms.",
        &[
            format!("{:.1}", day.late_share()),
            day.frames.to_string(),
            day.stuck.to_string(),
            day.worst.to_string(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cause_shows_in_words_and_a_messages_kind_as_it_is() {
        assert_eq!(cause_name("Drawing"), tr("Drawing"));
        for name in crate::perf::PARTS
            .iter()
            .map(|(_, name)| *name)
            .chain(Step::ALL.into_iter().map(Step::name))
            .chain([
                slow_frames::ELSE,
                slow_frames::OTHERS,
                slow_frames::PROCESSOR,
            ])
        {
            assert!(backcord_iced_kit::i18n::known(name), "{name}");
        }
        assert_eq!(cause_name("Another version's"), "Another version's");
        let kind = format!("{}Timeline", slow_frames::MESSAGE);
        assert_eq!(cause_name(&kind), format!("{} (Timeline)", tr("A message")));
    }
}
