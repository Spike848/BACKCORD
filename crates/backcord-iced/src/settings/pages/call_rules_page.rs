//! The plug-ins of the "mp4" batch, each off unless turned on:
//! Call Sleep Timer, Input Mode per Channel and Unmirrored Camera.
//! Kept in layout.json as mp4_on and mp4_text, by key; what the voice ones
//! do is the window's (crate::call_rules).

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action, choices};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallRules {
    SleepTimer,
    InputModePerChannel,
    UnmirroredCamera,
    SortFriendsByDate,
    ChangeHypesquad,
    FakeConnections,
    LocalFakes,
    ForumNewFirst,
    AutomodContext,
    CallSummary,
    PauseAllButton,
}

/// Call Sleep Timer's minutes, as chosen; [SLEEP_DEFAULT] unless set.
pub const SLEEP_MINUTES: &str = "sleep_minutes";
pub const SLEEP_CHOICES: [u64; 6] = [15, 30, 45, 60, 90, 120];
pub const SLEEP_DEFAULT: u64 = 60;
/// What an input mode rule is kept under, before the id of its voice
/// channel, DM or server: "ptt" or "voice".
pub const INPUT_MODE: &str = "input_mode:";

impl CallRules {
    pub const ALL: [CallRules; 11] = [
        CallRules::SleepTimer,
        CallRules::InputModePerChannel,
        CallRules::UnmirroredCamera,
        CallRules::SortFriendsByDate,
        CallRules::ChangeHypesquad,
        CallRules::FakeConnections,
        CallRules::LocalFakes,
        CallRules::ForumNewFirst,
        CallRules::AutomodContext,
        CallRules::CallSummary,
        CallRules::PauseAllButton,
    ];

    /// Its key in mp4_on.
    pub fn key(self) -> &'static str {
        match self {
            CallRules::SleepTimer => "call_sleep_timer",
            CallRules::InputModePerChannel => "input_mode_per_channel",
            CallRules::UnmirroredCamera => "unmirrored_camera",
            CallRules::SortFriendsByDate => "sort_friends_by_date",
            CallRules::ChangeHypesquad => "change_hypesquad",
            CallRules::FakeConnections => "fake_connections",
            CallRules::LocalFakes => "local_fakes",
            CallRules::ForumNewFirst => "forum_new_first",
            CallRules::AutomodContext => "automod_context",
            CallRules::CallSummary => "call_summary",
            CallRules::PauseAllButton => "pause_all_button",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CallRules::SleepTimer => "Call Sleep Timer",
            CallRules::InputModePerChannel => "Input Mode per Channel",
            CallRules::UnmirroredCamera => "Unmirrored Camera",
            CallRules::SortFriendsByDate => "Sort Friends by Date",
            CallRules::ChangeHypesquad => "Change HypeSquad",
            CallRules::FakeConnections => "Fake Connections",
            CallRules::LocalFakes => "Local Fakes",
            CallRules::ForumNewFirst => "Forum New First",
            CallRules::AutomodContext => "AutoMod Context",
            CallRules::CallSummary => "Call Summary",
            CallRules::PauseAllButton => "Pause Everything Button",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            CallRules::SleepTimer => {
                "Leaves each call after the time you choose, from 15 to 120 minutes, and tells you a minute before."
            }
            CallRules::InputModePerChannel => {
                "Switches between push to talk and voice activity by itself as you join a voice channel, by the rule you gave that channel or its server."
            }
            CallRules::UnmirroredCamera => {
                "Shows your own camera as others see it, rather than flipped as a mirror would."
            }
            CallRules::ChangeHypesquad => {
                "Puts your account in the HypeSquad house you choose (Bravery, Brilliance or Balance), or takes it out of HypeSquad, from this card's settings. It's your real badge, which everyone sees."
            }
            CallRules::FakeConnections => {
                "Adds connected accounts you make up (Steam, Spotify, GitHub and the rest) to your own profile. Only you see them, in BACKCORD on this computer."
            }
            CallRules::LocalFakes => {
                "Shows the servers you choose as verified, and the number of friend requests you like on the Requests row. Only on your screen: nothing is sent to Discord."
            }
            CallRules::AutomodContext => {
                "AutoMod's alerts get a link over the words flagged that jumps to the messages around them in the channel where it happened."
            }
            CallRules::ForumNewFirst => {
                "In a forum, new posts and posts with replies you haven't read come before the rest, and a New only button over the posts shows just those."
            }
            CallRules::CallSummary => {
                "As a call ends, a small card over your account says how long it was, how its line held, how often it dropped and reconnected, then goes by itself. The latest calls stay listed in this card's settings, on this computer only."
            }
            CallRules::PauseAllButton => {
                "A button in the call panel that turns your camera and microphone off and pauses your stream at once. Pressed again, only what it changed goes back. The keybind Pause Camera, Mic and Stream does the same."
            }
            CallRules::SortFriendsByDate => {
                "Lists your friends by when you became friends rather than by name, with the date on each, and shows on friend requests when they were sent."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            CallRules::SleepTimer
            | CallRules::InputModePerChannel
            | CallRules::CallSummary
            | CallRules::PauseAllButton => PluginGroup::Voice,
            CallRules::UnmirroredCamera => PluginGroup::Streams,
            CallRules::SortFriendsByDate => PluginGroup::People,
            CallRules::ForumNewFirst | CallRules::AutomodContext => PluginGroup::Servers,
            CallRules::ChangeHypesquad | CallRules::FakeConnections | CallRules::LocalFakes => {
                PluginGroup::Profile
            }
        }
    }
}

