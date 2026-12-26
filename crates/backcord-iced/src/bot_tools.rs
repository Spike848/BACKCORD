//! Bot Stats and Bot API Explorer (settings/pages/inspect_tools_page.rs). Bot
//! Stats reads what BACKCORD already keeps of the account it runs as: the
//! gateway's connection and ping (backcord_discord::gateway_stats), this
//! process's memory, the servers, and the gateway's last messages as
//! DevTools' dispatcher keeps them. Bot API Explorer makes one call to
//! Discord's API with a bot's token (backcord_discord::bot_api).

use std::time::Duration;

use backcord_core::backcord_discord::{
    bot_api::{self as api, Answer},
    devtools::{self, Source},
    gateway_stats,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};
use crate::inspect_tools::Event;
use crate::settings::inspect_tools_page as plugins;

/// Bot Stats' numbers and log as last read: for the moment only.
pub const STATS: &str = "~bot_stats";
pub const LOG: &str = "~bot_log";
/// Bot API Explorer: the token, for the moment only; the method, path and
/// body, kept; the answer's line and body, for the moment only.
pub const API_TOKEN: &str = "~api_token";
pub const API_METHOD: &str = "api_method";
pub const API_PATH: &str = "api_path";
pub const API_BODY: &str = "api_body";
pub const API_SAID: &str = "~api_said";
pub const API_ANSWER: &str = "~api_answer";
/// The gateway's messages the log shows: the newest.
const LOGGED: usize = 30;
/// The most of an answer the dialog shows; Copy Answer takes it whole.
pub const SHOWN: usize = 12_000;

/// A span of time, short: 3 d 04 h, 2 h 05 min, 4 min 09 s, 12 s.
pub fn span(span: Duration) -> String {
    let seconds = span.as_secs();
    let (days, hours, minutes, seconds) = (
        seconds / 86_400,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
    );
    if days > 0 {
        format!("{days} d {hours:02} h")
    } else if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else if minutes > 0 {
        format!("{minutes} min {seconds:02} s")
    } else {
        format!("{seconds} s")
    }
}

/// Bot Stats' numbers, a line each.
pub fn stats(app: &App) -> String {
    let state = app.client.state();
    let (connected, ping) = gateway_stats::now();
    let unknown = || tr("not known yet").to_owned();
    let account = match (&state.account_name, devtools_bot()) {
        (None, _) => tr("not signed in to Discord").to_owned(),
        (Some(name), true) => t(format!("{name} (a bot)")),
        (Some(name), false) => t(format!("{name} (not a bot)")),
    };
    let lines = [
        (tr("Account"), account),
        (
            tr("Gateway connected for"),
            connected.map_or_else(unknown, span),
        ),
        (
            tr("Ping"),
            ping.map_or_else(unknown, |ping| format!("{} ms", ping.as_millis())),
        ),
        (
            tr("Memory in use"),
            devtools::memory().map_or_else(unknown, backcord_core::call_details::bytes),
        ),
        (tr("Servers"), state.servers.len().to_string()),
    ];
    lines
        .iter()
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn devtools_bot() -> bool {
    backcord_core::botlogin::active()
}

/// The gateway's newest messages, a line each, the newest first: when,
/// which way, its name and its size.
pub fn log(messages: &[devtools::Message]) -> String {
    messages
        .iter()
        .rev()
        .filter(|message| matches!(message.source, Source::Gateway | Source::GatewayOut))
        .take(LOGGED)
        .map(|message| {
            let at = chrono::DateTime::<chrono::Local>::from(message.at).format("%H:%M:%S");
            let way = if message.source == Source::Gateway {
                "←"
            } else {
                "→"
            };
            format!("{at} {way} {} ({} B)", message.name, message.bytes)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Bot Stats' clock: reads the numbers and the log again.
pub fn tick(app: &mut App) -> Task<Message> {
    let stats = stats(app);
    let log = log(&devtools::messages());
    let text = &mut app.layout.prefs.mq5_text;
    text.insert(STATS.to_owned(), stats);
    text.insert(LOG.to_owned(), log);
    Task::none()
}

/// Bot API Explorer's Send: one call, as its dialog has it.
pub fn send(app: &mut App) -> Task<Message> {
    if app.inspect_tools.api_busy {
        return Task::none();
    }
    let prefs = &app.layout.prefs;
    let written = |key: &str| plugins::text_of(prefs, key).to_owned();
    let method = match written(API_METHOD) {
        method if method.is_empty() => api::METHODS[0].to_owned(),
        method => method,
    };
    let call = api::call(
        written(API_TOKEN),
        method,
        written(API_PATH),
        written(API_BODY),
    );
    app.inspect_tools.api_busy = true;
    app.layout
        .prefs
        .mq5_text
        .insert(API_SAID.to_owned(), tr("Asking Discord...").to_owned());
    Task::perform(call, |came| Message::InspectTools(Event::ApiCame(came)))
}

/// What Discord answered, or why the call didn't go.
pub fn came(app: &mut App, came: Result<Answer, String>) -> Task<Message> {
    app.inspect_tools.api_busy = false;
    let (said, body) = match came {
        Ok(answer) => (
            format!("{} {} · {} ms", answer.status, answer.reason, answer.ms),
            answer.body,
        ),
        Err(error) => (t(error), String::new()),
    };
    let text = &mut app.layout.prefs.mq5_text;
    text.insert(API_SAID.to_owned(), said);
    text.insert(API_ANSWER.to_owned(), body);
    Task::none()
}

/// The answer's start, as the dialog shows it.
pub fn shown(answer: &str) -> &str {
    match answer.char_indices().nth(SHOWN) {
        Some((end, _)) => &answer[..end],
        None => answer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_reads_short() {
        assert_eq!(span(Duration::from_secs(12)), "12 s");
        assert_eq!(span(Duration::from_secs(249)), "4 min 09 s");
        assert_eq!(span(Duration::from_secs(7500)), "2 h 05 min");
        assert_eq!(span(Duration::from_secs(273_600)), "3 d 04 h");
    }

    #[test]
    fn the_log_lists_the_main_gateways_newest_first() {
        let message = |source, name: &str| devtools::Message {
            id: 0,
            at: std::time::SystemTime::UNIX_EPOCH,
            source,
            name: name.to_owned(),
            seq: None,
            op: None,
            bytes: 12,
            payload: None,
        };
        let log = log(&[
            message(Source::Gateway, "READY"),
            message(Source::VoiceIn, "SPEAKING"),
            message(Source::GatewayOut, "HEARTBEAT"),
        ]);
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("→ HEARTBEAT (12 B)"), "{log}");
        assert!(lines[1].ends_with("← READY (12 B)"), "{log}");
    }

    #[test]
    fn a_long_answer_shows_its_start() {
        let long = "è".repeat(SHOWN + 5);
        assert_eq!(shown(&long).chars().count(), SHOWN);
        assert_eq!(shown("short"), "short");
    }
}
