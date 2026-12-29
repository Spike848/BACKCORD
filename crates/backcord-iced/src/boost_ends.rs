//! Until when each of this account's Server Boosts lasts, in words, and the
//! notice that one is about to end: at seven days and at one day before,
//! once each, however often BACKCORD restarts (`Layout::boost_warned`). A
//! boost that renews ends nothing, and nobody is told of it. For that the
//! boosts are read once after each connection; between that and the next
//! notice nothing runs but one timer, which wakes no more than itself once
//! an hour, as a computer that slept is late, and none with nothing ending.

use std::collections::HashMap;
use std::time::Duration;

use backcord_core::{
    application::{Action, AppState, InventoryInput},
    chat::{Alert, BoostSlot, BoostTerm, PowerUp},
    clock,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Subscription, Task,
    futures::{SinkExt as _, Stream},
};

use crate::app::{App, Message};

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
/// How many days before its end a boost is told of, the nearest first.
const BEFORE: [u8; 2] = [1, 7];
/// How long after connecting the boosts are read, out of the start's way.
const SETTLED: Duration = Duration::from_secs(20);
/// The longest the timer sleeps at once, and how long a read that failed
/// waits for another.
const AT_MOST: Duration = Duration::from_secs(3600);

/// The last notice given of a boost: the end it told of, in Unix
/// milliseconds, and how many days before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Told {
    pub ends: u64,
    pub days: u8,
}

pub type Warned = HashMap<String, Told>;

/// A day, as the pages write it.
fn day(at: u64) -> String {
    t(clock::profile_day(at / 1000))
}

/// How long is left until `at`: days, then hours. A minute short of one
/// counts as it, so twelve days just begun aren't eleven.
fn left(at: u64, now: u64) -> String {
    let left = at.saturating_sub(now) + 60_000;
    match (left / DAY, left / HOUR) {
        (0, 0) => tr("less than an hour").to_owned(),
        (0, 1) => tr("1 hour").to_owned(),
        (0, hours) => tf("{} hours", &[hours.to_string()]),
        (1, _) => tr("1 day").to_owned(),
        (days, _) => tf("{} days", &[days.to_string()]),
    }
}

/// Until when a boost lasts: when it renews, ends or is paid until, and how
/// long that is; or that Discord doesn't say.
pub fn term_words(slot: &BoostSlot, now: u64) -> String {
    let words = |at: u64| [day(at), left(at, now)];
    match slot.term {
        BoostTerm::Renews(at) if at > now => tf("Renews on {} (in {})", &words(at)),
        BoostTerm::Ends(at) if at > now => tf("Ends on {} (in {})", &words(at)),
        BoostTerm::Paid(at) if at > now => tf(
            "Paid until {} ({} left). No payment method renews it.",
            &words(at),
        ),
        BoostTerm::Renews(at) => tf("Renews on {}", &[day(at)]),
        BoostTerm::Ends(at) | BoostTerm::Paid(at) => tf("Ended on {}", &[day(at)]),
        BoostTerm::Unknown if slot.canceled => tr("Discord doesn't say when it ends.").to_owned(),
        BoostTerm::Unknown => tr("Discord doesn't say when it renews or ends.").to_owned(),
    }
}

/// From when a boost can move to another server; none for an unused one
/// that can go anywhere.
pub fn move_words(slot: &BoostSlot, now: u64) -> Option<String> {
    match slot.cooldown.filter(|_| slot.cooling(now)) {
        Some(from) => Some(tf(
            "Free to move from {} (in {})",
            &[day(from), left(from, now)],
        )),
        None => slot
            .server
            .is_some()
            .then(|| tr("Free to move now").to_owned()),
    }
}

/// A power-up, by its name when Discord gives it, and until when it's valid.
pub fn power_up_words(power_up: &PowerUp, now: u64) -> String {
    let name = power_up.name.as_deref().unwrap_or(tr("A power-up"));
    tf(
        "{}: valid until {} ({} left)",
        &[
            name.to_owned(),
            day(power_up.ends),
            left(power_up.ends, now),
        ],
    )
}

/// What ends: a boost, one paid until then with nothing to renew it, or a
/// power-up, by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Ends,
    Paid,
    PowerUp(Option<String>),
}