impl BatchPlugin for CallRules {
    const BACKUP: &'static [Backed] = &[
        ("call_sleep_timer", Ask, &[("sleep_minutes", Ask)]),
        ("input_mode_per_channel", Ask, &[("input_mode:*", Ask)]),
        ("unmirrored_camera", Safe, &[]),
        (
            "sort_friends_by_date",
            Safe,
            &[("friends_order", Safe), ("friends_dates_hidden", Safe)],
        ),
        ("change_hypesquad", Safe, &[]),
        ("fake_connections", Safe, &[]),
        (
            "local_fakes",
            Safe,
            &[
                ("fake_verified_servers", Safe),
                ("fake_request_count", Safe),
            ],
        ),
        ("forum_new_first", Safe, &[]),
        ("automod_context", Safe, &[]),
        ("call_summary", Safe, &[]),
        ("pause_all_button", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        !matches!(
            self,
            CallRules::UnmirroredCamera
                | CallRules::ForumNewFirst
                | CallRules::AutomodContext
                | CallRules::PauseAllButton
        )
    }

    /// The list of calls is one file's.
    fn main_window_only(self) -> bool {
        self == CallRules::CallSummary
    }

    fn home(self) -> Option<Section> {
        match self {
            CallRules::SleepTimer
            | CallRules::InputModePerChannel
            | CallRules::UnmirroredCamera
            | CallRules::CallSummary
            | CallRules::PauseAllButton => Some(Section::Voice),
            CallRules::SortFriendsByDate
            | CallRules::ChangeHypesquad
            | CallRules::FakeConnections
            | CallRules::LocalFakes
            | CallRules::ForumNewFirst
            | CallRules::AutomodContext => None,
        }
    }
}

