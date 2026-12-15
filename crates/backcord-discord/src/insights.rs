//! Server Insights: what Discord's client shows those with View Server
//! Insights about a server, read from `/guilds/{id}/analytics/...` over
//! the last 28 days, a day at a time (`interval=1`). Each of its four
//! tabs reads a few of those lists ([`sources`]) and turns them into
//! charts of a figure by day and tables of a figure by channel, source or
//! country ([`read`]), which BACKCORD only shows: nothing here changes the
//! server. See "Server Insights" in docs/discord/server-settings.md.

use serde_json::Value;

/// How many days back a tab reads.
pub const DAYS: i64 = 28;

/// The rows a table keeps, its largest first.
const TOP: usize = 20;

/// Server Insights' tabs, in Discord's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Overview,
    Growth,
    Engagement,
    Audience,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Overview, Tab::Growth, Tab::Engagement, Tab::Audience];

    /// Its name, as the tab shows it (in English, which the window
    /// translates).
    pub fn name(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Growth => "Growth",
            Tab::Engagement => "Engagement",
            Tab::Audience => "Audience",
        }
    }
}

/// How a chart's days come to the figure shown over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    /// Every day's added up: joins, messages.
    Total,
    /// The newest day's: the members there are now.
    Last,
    /// A day's on average: visitors, a share.
    Mean,
}

/// A figure by day: its title, whether it's a share (in percent), how
/// the days come to the figure over it, and the days, oldest first, as
/// `YYYY-MM-DD` and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub title: &'static str,
    pub percent: bool,
    pub figure: Figure,
    pub days: Vec<(String, f64)>,
}

impl Chart {
    /// The figure over the chart, if it has days.
    pub fn value(&self) -> Option<f64> {
        let values = self.days.iter().map(|(_, value)| *value);
        match self.figure {
            _ if self.days.is_empty() => None,
            Figure::Total => Some(values.sum()),
            Figure::Last => self.days.last().map(|(_, value)| *value),
            Figure::Mean => Some(values.sum::<f64>() / self.days.len() as f64),
        }
    }
}

/// Figures by something else than the day: a channel, a way of joining, a
/// country. `columns` names the label's column and then each figure's.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub title: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<(String, Vec<f64>)>,
}

/// A tab as read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Insights {
    pub tab: Tab,
    pub charts: Vec<Chart>,
    pub tables: Vec<Table>,
}

// Figures are Discord's counts and shares, never NaN.
impl Eq for Insights {}

/// How a table folds a figure over the days it has.
#[derive(Clone, Copy, Debug)]
enum Fold {
    Sum,
    /// The busiest day's.
    Max,
}