/// Something about to end, and the name of the server it's on.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ending {
    id: String,
    ends: u64,
    kind: Kind,
    server: Option<String>,
}

/// This account's boosts that end rather than renew, and the power-ups with
/// an end of the servers whose boosts were opened.
fn endings(state: &AppState) -> Vec<Ending> {
    let name = |server: &str| {
        let found = state.servers.iter().find(|found| found.id == server);
        found.map_or_else(|| "Unknown Server".to_owned(), |found| found.name.clone())
    };
    let boosts = state.inventory.boosts.value.iter().flatten();
    let boosts = boosts.filter_map(|slot| {
        let (kind, ends) = match slot.term {
            BoostTerm::Ends(ends) => (Kind::Ends, ends),
            BoostTerm::Paid(ends) => (Kind::Paid, ends),
            BoostTerm::Renews(_) | BoostTerm::Unknown => return None,
        };
        Some(Ending {
            id: slot.id.clone(),
            ends,
            kind,
            server: slot.server.as_deref().map(name),
        })
    });
    let power_ups = state.inventory.power_ups.iter().map(|one| Ending {
        id: one.id.clone(),
        ends: one.ends,
        kind: Kind::PowerUp(one.name.clone()),
        server: Some(name(&one.server)),
    });
    boosts.chain(power_ups).collect()
}

/// The notice to give now of what ends at `ends`, by its days before: the
/// nearest alone, with BACKCORD closed through both; none once it was given,
/// or it ended.
fn due(told: Option<&Told>, ends: u64, now: u64) -> Option<u8> {
    let left = ends.checked_sub(now).filter(|left| *left > 0)?;
    let days = BEFORE
        .into_iter()
        .find(|days| left <= u64::from(*days) * DAY)?;
    // The same end may come a little off; one that moved is another end.
    let given = told.is_some_and(|told| told.ends.abs_diff(ends) < DAY && told.days <= days);
    (!given).then_some(days)
}

/// When the next notice of it is, now or to come.
fn next(told: Option<&Told>, ends: u64, now: u64) -> Option<u64> {
    let before = |days: u8| ends.saturating_sub(u64::from(days) * DAY);
    if let Some(days) = due(told, ends, now) {
        return Some(before(days));
    }
    BEFORE
        .into_iter()
        .rev()
        .map(before)
        .find(|moment| *moment > now)
}

/// What the timer waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Wait {
    /// To read the boosts, just connected.
    Read,
    /// To read them again, as Discord didn't answer.
    Again,
    /// The next notice, in Unix milliseconds.
    Until(u64),
}

impl Wait {
    fn left(self, now: u64) -> Duration {
        match self {
            Self::Read => SETTLED,
            Self::Again => AT_MOST,
            Self::Until(at) => Duration::from_millis(at.saturating_sub(now)),
        }
    }
}

/// Whether a notice can show now. What holds it back (App Lock, Do Not
/// Disturb, Focus Mode, Stream Proof, a shared screen) only puts it off.
fn warns(app: &App) -> bool {
    let (prefs, state) = (&app.layout.prefs, app.client.state());
    prefs.boost_ending.unwrap_or(true)
        && state.discord_online
        && !state.preview
        && !crate::chatwin::is_child()
        && !app.lock.locked
        && !prefs.focus_mode
        && !app.stream_proof.active
        && !state.do_not_disturb()
        && !app.sharing_screen()
}

fn wait(app: &App) -> Option<Wait> {
    if !warns(app) {
        return None;
    }
    let state = app.client.state();
    let inventory = &state.inventory;
    if inventory.boosts.loading {
        return None;
    }
    if inventory.boosts.error.is_some() {
        return Some(Wait::Again);
    }
    if inventory.boosts_read == 0 {
        return Some(Wait::Read);
    }
    let now = clock::now_ms();
    let told = &app.layout.boost_warned;
    endings(state)
        .iter()
        .filter_map(|one| next(told.get(&one.id), one.ends, now))
        .min()
        .map(Wait::Until)
}

/// The timer to the next notice, or to reading the boosts.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let wait = wait(app)?;
    Some(
        Subscription::run_with(wait, |wait| waits(*wait))
            .map(|()| Message::Boosts(crate::boosts_page::Event::Ending)),
    )
}

