//! The command palette, as VS Code's and Raycast's: the quick switcher
//! with a search starting with `>`, which Ctrl+Shift+K opens. It lists
//! what the app can do, found by a fuzzy search, and runs the one chosen:
//! the app's own actions ([`ACTS`], a table to add to), the statuses,
//! each page of Settings, each plugin's switch with whether it's on, the
//! custom plugins, the themes and the accounts saved. The switcher keeps
//! the commands while the palette is open (`Quick::commands`), made once
//! as it opens, and its places are those the search finds among them.

use std::cmp::Reverse;

use backcord_core::application::{Action, DmScreen, Navigation};
use backcord_iced_kit::i18n::tr;
use iced::Task;

use crate::{
    app::{App, Message},
    pictures::Icon,
    settings::{Pref, Section},
    switcher::{Face, Found},
};

/// A command: its row, as the switcher shows it, and what it does.
#[derive(Clone, Debug)]
pub struct Command {
    pub found: Found,
    pub run: Run,
}

/// What a command does.
#[derive(Clone, Debug)]
pub enum Run {
    /// One of the app's own actions.
    Do(Act),
    /// Opens a page of Settings.
    Settings(Section),
    /// Flips a plugin's switch, as its card on Plugins does.
    Plugin(Pref),
    /// Turns a custom plugin on or off, by its id.
    CustomPlugin(String, bool),
    /// Chooses a theme, by its id.
    Theme(String),
    /// Sets Discord's status, by its key.
    Status(&'static str),
    /// Switches to a saved account, by its id.
    Account(String),
}

/// The app's own actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Mute,
    Deafen,
    Leave,
    Camera,
    JumpToCall,
    StreamProof,
    Friends,
    AllEvents,
    DirectMessages,
    Inbox,
    NewMessage,
    CreateServer,
    MarkAllRead,
    Members,
    Search,
    CustomStatus,
    EditProfile,
    AddAccount,
    Combos,
    Restart,
    RandomVoice,
    RecordMic,
}

/// When an action is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Always,
    /// In a call.
    InCall,
    /// With a conversation open.
    Open,
    /// While the Random Voice plugin is on.
    RandomVoice,
    /// While the Record My Mic plugin is on.
    RecordMic,
}

/// An action as the palette lists it.
struct Entry {
    act: Act,
    /// Its name, in English (the window translates it).
    name: &'static str,
    /// Its group, shown at the row's end.
    group: &'static str,
    icon: Icon,
    when: When,
}

/// The app's own actions, in the order the palette lists them before a
/// search. A new one is a row here and its arm in [`act`].
const ACTS: &[Entry] = &[
    Entry {
        act: Act::Mute,
        name: "Toggle Mute",
        group: "Voice",
        icon: Icon::MicOff,
        when: When::Always,
    },
    Entry {
        act: Act::Deafen,
        name: "Toggle Deafen",
        group: "Voice",
        icon: Icon::HeadphoneOff,
        when: When::Always,
    },
    Entry {
        act: Act::Leave,
        name: "Disconnect From Voice Channel",
        group: "Voice",
        icon: Icon::PhoneOff,
        when: When::InCall,
    },
    Entry {
        act: Act::Camera,
        name: "Toggle Camera",
        group: "Voice",
        icon: Icon::Video,
        when: When::InCall,
    },
    Entry {
        act: Act::JumpToCall,
        name: "Jump to Current Call",
        group: "Voice",
        icon: Icon::Voice,
        when: When::InCall,
    },
    Entry {
        act: Act::StreamProof,
        name: "Toggle Stream Proof",
        group: "App",
        icon: Icon::EyeOff,
        when: When::Always,
    },
    Entry {
        act: Act::Friends,
        name: "Open Friends",
        group: "Go to",
        icon: Icon::Users,
        when: When::Always,
    },
    Entry {
        act: Act::AllEvents,
        name: "All Events",
        group: "Go to",
        icon: Icon::CalendarFilled,
        when: When::Always,
    },
    Entry {
        act: Act::DirectMessages,
        name: "Open Direct Messages",
        group: "Go to",
        icon: Icon::Dm,
        when: When::Always,
    },
    Entry {
        act: Act::Inbox,
        name: "Open Inbox",
        group: "Go to",
        icon: Icon::Inbox,
        when: When::Always,
    },
    Entry {
        act: Act::NewMessage,
        name: "New Message",
        group: "Go to",
        icon: Icon::MessageCirclePlus,
        when: When::Always,
    },
    Entry {
        act: Act::CreateServer,
        name: "Create or Join a Server",
        group: "Go to",
        icon: Icon::CirclePlus,
        when: When::Always,
    },
    Entry {
        act: Act::MarkAllRead,
        name: "Mark All as Read",
        group: "App",
        icon: Icon::MarkRead,
        when: When::Always,
    },
    Entry {
        act: Act::Members,
        name: "Toggle Member List",
        group: "App",
        icon: Icon::Users,
        when: When::Open,
    },
    Entry {
        act: Act::Search,
        name: "Search Messages",
        group: "App",
        icon: Icon::Search,
        when: When::Open,
    },
    Entry {
        act: Act::CustomStatus,
        name: "Set a Custom Status",
        group: "Account",
        icon: Icon::Smile,
        when: When::Always,
    },
    Entry {
        act: Act::EditProfile,
        name: "Edit Profile",
        group: "Account",
        icon: Icon::UserPen,
        when: When::Always,
    },
    Entry {
        act: Act::AddAccount,
        name: "Add an Account",
        group: "Account",
        icon: Icon::UserPlus,
        when: When::Always,
    },
    Entry {
        act: Act::Combos,
        name: "Keyboard Combos",
        group: "App",
        icon: Icon::Keyboard,
        when: When::Always,
    },
    Entry {
        act: Act::RandomVoice,
        name: "Join a Random Voice Channel",
        group: "Voice",
        icon: Icon::Voice,
        when: When::RandomVoice,
    },
    Entry {
        act: Act::RecordMic,
        name: "Record My Microphone",
        group: "Voice",
        icon: Icon::Mic,
        when: When::RecordMic,
    },
    Entry {
        act: Act::Restart,
        name: "Restart BACKCORD",
        group: "App",
        icon: Icon::Refresh,
        when: When::Always,
    },
];