/// What a list becomes.
#[derive(Debug)]
enum Use {
    /// A chart of one field.
    Chart {
        title: &'static str,
        field: &'static str,
        percent: bool,
        figure: Figure,
    },
    /// A table by `label` (`fallback` where it's missing), its columns
    /// each a field folded over the days; with `latest`, only the newest
    /// day's rows count (a share of the members as they are now); with
    /// `ranked`, the largest first, else in Discord's order.
    Table {
        title: &'static str,
        label: (&'static str, &'static str),
        fallback: &'static str,
        columns: &'static [(&'static str, &'static str, Fold)],
        latest: bool,
        ranked: bool,
    },
    /// A table whose rows are fields of each day, added up: how people
    /// joined.
    Fields {
        title: &'static str,
        columns: [&'static str; 2],
        rows: &'static [(&'static str, &'static str)],
    },
}

/// A list a tab reads, by its path under `/guilds/{id}/analytics/`, and
/// what it becomes.
#[derive(Debug)]
pub struct Source {
    pub path: &'static str,
    uses: &'static [Use],
}

const NEW_MEMBERS: Source = Source {
    path: "growth-activation/overview",
    uses: &[
        Use::Chart {
            title: "New members",
            field: "new_members",
            percent: false,
            figure: Figure::Total,
        },
        Use::Chart {
            title: "New members who talked",
            field: "new_communicators",
            percent: false,
            figure: Figure::Total,
        },
    ],
};

const ENGAGEMENT: Source = Source {
    path: "engagement/overview",
    uses: &[
        Use::Chart {
            title: "Visitors a day",
            field: "visitors",
            percent: false,
            figure: Figure::Mean,
        },
        Use::Chart {
            title: "Members who talked a day",
            field: "communicators",
            percent: false,
            figure: Figure::Mean,
        },
        Use::Chart {
            title: "Messages",
            field: "messages",
            percent: false,
            figure: Figure::Total,
        },
        Use::Chart {
            title: "Minutes in voice",
            field: "speaking_minutes",
            percent: false,
            figure: Figure::Total,
        },
    ],
};

const GROWTH: &[Source] = &[
    Source {
        path: "growth-activation/membership",
        uses: &[Use::Chart {
            title: "Members",
            field: "total_membership",
            percent: false,
            figure: Figure::Last,
        }],
    },
    Source {
        path: "growth-activation/joins",
        uses: &[Use::Chart {
            title: "Joins",
            field: "joins",
            percent: false,
            figure: Figure::Total,
        }],
    },
    Source {
        path: "growth-activation/retention",
        uses: &[Use::Chart {
            title: "New members who stayed",
            field: "pct_retained",
            percent: true,
            figure: Figure::Mean,
        }],
    },
    Source {
        path: "growth-activation/joins-by-source",
        uses: &[Use::Fields {
            title: "How people joined",
            columns: ["Source", "Joins"],
            rows: &[
                ("Invites", "invites"),
                ("Server Discovery", "discovery_joins"),
                ("Vanity URL", "vanity_joins"),
                ("Student Hubs", "hubs_joins"),
                ("Bots", "bot_joins"),
                ("Integrations", "integration_joins"),
                ("Other", "other_joins"),
            ],
        }],
    },
    Source {
        path: "growth-activation/joins-by-invite-link",
        uses: &[Use::Table {
            title: "Joins by invite",
            label: ("Invite", "invite_link"),
            fallback: "invite_link",
            columns: &[("Joins", "joins", Fold::Sum)],
            latest: false,
            ranked: true,
        }],
    },
    Source {
        path: "growth-activation/leavers",
        uses: &[Use::Table {
            title: "Leavers by days in the server",
            label: ("Days in the server", "days_in_guild"),
            fallback: "days_in_guild",
            columns: &[("Leavers", "leavers", Fold::Sum)],
            latest: false,
            ranked: false,
        }],
    },
];

const ENGAGEMENT_TAB: &[Source] = &[
    Source {
        path: "engagement/base",
        uses: &[
            Use::Chart {
                title: "Visitors who talked",
                field: "pct_communicators",
                percent: true,
                figure: Figure::Mean,
            },
            Use::Chart {
                title: "Messages per member who talked",
                field: "messages_per_communicator",
                percent: false,
                figure: Figure::Mean,
            },
        ],
    },
    Source {
        path: "engagement/text-channels",
        uses: &[Use::Table {
            title: "Text channels",
            label: ("Channel", "channel_name"),
            fallback: "channel_id",
            columns: &[
                ("Messages", "messages_sent", Fold::Sum),
                ("Most who talked in a day", "communicators", Fold::Max),
            ],
            latest: false,
            ranked: true,
        }],
    },
    Source {
        path: "engagement/voice-channels",
        uses: &[Use::Table {
            title: "Voice channels",
            label: ("Channel", "channel_name"),
            fallback: "channel_id",
            columns: &[
                ("Most who joined in a day", "participators", Fold::Max),
                ("Most who talked in a day", "communicators", Fold::Max),
            ],
            latest: false,
            ranked: true,
        }],
    },
    Source {
        path: "engagement/muters",
        uses: &[Use::Table {
            title: "Members who muted the server, by days in it",
            label: ("Days in the server", "days_in_guild"),
            fallback: "days_in_guild",
            columns: &[("Muted", "muters", Fold::Sum)],
            latest: false,
            ranked: false,
        }],
    },
];

const AUDIENCE: &[Source] = &[
    Source {
        path: "audience/participators-by-platform",
        uses: &[Use::Table {
            title: "Platforms",
            label: ("Platform", "platform"),
            fallback: "platform",
            columns: &[("Members", "participators", Fold::Sum)],
            latest: true,
            ranked: true,
        }],
    },
    Source {
        path: "audience/participators-by-reg-country",
        uses: &[Use::Table {
            title: "Countries",
            label: ("Country", "country_code"),
            fallback: "country_code",
            columns: &[("Members", "participators", Fold::Sum)],
            latest: true,
            ranked: true,
        }],
    },
    Source {
        path: "audience/new-members-by-discord-tenure",
        uses: &[Use::Table {
            title: "New members by time on Discord",
            label: ("Time on Discord", "tenure"),
            fallback: "tenure",
            columns: &[("New members", "new_members", Fold::Sum)],
            latest: false,
            ranked: false,
        }],
    },
    Source {
        path: "audience/participators-by-guild-tenure",
        uses: &[Use::Table {
            title: "Members by time in the server",
            label: ("Time in the server", "tenure"),
            fallback: "tenure",
            columns: &[("Members", "participators", Fold::Sum)],
            latest: true,
            ranked: false,
        }],
    },
];

/// The lists `tab` reads, in the order [`read`] takes their answers.
pub fn sources(tab: Tab) -> &'static [Source] {
    const OVERVIEW: &[Source] = &[NEW_MEMBERS, ENGAGEMENT];
    match tab {
        Tab::Overview => OVERVIEW,
        Tab::Growth => GROWTH,
        Tab::Engagement => ENGAGEMENT_TAB,
        Tab::Audience => AUDIENCE,
    }
}

