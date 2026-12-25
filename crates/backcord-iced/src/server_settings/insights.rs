//! Server Insights, read-only: its tabs, then the open tab's charts, each
//! a figure over the last four weeks with how it moved and a bar a day,
//! whose tooltip says that day's figure, and its tables of
//! figures by channel, way of joining or country. Every word wraps inside
//! its card, a channel's long name too.

use backcord_core::{
    application::{InsightsInput, InsightsPage},
    chat::{InsightsChart, InsightsFigure, InsightsTab, InsightsTable},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::View;
use super::{Event as Settings, message};
use crate::{
    app::Message,
    controls::{Kind, action, tip},
    fonts::{BOLD, SEMIBOLD},
    form,
    pictures::Icon,
    style::rounded,
};

/// A chart's bars at their tallest.
const BARS: f32 = 96.0;
/// A chart of fewer days than this says no trend: two weeks to compare.
const TREND_DAYS: usize = 14;

fn insights(input: InsightsInput) -> Message {
    message(Settings::Insights(input))
}

fn words<'a>(words: impl text::IntoFragment<'a>, size: u32, color: iced::Color) -> text::Text<'a> {
    text(words)
        .size(size)
        .color(color)
        .wrapping(text::Wrapping::WordOrGlyph)
}

/// A figure as it shows: a whole number as it is, a share in percent, a
/// mean with one decimal.
pub(crate) fn figure(value: f64, percent: bool) -> String {
    if percent {
        format!("{value:.1}%")
    } else if value.fract().abs() < 0.05 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

/// How the later half of the days compares with the earlier, in percent;
/// none with too few days, or nothing to compare with.
fn trend(days: &[(String, f64)]) -> Option<f64> {
    if days.len() < TREND_DAYS {
        return None;
    }
    let mean = |days: &[(String, f64)]| {
        days.iter().map(|(_, value)| value).sum::<f64>() / days.len() as f64
    };
    let (before, after) = days.split_at(days.len() / 2);
    let (before, after) = (mean(before), mean(after));
    (before > 0.0).then(|| (after - before) / before * 100.0)
}

impl<'a> View<'a> {
    /// The tabs, then the open tab as read, or why it couldn't be.
    pub(super) fn insights_page(self, page: &'a InsightsPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // The tabs, whose names wrap in their buttons in a narrow window
        // rather than leave them.
        let mut tabs = row![].spacing(form::TIGHT);
        for tab in InsightsTab::ALL {
            let (ground, lit, ink) = if tab == page.tab {
                (theme.accent, theme.accent_hover, theme.on_accent)
            } else {
                (theme.button_default, theme.button_default_hover, theme.text)
            };
            tabs = tabs.push(crate::widgets::press::key_row(
                tr(tab.name()),
                crate::widgets::press::Role::Option {
                    chosen: tab == page.tab,
                },
                theme.accent,
                Some(insights(InsightsInput::Tab(tab))),
                button(words(tr(tab.name()), 14, ink).font(BOLD))
                    .padding([8, 14])
                    .on_press(insights(InsightsInput::Tab(tab)))
                    .style(move |_, status| button::Style {
                        background:
                            Some(
                                if matches!(
                                    status,
                                    button::Status::Hovered | button::Status::Pressed
                                ) {
                                    lit
                                } else {
                                    ground
                                }
                                .into(),
                            ),
                        text_color: ink,
                        border: iced::Border::default().rounded(6),
                        ..button::Style::default()
                    }),
            ));
        }
        let mut parts = column![
            form::headline(theme, tr("Server Insights")),
            form::note(
                theme,
                tr("How your server grew and was used over the last four weeks, as Discord counts it."),
            ),
            tabs.wrap().vertical_spacing(form::TIGHT),
        ]
        .spacing(form::GAP);
        if let Some(error) = &page.error {
            return parts
                .push(form::error(theme, t(error.clone())))
                .push(action(
                    theme,
                    tr("Reload"),
                    Kind::Plain,
                    Some(insights(InsightsInput::Reload)),
                ))
                .into();
        }
        let Some(shown) = page.shown() else {
            return parts.push(form::coming(theme, tr("Loading..."))).into();
        };
        if shown.charts.iter().all(|chart| chart.days.is_empty())
            && shown.tables.iter().all(|table| table.rows.is_empty())
        {
            parts = parts.push(form::note(
                theme,
                tr("Discord has no figures for these weeks yet."),
            ));
        }
        for chart in &shown.charts {
            parts = parts.push(self.chart(chart));
        }
        for table in &shown.tables {
            parts = parts.push(self.table(table));
        }
        parts.into()
    }

    /// A figure, what it is, and a bar a day under it, its first and last
    /// day at its ends.
    fn chart(self, chart: &'a InsightsChart) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let value = chart.value();
        let caption = match chart.figure {
            InsightsFigure::Total => tr("in all"),
            InsightsFigure::Last => tr("now"),
            InsightsFigure::Mean => tr("a day on average"),
        };
        let mut card = column![words(tr(chart.title), 16, theme.text).font(SEMIBOLD)].spacing(6);
        let Some(value) = value else {
            card = card.push(words(tr("No figures for these days."), 14, theme.muted));
            return self.card(card);
        };
        card = card.push(
            row![
                words(figure(value, chart.percent), 24, theme.text).font(BOLD),
                container(words(caption, 12, theme.secondary)).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::End),
        );
        if let Some(moved) = trend(&chart.days) {
            let (icon, ink) = if moved < 0.0 {
                (Icon::ChevronDown, theme.danger)
            } else {
                (Icon::ChevronUp, crate::style::good(theme))
            };
            card = card.push(
                row![
                    self.cx.look.glyph(icon, 14, ink),
                    words(format!("{:.0}%", moved.abs()), 12, ink).font(SEMIBOLD),
                    container(words(tr("against the two weeks before"), 12, theme.muted))
                        .width(Length::Fill),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        let top = chart
            .days
            .iter()
            .map(|(_, value)| *value)
            .fold(0.0_f64, f64::max);
        let ink = theme.link;
        let mut bars = row![].spacing(2).align_y(Alignment::End).height(BARS);
        for (date, day) in &chart.days {
            let tall = if top > 0.0 {
                (day / top) as f32 * BARS
            } else {
                0.0
            };
            let bar = container(Space::new())
                .width(Length::Fill)
                .height(tall.max(2.0))
                .style(move |_| rounded(ink, 2));
            let said = tip(theme, format!("{date}: {}", figure(*day, chart.percent)));
            bars = bars.push(
                container(tooltip(bar, said, tooltip::Position::Top)).width(Length::FillPortion(1)),
            );
        }
        let first = chart
            .days
            .first()
            .map(|(day, _)| day.as_str())
            .unwrap_or("");
        let last = chart.days.last().map(|(day, _)| day.as_str()).unwrap_or("");
        card = card.push(bars).push(
            row![
                container(words(first, 12, theme.muted)).width(Length::Fill),
                words(last, 12, theme.muted).align_x(iced::alignment::Horizontal::Right),
            ]
            .spacing(8),
        );
        self.card(card)
    }

    /// A table: its title, its columns' names, then its rows, the label
    /// wrapping beside its figures.
    fn table(self, table: &'a InsightsTable) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut card = column![words(tr(table.title), 16, theme.text).font(SEMIBOLD)].spacing(8);
        if table.rows.is_empty() {
            card = card.push(words(tr("No figures for these days."), 14, theme.muted));
            return self.card(card);
        }
        let line = |cells: Vec<Element<'a, Message>>| {
            let mut line = row![].spacing(8).align_y(Alignment::Start);
            for (at, cell) in cells.into_iter().enumerate() {
                let portion = if at == 0 { 2 } else { 1 };
                line = line.push(container(cell).width(Length::FillPortion(portion)));
            }
            line
        };
        card = card.push(line(
            table
                .columns
                .iter()
                .map(|name| words(tr(name), 12, theme.secondary).font(BOLD).into())
                .collect(),
        ));
        for (label, values) in &table.rows {
            let mut cells: Vec<Element<'a, Message>> =
                vec![words(t(label.clone()), 14, theme.text).into()];
            cells.extend(
                values
                    .iter()
                    .map(|value| words(figure(*value, false), 14, theme.text).into()),
            );
            card = card.push(line(cells));
        }
        self.card(card)
    }

    fn card(self, content: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
        let sunken = self.cx.look.theme.sunken;
        container(content)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }
}