/// Discord's statuses: their keys and names, as the account's popover
/// offers them.
const STATUSES: [(&str, &str); 4] = [
    ("online", "Online"),
    ("idle", "Idle"),
    ("dnd", "Do Not Disturb"),
    ("invisible", "Invisible"),
];

/// What follows the `>` of a search that makes the switcher the command
/// palette; none for any other search.
pub fn query(search: &str) -> Option<&str> {
    search.trim_start().strip_prefix('>')
}

/// Shows the command palette's places while the switcher's search starts
/// with `>`, making its commands as it opens and again once the accounts
/// saved come; whether it's showing.
pub fn sync(app: &mut App) -> bool {
    let state = app.client.state();
    let Some(search) = state
        .switcher
        .as_deref()
        .filter(|search| query(search).is_some())
    else {
        return false;
    };
    let accounts = state.saved_accounts.len();
    let stale = app.quick.commands.is_empty()
        || app
            .quick
            .commands
            .iter()
            .filter(|command| matches!(command.run, Run::Account(_)))
            .count()
            != accounts;
    if !stale && app.quick.commands_for(search) {
        return true;
    }
    let search = search.to_owned();
    let fresh = stale.then(|| commands(app));
    app.quick.show_commands(&search, fresh);
    true
}

/// Every command the palette offers now, in the order it lists them
/// before a search, each section headed.
pub fn commands(app: &App) -> Vec<Command> {
    let state = app.client.state();
    let in_call = app.account.in_call;
    let open = state.selected.is_some();
    let mut commands = Vec::new();
    let mut add = |heading: &'static str,
                   name: String,
                   group: &'static str,
                   icon: Icon,
                   detail: String,
                   run: Run| {
        commands.push(Command {
            found: Found {
                id: String::new(),
                name,
                place: tr(group).to_owned(),
                unread: false,
                mentions: 0,
                face: Face::Icon(icon),
                detail,
                tag: None,
                heading: Some(heading),
                marks: Vec::new(),
                join: None,
                run: None,
            },
            run,
        });
    };
    let on_off = |on: bool| tr(if on { "On" } else { "Off" }).to_owned();
    // As the account's card shows them: out of a call, how the next starts.
    let silenced = crate::account::silenced(app);
    for entry in ACTS {
        let offered = match entry.when {
            When::Always => true,
            When::InCall => in_call,
            When::Open => open,
            When::RandomVoice => app.layout.prefs.random_voice.unwrap_or(false),
            When::RecordMic => app.layout.prefs.record_mic.unwrap_or(false),
        };
        if !offered {
            continue;
        }
        let detail = match entry.act {
            Act::Mute => on_off(silenced.0),
            Act::Deafen => on_off(silenced.1),
            Act::RecordMic => on_off(app.mic_recording.is_some()),
            _ => String::new(),
        };
        add(
            "Actions",
            tr(match entry.act {
                Act::Restart => crate::updates::restart_backcord(state),
                _ => entry.name,
            })
            .to_owned(),
            entry.group,
            entry.icon,
            detail,
            Run::Do(entry.act),
        );
    }
    let status = state.discord_presence.as_deref().unwrap_or("online");
    for (key, name) in STATUSES {
        let detail = if key == status {
            tr("Current").to_owned()
        } else {
            String::new()
        };
        add(
            "Status",
            tr(name).to_owned(),
            "Status",
            Icon::User,
            detail,
            Run::Status(key),
        );
    }
    for (section, title, icon) in crate::settings::pages() {
        add(
            "Settings",
            tr(title).to_owned(),
            "Settings",
            icon,
            String::new(),
            Run::Settings(section),
        );
    }
    for switch in crate::settings::plugin_switches(app.ctx()) {
        let detail = on_off(switch.on);
        add(
            "Plugins",
            switch.name,
            "Plugin",
            Icon::Settings,
            detail,
            Run::Plugin(switch.flip),
        );
    }
    for plugin in backcord_core::plugins::list() {
        let name = if plugin.manifest.name.is_empty() {
            plugin.id.clone()
        } else {
            plugin.manifest.name.clone()
        };
        let detail = on_off(plugin.enabled);
        add(
            "Plugins",
            name,
            "Custom plugin",
            Icon::FileCode,
            detail,
            Run::CustomPlugin(plugin.id, !plugin.enabled),
        );
    }
    let chosen = app.themes.chosen_id();
    let built_in = backcord_core::theme::BUILT_IN
        .iter()
        .map(|theme| (theme.id, theme.name));
    let custom = app
        .themes
        .custom
        .iter()
        .map(|theme| (theme.id.as_str(), theme.name.as_str()));
    for (id, name) in built_in.chain(custom) {
        let detail = if id == chosen {
            tr("Current").to_owned()
        } else {
            String::new()
        };
        add(
            "Themes",
            name.to_owned(),
            "Theme",
            Icon::Palette,
            detail,
            Run::Theme(id.to_owned()),
        );
    }
    for saved in &state.saved_accounts {
        add(
            "Accounts",
            saved.name.clone(),
            "Switch Accounts",
            Icon::User,
            String::new(),
            Run::Account(saved.id.clone()),
        );
    }
    // Each section's heading on its first row alone, and each row's place
    // in the list.
    let mut last = None;
    for (index, command) in commands.iter_mut().enumerate() {
        let heading = command.found.heading;
        if heading == last {
            command.found.heading = None;
        }
        last = heading;
        command.found.run = Some(index);
    }
    commands
}