/// The query of a list: the last [`DAYS`] up to `now`, by day.
pub fn query(now: chrono::DateTime<chrono::Utc>) -> String {
    let start = now - chrono::Duration::days(DAYS);
    let iso =
        |at: chrono::DateTime<chrono::Utc>| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    format!("start={}&end={}&interval=1", iso(start), iso(now))
}

/// `tab` from Discord's answers to its [`sources`], in their order; a
/// list that didn't come (`Null`) leaves its charts and tables empty.
pub fn read(tab: Tab, answers: &[Value]) -> Insights {
    let mut insights = Insights {
        tab,
        ..Insights::default()
    };
    for (source, answer) in sources(tab).iter().zip(answers) {
        let rows: Vec<&Value> = answer.as_array().into_iter().flatten().collect();
        for used in source.uses {
            match used {
                Use::Chart {
                    title,
                    field,
                    percent,
                    figure,
                } => insights
                    .charts
                    .push(chart(&rows, title, field, *percent, *figure)),
                Use::Table {
                    title,
                    label,
                    fallback,
                    columns,
                    latest,
                    ranked,
                } => insights.tables.push(table(
                    &rows, title, *label, fallback, columns, *latest, *ranked,
                )),
                Use::Fields {
                    title,
                    columns,
                    rows: fields,
                } => insights.tables.push(Table {
                    title,
                    columns: columns.to_vec(),
                    rows: fields
                        .iter()
                        .map(|(name, field)| {
                            let sum = rows.iter().filter_map(|row| number(row, field)).sum();
                            ((*name).to_owned(), vec![sum])
                        })
                        .filter(|(_, sum)| sum[0] > 0.0)
                        .collect(),
                }),
            }
        }
    }
    insights
}

/// A row's day, as `YYYY-MM-DD`.
fn day(row: &Value) -> Option<&str> {
    row.get("day_pt")?.as_str()?.get(..10)
}