/// Says so once what `wait` waits for has come, and again each hour while
/// it's still to do (Quiet Hours hide notices).
fn waits(wait: Wait) -> impl Stream<Item = ()> {
    iced::stream::channel(1, async move |mut out| {
        // Slept in steps, by the clock: a computer that slept isn't late by
        // more than one.
        loop {
            let left = wait.left(clock::now_ms());
            tokio::time::sleep(left.min(AT_MOST)).await;
            let came = !matches!(wait, Wait::Until(at) if at > clock::now_ms());
            if came {
                if out.send(()).await.is_err() {
                    return;
                }
                tokio::time::sleep(AT_MOST).await;
            }
        }
    })
}

/// What the timer waited for came: the boosts are read, or the notices due
/// are given. Before a notice, a list read over an hour ago is read again,
/// so none tells of a boost kept since.
pub fn came(app: &mut App) -> Task<Message> {
    let now = clock::now_ms();
    let read = match wait(app) {
        Some(Wait::Read | Wait::Again) => true,
        Some(Wait::Until(at)) if at <= now => {
            if crate::settings::quiet_now(&app.layout.prefs).1 {
                return Task::none();
            }
            now.saturating_sub(app.client.state().inventory.boosts_read) > HOUR
        }
        _ => return Task::none(),
    };
    if read {
        app.client
            .dispatch(Action::Inventory(InventoryInput::LoadBoosts));
        return app.sync();
    }
    let told = &mut app.layout.boost_warned;
    let mut notices: Vec<(u8, Ending, usize)> = Vec::new();
    for one in endings(app.client.state()) {
        let Some(days) = due(told.get(&one.id), one.ends, now) else {
            continue;
        };
        told.insert(
            one.id.clone(),
            Told {
                ends: one.ends,
                days,
            },
        );
        // Nitro's two boosts, on one server, end together: one notice.
        let same = notices.iter_mut().find(|(of, first, _)| {
            *of == days
                && (&first.kind, &first.server) == (&one.kind, &one.server)
                && first.ends / DAY == one.ends / DAY
        });
        match same {
            Some((_, _, count)) => *count += 1,
            None => notices.push((days, one, 1)),
        }
    }
    told.retain(|_, told| told.ends > now);
    crate::layout::store(app.client.root(), "boost_warned", &*told);
    for (days, first, count) in notices {
        app.client.notify(Alert {
            room: String::new(),
            title: title(&first.kind, days).into(),
            body: body(&first, count),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: true,
            notice: None,
            english_body: false,
        });
    }
    app.sync()
}

/// A notice's title, in English: the notification translates it.
fn title(kind: &Kind, days: u8) -> &'static str {
    match (kind, days) {
        (Kind::PowerUp(_), 1) => "Power-up ending within a day",
        (Kind::PowerUp(_), _) => "Power-up ending soon",
        (_, 1) => "Boost ending within a day",
        _ => "Boost ending soon",
    }
}