/// Whether mp4 is on.
pub fn is_on(prefs: &Prefs, call_rules: CallRules) -> bool {
    prefs.mp4_on.get(call_rules.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp4_text.get(key).map_or("", String::as_str)
}

/// Call Sleep Timer's minutes.
pub fn sleep_minutes(prefs: &Prefs) -> u64 {
    text(prefs, SLEEP_MINUTES)
        .parse()
        .ok()
        .filter(|minutes| SLEEP_CHOICES.contains(minutes))
        .unwrap_or(SLEEP_DEFAULT)
}

/// The input mode rule of id, a voice channel's, a DM's or a server's:
/// push to talk (true) or voice activity.
pub fn input_rule(prefs: &Prefs, id: &str) -> Option<bool> {
    match text(prefs, &format!("{INPUT_MODE}{id}")) {
        "ptt" => Some(true),
        "voice" => Some(false),
        _ => None,
    }
}

/// Sort Friends by Date: "old" for the oldest first, and "1" while the
/// dates are hidden.
pub const FRIENDS_ORDER: &str = "friends_order";
pub const FRIENDS_DATES_HIDDEN: &str = "friends_dates_hidden";

/// Sort Friends by Date's order while it's on: the newest first (true) or
/// the oldest.
pub fn friends_by_date(prefs: &Prefs) -> Option<bool> {
    is_on(prefs, CallRules::SortFriendsByDate).then(|| text(prefs, FRIENDS_ORDER) != "old")
}

/// The date Sort Friends by Date shows for since, in Unix milliseconds;
/// empty while it's off, its dates are hidden or Discord gave none.
pub fn friend_date(prefs: &Prefs, since: Option<u64>) -> String {
    match since {
        Some(since)
            if is_on(prefs, CallRules::SortFriendsByDate)
                && text(prefs, FRIENDS_DATES_HIDDEN).is_empty() =>
        {
            backcord_iced_kit::i18n::t(backcord_core::clock::profile_day(since / 1000))
        }
        _ => String::new(),
    }
}

/// Fake Connections' accounts as written: service:name, apart by commas.
pub const FAKE_CONNECTIONS: &str = "fake_connections";
/// Local Fakes: the ids of the servers shown verified, apart by commas, and
/// the number of friend requests shown.
pub const FAKE_VERIFIED: &str = "fake_verified_servers";
pub const FAKE_REQUESTS: &str = "fake_request_count";

/// The accounts Fake Connections adds to this account's own profile: each
/// service:name written, a line or a comma apart.
pub fn fake_connections(prefs: &Prefs) -> Vec<backcord_core::chat::ProfileConnection> {
    if !is_on(prefs, CallRules::FakeConnections) {
        return Vec::new();
    }
    text(prefs, FAKE_CONNECTIONS)
        .split([',', '\n'])
        .filter_map(|part| {
            let (kind, name) = part.split_once(':')?;
            let (kind, name) = (kind.trim().to_lowercase(), name.trim());
            (!kind.is_empty() && !name.is_empty()).then(|| backcord_core::chat::ProfileConnection {
                kind,
                name: name.to_owned(),
                verified: true,
                url: None,
                since: None,
            })
        })
        .collect()
}

/// Local Fakes, as the lists read them: the servers shown verified, and
/// the friend requests counted, while it's on.
static VERIFIED: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());
static REQUESTS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(-1);

/// Whether Local Fakes shows the server with this room-list id verified.
pub fn fake_verified(server: &str) -> bool {
    let verified = VERIFIED
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    !verified.is_empty()
        && verified
            .iter()
            .any(|id| server == id || server.rsplit(':').next() == Some(id.as_str()))
}

/// The friend requests Local Fakes counts, if it says.
pub fn fake_requests() -> Option<u64> {
    u64::try_from(REQUESTS.load(std::sync::atomic::Ordering::Relaxed)).ok()
}

/// What Local Fakes is set to in prefs: its servers and its count.
fn local_fakes(prefs: &Prefs) -> (Vec<String>, i64) {
    if !is_on(prefs, CallRules::LocalFakes) {
        return (Vec::new(), -1);
    }
    let servers = text(prefs, FAKE_VERIFIED)
        .split([',', ' ', '\n'])
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    let count = text(prefs, FAKE_REQUESTS)
        .trim()
        .parse::<u32>()
        .map_or(-1, i64::from);
    (servers, count)
}

/// What a dialog's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    RestartTimer,
    StopTimer,
    /// Change HypeSquad: join the house, 1 to 3, or leave for none.
    Hypesquad(Option<u8>),
    /// Call Summary's list emptied.
    ForgetCalls,
}

/// One of their settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(CallRules, bool),
    Text(String, String),
    Act(Act),
}

/// Hands the core what it decides, as prefs keeps them.
pub fn apply(prefs: &Prefs) {
    backcord_core::picture::set_unmirrored(is_on(prefs, CallRules::UnmirroredCamera));
    backcord_core::backcord_discord::message::set_automod_context(is_on(
        prefs,
        CallRules::AutomodContext,
    ));
    let (servers, count) = local_fakes(prefs);
    *VERIFIED
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = servers;
    REQUESTS.store(count, std::sync::atomic::Ordering::Relaxed);
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(call_rules, on) => {
            prefs.mp4_on.insert(call_rules.key().to_owned(), on);
            cx.keep("mp4_on", &cx.layout.prefs.mp4_on);
            if call_rules == CallRules::SleepTimer {
                crate::call_rules::restart_timer();
            }
        }
        Setting::Text(key, text) => {
            if key == SLEEP_MINUTES {
                crate::call_rules::restart_timer();
            }
            if text.is_empty() {
                prefs.mp4_text.remove(&key);
            } else {
                prefs.mp4_text.insert(key, text);
            }
            cx.keep("mp4_text", &cx.layout.prefs.mp4_text);
        }
        Setting::Act(Act::RestartTimer) => crate::call_rules::restart_timer(),
        Setting::Act(Act::StopTimer) => crate::call_rules::stop_timer(),
        Setting::Act(Act::ForgetCalls) => {
            cx.layout.call_summaries.clear();
            cx.keep("call_summaries", &cx.layout.call_summaries);
        }
        Setting::Act(Act::Hypesquad(house)) => {
            if is_on(&cx.layout.prefs, CallRules::ChangeHypesquad) {
                cx.dispatch(backcord_core::application::Action::SetHypesquad(house));
            }
        }
    }
    apply(&cx.layout.prefs);
    // The lists show Local Fakes and Sort Friends by Date.
    cx.request(crate::ctx::Request::Changed(crate::ctx::Pref::Lists));
    *cx.dirty = true;
}