fn number(row: &Value, field: &str) -> Option<f64> {
    match row.get(field)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn chart(
    rows: &[&Value],
    title: &'static str,
    field: &str,
    percent: bool,
    figure: Figure,
) -> Chart {
    let mut days: Vec<(String, f64)> = Vec::new();
    for row in rows {
        let (Some(day), Some(value)) = (day(row), number(row, field)) else {
            continue;
        };
        match days.iter_mut().find(|(known, _)| known == day) {
            Some((_, sum)) => *sum += value,
            None => days.push((day.to_owned(), value)),
        }
    }
    days.sort_by(|a, b| a.0.cmp(&b.0));
    // A share comes as a fraction or already in percent.
    if percent && days.iter().all(|(_, value)| *value <= 1.0) {
        for (_, value) in &mut days {
            *value *= 100.0;
        }
    }
    Chart {
        title,
        percent,
        figure,
        days,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "a table's parts, each of the Use it's read from"
)]
fn table(
    rows: &[&Value],
    title: &'static str,
    (heading, label): (&'static str, &'static str),
    fallback: &str,
    columns: &[(&'static str, &'static str, Fold)],
    latest: bool,
    ranked: bool,
) -> Table {
    let newest = rows.iter().filter_map(|row| day(row)).max();
    let mut found: Vec<(String, Vec<f64>)> = Vec::new();
    for row in rows {
        if latest && day(row) != newest {
            continue;
        }
        let name = [label, fallback]
            .into_iter()
            .find_map(|field| match row.get(field)? {
                Value::String(text) if !text.is_empty() => Some(text.clone()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| "?".to_owned());
        let values: Vec<f64> = columns
            .iter()
            .map(|(_, field, _)| number(row, field).unwrap_or(0.0))
            .collect();
        match found.iter_mut().find(|(known, _)| *known == name) {
            Some((_, sums)) => {
                for ((sum, value), (_, _, fold)) in sums.iter_mut().zip(values).zip(columns) {
                    match fold {
                        Fold::Sum => *sum += value,
                        Fold::Max => *sum = sum.max(value),
                    }
                }
            }
            None => found.push((name, values)),
        }
    }
    if ranked {
        found.sort_by(|a, b| b.1[0].total_cmp(&a.1[0]));
        found.truncate(TOP);
    }
    Table {
        title,
        columns: std::iter::once(heading)
            .chain(columns.iter().map(|(name, ..)| *name))
            .collect(),
        rows: found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_overview_charts_each_figure_by_day() {
        let growth = json!([
            {"day_pt": "2026-12-02T00:00:00", "new_members": 4, "new_communicators": 1},
            {"day_pt": "2026-12-01T00:00:00", "new_members": 2, "new_communicators": 0},
        ]);
        let engagement = json!([
            {"day_pt": "2026-12-01T00:00:00", "visitors": 10, "communicators": 3, "messages": 40, "speaking_minutes": 5},
            {"day_pt": "2026-12-02T00:00:00", "visitors": 20, "communicators": 5, "messages": 60, "speaking_minutes": 0},
        ]);
        let read = read(Tab::Overview, &[growth, engagement]);
        let titles: Vec<&str> = read.charts.iter().map(|chart| chart.title).collect();
        assert_eq!(
            titles,
            [
                "New members",
                "New members who talked",
                "Visitors a day",
                "Members who talked a day",
                "Messages",
                "Minutes in voice"
            ]
        );
        assert_eq!(
            read.charts[0].days,
            [
                ("2026-12-01".to_owned(), 2.0),
                ("2026-12-02".to_owned(), 4.0)
            ]
        );
        assert_eq!(read.charts[0].value(), Some(6.0));
        assert_eq!(
            read.charts[2].value(),
            Some(15.0),
            "visitors a day, on average"
        );
        assert_eq!(read.charts[4].value(), Some(100.0));
    }

    #[test]
    fn growths_tables_add_up_the_days_and_rank_the_invites() {
        let none = Value::Null;
        let retention = json!([
            {"day_pt": "2026-12-01T00:00:00", "new_members": 4, "pct_retained": 0.5},
        ]);
        let sources = json!([
            {"day_pt": "2026-12-01T00:00:00", "invites": 3, "discovery_joins": 1, "vanity_joins": 0},
            {"day_pt": "2026-12-02T00:00:00", "invites": 2, "discovery_joins": 0, "vanity_joins": 0},
        ]);
        let invites = json!([
            {"day_pt": "2026-12-01T00:00:00", "invite_link": "abc", "joins": 1},
            {"day_pt": "2026-12-02T00:00:00", "invite_link": "xyz", "joins": 3},
            {"day_pt": "2026-12-02T00:00:00", "invite_link": "abc", "joins": 1},
        ]);
        let leavers = json!([
            {"day_pt": "2026-12-01T00:00:00", "days_in_guild": "0-1", "leavers": 2},
            {"day_pt": "2026-12-01T00:00:00", "days_in_guild": "30+", "leavers": 1},
        ]);
        let read = read(
            Tab::Growth,
            &[none.clone(), none, retention, sources, invites, leavers],
        );
        assert!(read.charts[0].days.is_empty(), "membership didn't come");
        assert_eq!(read.charts[2].value(), Some(50.0), "a share in percent");
        assert_eq!(
            read.tables[0].rows,
            [
                ("Invites".to_owned(), vec![5.0]),
                ("Server Discovery".to_owned(), vec![1.0])
            ]
        );
        assert_eq!(
            read.tables[1].rows,
            [("xyz".to_owned(), vec![3.0]), ("abc".to_owned(), vec![2.0])]
        );
        assert_eq!(read.tables[2].columns, ["Days in the server", "Leavers"]);
        assert_eq!(read.tables[2].rows[0], ("0-1".to_owned(), vec![2.0]));
    }

    #[test]
    fn a_channels_busiest_day_and_the_audience_as_it_is_now() {
        let text = json!([
            {"day_pt": "2026-12-01T00:00:00", "channel_id": "5", "channel_name": "general", "messages_sent": 10, "communicators": 4},
            {"day_pt": "2026-12-02T00:00:00", "channel_id": "5", "channel_name": "general", "messages_sent": 5, "communicators": 6},
            {"day_pt": "2026-12-02T00:00:00", "channel_id": "6", "messages_sent": 50, "communicators": 1},
        ]);
        let read_engagement = read(Tab::Engagement, &[Value::Null, text]);
        assert_eq!(
            read_engagement.tables[0].rows,
            [
                ("6".to_owned(), vec![50.0, 1.0]),
                ("general".to_owned(), vec![15.0, 6.0])
            ]
        );
        let platforms = json!([
            {"day_pt": "2026-11-30", "platform": "desktop", "participators": 99},
            {"day_pt": "2026-12-01", "platform": "desktop", "participators": 7},
            {"day_pt": "2026-12-01", "platform": "mobile", "participators": 9},
        ]);
        let audience = read(Tab::Audience, &[platforms]);
        assert_eq!(
            audience.tables[0].rows,
            [
                ("mobile".to_owned(), vec![9.0]),
                ("desktop".to_owned(), vec![7.0])
            ]
        );
    }

    #[test]
    fn the_query_asks_for_the_last_four_weeks_by_day() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-29T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(
            query(now),
            "start=2026-12-01T10:00:00Z&end=2026-12-29T10:00:00Z&interval=1"
        );
    }
}