/// The rows the palette shows for `query`: every command, headed, for
/// none; else those the fuzzy search finds, the best first.
pub fn found(commands: &[Command], query: &str) -> Vec<Found> {
    let query = query.trim();
    if query.is_empty() {
        return commands
            .iter()
            .map(|command| command.found.clone())
            .collect();
    }
    let mut scored: Vec<(u32, &Command)> = commands
        .iter()
        .filter_map(|command| score(query, &command.found).map(|score| (score, command)))
        .collect();
    scored.sort_by_key(|(score, _)| Reverse(*score));
    scored
        .into_iter()
        .map(|(_, command)| Found {
            heading: None,
            ..command.found.clone()
        })
        .collect()
}

/// How well `query` finds a command: by its name, or less well by its
/// group and name together ("plugin silent").
fn score(query: &str, found: &Found) -> Option<u32> {
    let by_name = fuzzy(query, found.name.chars()).map(|score| score * 2);
    let together = found.place.chars().chain([' ']).chain(found.name.chars());
    by_name.max(fuzzy(query, together))
}

/// How well `query` finds `text`, as VS Code's palette does: its letters
/// in order, not necessarily together, whatever their case; more for each
/// letter right after the last found and at a word's start. None when
/// some aren't there; nought for an empty query.
pub fn fuzzy(query: &str, text: impl IntoIterator<Item = char>) -> Option<u32> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let mut wanted = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(lower)
        .peekable();
    let mut score = 0;
    let mut previous: Option<char> = None;
    let mut together = false;
    for c in text {
        let Some(&want) = wanted.peek() else {
            break;
        };
        if lower(c) == want {
            wanted.next();
            score += 1;
            if together {
                score += 4;
            }
            if previous.is_none_or(|previous| !previous.is_alphanumeric()) {
                score += 6;
            }
            together = true;
        } else {
            together = false;
        }
        previous = Some(c);
    }
    wanted.peek().is_none().then_some(score)
}