/// The names of an input mode's choices: the rule's, then the two modes.
const MODES: [&str; 3] = ["Global setting", "Voice Activity", "Push to Talk"];

fn mode_index(rule: Option<bool>) -> usize {
    match rule {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

fn mode_text(index: usize) -> String {
    match index {
        1 => "voice".to_owned(),
        2 => "ptt".to_owned(),
        _ => String::new(),
    }
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn call_rules_extra(
        self,
        call_rules: CallRules,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let state = self.cx.state;
        let set_text =
            |key: &str, text: String| pref(Pref::CallRules(Setting::Text(key.to_owned(), text)));
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        match call_rules {
            CallRules::SleepTimer => {
                options.push(form::heading(theme, tr("LEAVE THE CALL AFTER")));
                let minutes = sleep_minutes(prefs);
                let names: Vec<&'a str> = SLEEP_NAMES.iter().map(|name| tr(name)).collect();
                options.push(choices(
                    theme,
                    &names,
                    SLEEP_CHOICES
                        .iter()
                        .position(|choice| *choice == minutes)
                        .unwrap_or(3),
                    |index| set_text(SLEEP_MINUTES, SLEEP_CHOICES[index].to_string()),
                ));
                let left = crate::call_rules::timer_left();
                options.push(form::note(
                    theme,
                    match left {
                        Some(left) => backcord_iced_kit::i18n::tf(
                            "This call ends in {} min.",
                            &[left.as_secs().div_ceil(60).to_string()],
                        ),
                        None => tr("The timer starts as you join a call, and again when you change its length.").to_owned(),
                    },
                ));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Start Again"),
                        Kind::Primary,
                        Some(pref(Pref::CallRules(Setting::Act(Act::RestartTimer)))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Stop for This Call"),
                        Kind::Plain,
                        left.map(|_| pref(Pref::CallRules(Setting::Act(Act::StopTimer)))),
                    )
                    .into(),
                ]));
            }
            CallRules::InputModePerChannel => {
                let voice = &state.voice;
                let room = voice.room.as_deref().filter(|_| voice.active());
                let server = room.and_then(|room| crate::call_rules::server_of(state, room));
                if let Some(room) = room {
                    options.push(form::heading(theme, tr("THE CALL YOU'RE IN")));
                    options.push(form::note(
                        theme,
                        crate::call_rules::place_name(state, room),
                    ));
                    let key = format!("{INPUT_MODE}{room}");
                    options.push(choices(
                        theme,
                        &MODES.map(tr),
                        mode_index(input_rule(prefs, room)),
                        move |index| set_text(&key, mode_text(index)),
                    ));
                    if let Some(server) = server {
                        options.push(form::heading(theme, tr("ITS SERVER")));
                        options.push(form::note(
                            theme,
                            crate::call_rules::place_name(state, server),
                        ));
                        let key = format!("{INPUT_MODE}{server}");
                        options.push(choices(
                            theme,
                            &MODES.map(tr),
                            mode_index(input_rule(prefs, server)),
                            move |index| set_text(&key, mode_text(index)),
                        ));
                    }
                } else {
                    options.push(form::note(
                        theme,
                        tr("Join a voice channel or a call, then open these settings to give it, or its server, a rule."),
                    ));
                }
                options.push(form::heading(theme, tr("RULES")));
                let mut any = false;
                for (key, mode) in &prefs.mp4_text {
                    let Some(id) = key.strip_prefix(INPUT_MODE) else {
                        continue;
                    };
                    any = true;
                    let mode = if mode == "ptt" {
                        tr("Push to Talk")
                    } else {
                        tr("Voice Activity")
                    };
                    options.push(
                        iced::widget::row![
                            iced::widget::text(format!(
                                "{} · {mode}",
                                crate::call_rules::place_name(state, id)
                            ))
                            .size(14)
                            .color(theme.text)
                            .width(iced::Length::Fill),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(set_text(key, String::new())),
                            ),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                if !any {
                    options.push(form::note(theme, tr("None yet.")));
                }
                options.push(form::note(
                    theme,
                    tr("A channel's rule comes before its server's. Where neither has one, Voice's Input Mode stands."),
                ));
            }
            CallRules::ChangeHypesquad => {
                let on = is_on(prefs, call_rules);
                let house =
                    |name: &'static str, house: Option<u8>, kind: Kind| -> Element<'a, Message> {
                        action(
                            theme,
                            tr(name),
                            kind,
                            on.then(|| pref(Pref::CallRules(Setting::Act(Act::Hypesquad(house))))),
                        )
                        .into()
                    };
                options.push(form::heading(theme, tr("JOIN A HOUSE")));
                options.push(form::buttons([
                    house("Bravery", Some(1), Kind::Primary),
                    house("Brilliance", Some(2), Kind::Primary),
                    house("Balance", Some(3), Kind::Primary),
                    house("Leave HypeSquad", None, Kind::Plain),
                ]));
                options.push(form::note(
                    theme,
                    if on {
                        tr("Discord changes the badge on your profile at once; a line over the window says how it went.")
                    } else {
                        tr("Turn the plug-in on to use these buttons.")
                    },
                ));
            }
            CallRules::FakeConnections => {
                options.push(form::heading(theme, tr("ACCOUNTS")));
                options.push(
                    form::field(
                        theme,
                        FAKE_CONNECTIONS,
                        "steam:Gabe, github:octocat, spotify:Me",
                        text(prefs, FAKE_CONNECTIONS),
                    )
                    .on_input(move |typed| set_text(FAKE_CONNECTIONS, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Each as service:name, apart by commas. Services: steam, spotify, github, youtube, twitch, xbox, playstation, battlenet, reddit, twitter, tiktok, instagram, facebook, epicgames, riotgames, bluesky, roblox, paypal, ebay, crunchyroll, mastodon, domain."),
                ));
                options.push(form::note(
                    theme,
                    tr("They show under Connections on your own profile, after your real ones."),
                ));
            }
            CallRules::LocalFakes => {
                options.push(form::heading(theme, tr("VERIFIED SERVERS")));
                options.push(
                    form::field(
                        theme,
                        FAKE_VERIFIED,
                        "123456789012345678, 987654321098765432",
                        text(prefs, FAKE_VERIFIED),
                    )
                    .on_input(move |typed| set_text(FAKE_VERIFIED, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Server IDs, apart by commas: each shows the verified tick by its name over its channels. Copy ID is in a server's menu with Developer Mode on."),
                ));
                options.push(form::heading(theme, tr("FRIEND REQUESTS SHOWN")));
                options.push(
                    form::field(theme, FAKE_REQUESTS, "12", text(prefs, FAKE_REQUESTS))
                        .on_input(move |typed| set_text(FAKE_REQUESTS, typed))
                        .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The number on the Requests row of the DM list; empty, the real one. Fake Nitro months are Badge Spoofer's Nitro badges."),
                ));
            }
            CallRules::SortFriendsByDate => {
                options.push(form::heading(theme, tr("ORDER")));
                let oldest = text(prefs, FRIENDS_ORDER) == "old";
                options.push(choices(
                    theme,
                    &["Newest first", "Oldest first"].map(tr),
                    usize::from(oldest),
                    |index| {
                        set_text(
                            FRIENDS_ORDER,
                            if index == 1 {
                                "old".to_owned()
                            } else {
                                String::new()
                            },
                        )
                    },
                ));
                let hidden = !text(prefs, FRIENDS_DATES_HIDDEN).is_empty();
                options.push(
                    crate::form::switch(
                        tr("Show the dates"),
                        !hidden,
                        Some(set_text(
                            FRIENDS_DATES_HIDDEN,
                            if hidden {
                                String::new()
                            } else {
                                "1".to_owned()
                            },
                        )),
                    )
                    .description(tr(
                        "Since when on each friend, and when it was sent on each friend request.",
                    ))
                    .view(self.cx.look),
                );
            }
            CallRules::CallSummary => {
                options.push(form::heading(theme, tr("LATEST CALLS")));
                let calls = &self.cx.layout.call_summaries;
                let now = backcord_core::clock::now_ms();
                for call in calls.iter().rev() {
                    options.push(
                        iced::widget::column![
                            iced::widget::row![
                                iced::widget::container(
                                    crate::elide::elide(call.name.as_str())
                                        .size(14)
                                        .color(theme.text)
                                )
                                .width(iced::Length::Fill)
                                .clip(true),
                                iced::widget::text(call.length())
                                    .size(14)
                                    .color(theme.secondary),
                            ]
                            .spacing(8),
                            iced::widget::text(format!(
                                "{} · {}",
                                call.when(now, prefs.twelve_hour_clock),
                                call.said()
                            ))
                            .size(12)
                            .color(theme.secondary),
                        ]
                        .spacing(2)
                        .into(),
                    );
                }
                if calls.is_empty() {
                    options.push(form::note(
                        theme,
                        tr("No calls yet: those that end while this is on are listed here."),
                    ));
                } else {
                    options.push(form::buttons([action(
                        theme,
                        tr("Clear the List"),
                        Kind::Plain,
                        Some(pref(Pref::CallRules(Setting::Act(Act::ForgetCalls)))),
                    )
                    .into()]));
                }
            }
            CallRules::UnmirroredCamera
            | CallRules::ForumNewFirst
            | CallRules::AutomodContext
            | CallRules::PauseAllButton => {}
        }
        (tr(call_rules.name()), tr(call_rules.about()), options)
    }
}

/// The names of [SLEEP_CHOICES].
const SLEEP_NAMES: [&str; 6] = ["15 min", "30 min", "45 min", "60 min", "90 min", "120 min"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mp4_plugin_starts_off_with_its_own_key() {
        let mut prefs = Prefs::default();
        let mut keys = Vec::new();
        for call_rules in CallRules::ALL {
            assert!(!is_on(&prefs, call_rules), "{call_rules:?} starts off");
            assert!(!call_rules.name().is_empty() && call_rules.about().ends_with('.'));
            keys.push(call_rules.key());
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), CallRules::ALL.len(), "a key each");
        prefs
            .mp4_on
            .insert(CallRules::SleepTimer.key().into(), true);
        assert!(is_on(&prefs, CallRules::SleepTimer));
    }

    #[test]
    fn fakes_are_read_only_while_their_plugin_is_on() {
        let mut prefs = Prefs::default();
        prefs.mp4_text.insert(
            FAKE_CONNECTIONS.into(),
            "Steam: Gabe, github:octocat,nothing, :x, spotify:".into(),
        );
        prefs.mp4_text.insert(FAKE_VERIFIED.into(), "10, 20".into());
        prefs.mp4_text.insert(FAKE_REQUESTS.into(), " 7 ".into());
        assert!(fake_connections(&prefs).is_empty(), "off unless on");
        assert_eq!(local_fakes(&prefs), (Vec::new(), -1));
        prefs
            .mp4_on
            .insert(CallRules::FakeConnections.key().into(), true);
        prefs
            .mp4_on
            .insert(CallRules::LocalFakes.key().into(), true);
        let made: Vec<(String, String)> = fake_connections(&prefs)
            .into_iter()
            .map(|connection| (connection.kind, connection.name))
            .collect();
        assert_eq!(
            made,
            [
                ("steam".to_owned(), "Gabe".to_owned()),
                ("github".to_owned(), "octocat".to_owned())
            ]
        );
        assert_eq!(
            local_fakes(&prefs),
            (vec!["10".to_owned(), "20".to_owned()], 7)
        );
        prefs.mp4_text.insert(FAKE_REQUESTS.into(), "many".into());
        assert_eq!(local_fakes(&prefs).1, -1, "not a number: the real count");
    }

    #[test]
    fn settings_read_as_written_or_their_defaults() {
        let mut prefs = Prefs::default();
        assert_eq!(sleep_minutes(&prefs), 60);
        prefs.mp4_text.insert(SLEEP_MINUTES.into(), "15".into());
        assert_eq!(sleep_minutes(&prefs), 15);
        prefs.mp4_text.insert(SLEEP_MINUTES.into(), "7".into());
        assert_eq!(sleep_minutes(&prefs), 60, "not one of the choices");
        assert_eq!(input_rule(&prefs, "room"), None);
        prefs
            .mp4_text
            .insert(format!("{INPUT_MODE}room"), "ptt".into());
        prefs
            .mp4_text
            .insert(format!("{INPUT_MODE}server"), "voice".into());
        assert_eq!(input_rule(&prefs, "room"), Some(true));
        assert_eq!(input_rule(&prefs, "server"), Some(false));
        assert_eq!(mode_text(mode_index(Some(true))), "ptt");
        assert_eq!(mode_text(mode_index(None)), "");
    }
}