/// What a notice of `count` like `first` says, in English as its title.
fn body(first: &Ending, count: usize) -> String {
    let day = clock::profile_day(first.ends / 1000);
    let server = first.server.as_deref();
    match (&first.kind, server, count) {
        (Kind::Ends, Some(server), 1) => format!("Your Boost on {server} ends on {day}."),
        (Kind::Ends, Some(server), _) => {
            format!("{count} of your Boosts on {server} end on {day}.")
        }
        (Kind::Ends, None, 1) => format!("Your unused Boost ends on {day}."),
        (Kind::Ends, None, _) => format!("{count} of your unused Boosts end on {day}."),
        (Kind::Paid, Some(server), 1) => {
            format!("Your Boost on {server} is paid until {day}, and no payment method renews it.")
        }
        (Kind::Paid, Some(server), _) => format!(
            "{count} of your Boosts on {server} are paid until {day}, and no payment method renews them."
        ),
        (Kind::Paid, None, 1) => {
            format!("Your unused Boost is paid until {day}, and no payment method renews it.")
        }
        (Kind::Paid, None, _) => format!(
            "{count} of your unused Boosts are paid until {day}, and no payment method renews them."
        ),
        (Kind::PowerUp(name), server, _) => {
            let server = server.unwrap_or("Unknown Server");
            match name {
                Some(name) => format!("The power-up {name} on {server} is valid until {day}."),
                None => format!("A power-up on {server} is valid until {day}."),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    #[test]
    fn a_notice_comes_at_seven_days_and_at_one_once_each() {
        let ends = NOW + 10 * DAY;
        assert_eq!(due(None, ends, NOW), None);
        assert_eq!(next(None, ends, NOW), Some(NOW + 3 * DAY));
        let week = NOW + 3 * DAY;
        assert_eq!(due(None, ends, week), Some(7));
        assert_eq!(next(None, ends, week), Some(week), "now");
        let told = Told { ends, days: 7 };
        assert_eq!(due(Some(&told), ends, week + HOUR), None);
        assert_eq!(next(Some(&told), ends, week + HOUR), Some(ends - DAY));
        assert_eq!(due(Some(&told), ends, ends - DAY), Some(1));
        let told = Told { ends, days: 1 };
        assert_eq!(due(Some(&told), ends, ends - HOUR), None);
        assert_eq!(next(Some(&told), ends, ends - HOUR), None, "no timer");
        assert_eq!(due(None, ends, ends), None, "it ended");
        assert_eq!(next(None, ends, ends + DAY), None);
    }

    #[test]
    fn only_the_nearest_shows_after_both_passed_and_a_new_end_counts_anew() {
        let ends = NOW + HOUR;
        assert_eq!(due(None, ends, NOW), Some(1));
        let told = Told { ends, days: 1 };
        // Kept, then canceled a month later.
        let later = ends + 30 * DAY;
        assert_eq!(due(Some(&told), later, later - 2 * DAY), Some(7));
        assert_eq!(due(Some(&told), ends + 5, NOW), None, "the same end");
    }

    #[test]
    fn the_words_tell_renewing_ending_and_paid_apart() {
        let slot = |term, canceled| BoostSlot {
            id: "1".into(),
            server: Some("discord:1".into()),
            since: None,
            canceled,
            term,
            cooldown: None,
        };
        let at = NOW + 12 * DAY + HOUR;
        let day = day(at);
        let words = |term| term_words(&slot(term, false), NOW);
        assert_eq!(
            words(BoostTerm::Renews(at)),
            format!("Renews on {day} (in 12 days)")
        );
        assert_eq!(
            words(BoostTerm::Ends(at)),
            format!("Ends on {day} (in 12 days)")
        );
        assert_eq!(
            words(BoostTerm::Paid(at)),
            format!("Paid until {day} (12 days left). No payment method renews it.")
        );
        assert_eq!(
            words(BoostTerm::Unknown),
            "Discord doesn't say when it renews or ends."
        );
        assert_eq!(
            term_words(&slot(BoostTerm::Unknown, true), NOW),
            "Discord doesn't say when it ends."
        );
        assert_eq!(left(NOW + DAY, NOW), "1 day");
        assert_eq!(left(NOW + 23 * HOUR, NOW), "23 hours");
        assert_eq!(left(NOW + DAY - 1, NOW), "1 day");
        assert_eq!(left(NOW + HOUR, NOW), "1 hour");
        assert_eq!(left(NOW + 5, NOW), "less than an hour");
        let mut moved = slot(BoostTerm::Unknown, false);
        assert_eq!(move_words(&moved, NOW).as_deref(), Some("Free to move now"));
        moved.cooldown = Some(at);
        assert_eq!(
            move_words(&moved, NOW),
            Some(format!("Free to move from {day} (in 12 days)"))
        );
    }

    #[test]
    fn boosts_ending_together_share_a_notice() {
        let mut ending = Ending {
            id: "1".into(),
            ends: NOW,
            kind: Kind::Ends,
            server: Some("Test".into()),
        };
        let day = clock::profile_day(NOW / 1000);
        assert_eq!(
            body(&ending, 1),
            format!("Your Boost on Test ends on {day}.")
        );
        assert_eq!(
            body(&ending, 2),
            format!("2 of your Boosts on Test end on {day}.")
        );
        ending.server = None;
        assert_eq!(
            body(&ending, 1),
            format!("Your unused Boost ends on {day}.")
        );
        assert_eq!(title(&ending.kind, 7), "Boost ending soon");
        assert_eq!(title(&ending.kind, 1), "Boost ending within a day");
    }
}