/// Runs a command the palette chose, once the switcher has closed.
pub fn run(app: &mut App, run: Run) -> Task<Message> {
    use crate::settings::Event;
    match run {
        Run::Do(chosen) => act(app, chosen),
        Run::Settings(section) => app.open_settings(section),
        Run::Plugin(flip) => app.settings_apply(Event::Pref(flip)),
        Run::CustomPlugin(id, on) => app.settings_apply(Event::PluginEnable(id, on)),
        Run::Theme(id) => {
            crate::server_themes::say_usual(app);
            app.settings_apply(Event::Theme(crate::settings::ThemeEvent::Choose(id)))
        }
        Run::Status(key) => {
            app.client.dispatch(Action::SetStatus(key.to_owned()));
            app.sync()
        }
        Run::Account(id) => app.update(Message::Status(crate::status::Event::SwitchTo(id))),
    }
}

/// Does one of the app's own actions, as its button or keys do.
fn act(app: &mut App, chosen: Act) -> Task<Message> {
    match chosen {
        Act::Mute => crate::account::update(app, crate::account::Event::Mute),
        Act::Deafen => crate::account::update(app, crate::account::Event::Deafen),
        Act::Leave => crate::call::update(app, crate::call::Event::Leave),
        Act::Camera => crate::call::update(app, crate::call::Event::Camera),
        Act::JumpToCall => crate::call::update(app, crate::call::Event::OpenCall),
        Act::StreamProof => app.stream_proof_event(crate::stream_proof::Event::Toggle),
        Act::Friends => {
            app.client
                .dispatch(Action::Navigate(Navigation::DirectMessages));
            app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
            app.sync()
        }
        Act::AllEvents => {
            app.client
                .dispatch(Action::Navigate(Navigation::DirectMessages));
            app.client.dispatch(Action::OpenDmScreen(DmScreen::Events));
            app.sync()
        }
        Act::DirectMessages => {
            app.client
                .dispatch(Action::Navigate(Navigation::DirectMessages));
            app.sync()
        }
        Act::Inbox => app.update(Message::Bar(crate::window_bar::Event::Inbox)),
        Act::NewMessage => app.update(Message::Switcher(crate::switcher::Event::OpenNewDm)),
        Act::CreateServer => app.update(Message::Rail(crate::rail::Event::Join)),
        Act::MarkAllRead => app.update(Message::Bar(crate::window_bar::Event::AskMarkAllRead)),
        Act::Members => app.update(Message::Members(crate::members::Event::Toggle)),
        Act::Search => app.update(Message::Search(crate::search::Event::Focus {
            channel: true,
        })),
        Act::CustomStatus => app.update(Message::Status(crate::status::Event::CustomStatus)),
        Act::EditProfile => app.update(Message::Status(crate::status::Event::EditProfile)),
        Act::AddAccount => app.update(Message::Status(crate::status::Event::AddAccount)),
        Act::Combos => {
            app.combos = true;
            Task::none()
        }
        Act::Restart => app.update(Message::Shell(crate::shell::Event::Restart)),
        Act::RecordMic => {
            if let Some(recording) = app.mic_recording.take() {
                return saving_mic_recording(recording);
            }
            let notice = match crate::hardening::mic_refused(app) {
                Some(refused) => refused,
                None => {
                    let microphone = app.client.state().voice.microphone.clone();
                    app.mic_recording = Some(backcord_core::recorder::Recording::start(
                        microphone.as_deref(),
                        backcord_core::recorder::Keep::VoiceMessage,
                    ));
                    "Recording your microphone: choose Record My Microphone again to stop and save it.".to_owned()
                }
            };
            app.client.dispatch(Action::Notice(notice));
            app.sync()
        }
        Act::RandomVoice => {
            let state = app.client.state();
            let in_server = matches!(state.navigation, Navigation::Server(_));
            let current = state.voice.room.as_deref();
            let candidates: Vec<(&str, usize)> = state
                .rooms
                .iter()
                .filter(|room| {
                    room.voice
                        && !room.direct
                        && !room.locked
                        && !room.join_locked
                        && Some(room.id.as_str()) != current
                        && (!in_server || state.in_scope(room))
                })
                .map(|room| (room.id.as_str(), room.people.len()))
                .collect();
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.subsec_nanos() as u64 ^ since.as_secs());
            match pick_voice(&candidates, seed).map(str::to_owned) {
                // The core's `SelectRoom` joins a voice channel's call.
                Some(room) => {
                    app.client.dispatch(Action::SelectRoom(room));
                    app.sync()
                }
                None => Task::none(),
            }
        }
    }
}

/// Record My Mic turned off while it records: its row to stop it is gone,
/// so the recording ends and is saved.
pub(crate) fn record_mic_off(app: &mut App) -> Task<Message> {
    if app.layout.prefs.record_mic.unwrap_or(false) {
        return Task::none();
    }
    app.mic_recording
        .take()
        .map_or_else(Task::none, saving_mic_recording)
}

/// Stops the recording and saves it off the window's thread, as a long one
/// takes a while to write, then tells of it.
fn saving_mic_recording(recording: backcord_core::recorder::Recording) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || save_mic_recording(recording))
                .await
                .unwrap_or_else(|error| format!("Couldn't save the recording: {error}"))
        },
        Message::RiskyNotice,
    )
}

/// Record My Mic: stops the recording and saves it in Downloads as an
/// Ogg Opus file; what to tell of it.
fn save_mic_recording(recording: backcord_core::recorder::Recording) -> String {
    let recorded = match recording.stop() {
        Ok(recorded) if !recorded.ogg.is_empty() => recorded,
        Ok(_) => return "The microphone recorded nothing.".to_owned(),
        Err(error) => return format!("Couldn't record the microphone: {error:#}"),
    };
    let Some(folder) = backcord_core::chat_export::downloads() else {
        return "Couldn't find the Downloads folder.".to_owned();
    };
    let name = format!(
        "Microphone {}.ogg",
        chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
    );
    match crate::small_tools::write_whole(&folder.join(&name), &recorded.ogg) {
        Ok(()) => format!("Your microphone's recording is saved in Downloads: {name}"),
        Err(error) => format!("Couldn't save the recording: {error}"),
    }
}

/// Random Voice: a voice channel among `candidates` (id and how many are
/// in it), picked by `seed`: one with people in it, if any has.
fn pick_voice<'a>(candidates: &[(&'a str, usize)], seed: u64) -> Option<&'a str> {
    let busy: Vec<&'a str> = candidates
        .iter()
        .filter(|(_, people)| *people > 0)
        .map(|(id, _)| *id)
        .collect();
    let pool: Vec<&'a str> = if busy.is_empty() {
        candidates.iter().map(|(id, _)| *id).collect()
    } else {
        busy
    };
    if pool.is_empty() {
        return None;
    }
    Some(pool[(seed % pool.len() as u64) as usize])
}

#[cfg(test)]
mod tests {
    use super::fuzzy;

    #[test]
    fn random_voice_picks_a_busy_channel_first() {
        let busy = [("a", 0), ("b", 2), ("c", 0), ("d", 1)];
        for seed in 0..8 {
            let picked = super::pick_voice(&busy, seed).expect("one");
            assert!(picked == "b" || picked == "d", "{picked}");
        }
        assert_eq!(super::pick_voice(&[("a", 0), ("c", 0)], 3), Some("c"));
        assert_eq!(super::pick_voice(&[], 3), None);
    }

    #[test]
    fn the_fuzzy_search_takes_letters_in_order_and_likes_word_starts() {
        assert_eq!(fuzzy("", "Toggle Mute".chars()), Some(0));
        assert!(fuzzy("tgm", "Toggle Mute".chars()).is_some());
        assert!(
            fuzzy("TOGGLE mute", "Toggle Mute".chars()).is_some(),
            "case and spaces aside"
        );
        assert_eq!(fuzzy("mt", "Toggle Deafen".chars()), None);
        assert_eq!(fuzzy("etum", "Toggle Mute".chars()), None, "in order");
        // Letters together and at words' starts score more.
        let together = fuzzy("mute", "Toggle Mute".chars()).unwrap_or_default();
        let apart = fuzzy("mute", "Make Quite Tidy Edits".chars()).unwrap_or_default();
        assert!(together > apart, "{together} > {apart}");
    }
}
