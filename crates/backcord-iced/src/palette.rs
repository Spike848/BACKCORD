//! The command palette, as VS Code's and Raycast's: the quick switcher
//! with a search starting with `>`, which Ctrl+Shift+K or a keybind opens.
//! It lists what the app can do, found by a fuzzy search, and runs the one
//! chosen: the app's own actions ([`ACTS`], a table to add to, and
//! [`KEYS`], the keybinds'), what the menus of the server and conversation
//! open offer ([`of_place`]), the statuses, each page of Settings, each
//! plugin's switch with whether it's on, the custom plugins, the themes and
//! the accounts saved. What's typed finds each setting too, as Settings'
//! search does ([`add_settings`]): a plain switch flips, any other opens
//! where it is. The switcher keeps
//! the commands while the palette is open (`Quick::commands`), made once
//! as it opens, and its places are those the search finds among them.

use std::cmp::Reverse;

use backcord_core::{
    application::{Action, DmScreen, MenuChoice, Navigation},
    keybinds::Action as KeyAction,
    name_search::fold,
};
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
    /// Its name in the language that doesn't show, which finds it too:
    /// taken in as something is typed ([`gather`]).
    also: Vec<&'static str>,
}

/// What a command does.
#[derive(Clone, Debug)]
pub enum Run {
    /// One of the app's own actions.
    Do(Act),
    /// A keybind's action.
    Key(KeyAction),
    /// A row of the menu of a place, by the place's id.
    Place(String, MenuChoice),
    /// Opens a page of Settings.
    Settings(Section),
    /// Opens Settings at a setting, by its page and name.
    Setting(Section, String),
    /// Flips a setting's switch, as on its page.
    Flip(Pref),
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
    /// While this account shares its screen.
    Sharing,
    /// With more than one account saved.
    Accounts,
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

/// The keybinds' actions that [`ACTS`] hasn't, by the names Keybinds gives
/// them: their group, their icon and when they're offered.
const KEYS: &[(KeyAction, &str, Icon, When)] = &[
    (KeyAction::ToggleVoiceMode, "Voice", Icon::Mic, When::Always),
    (
        KeyAction::ToggleVoiceChannelChat,
        "Voice",
        Icon::MessageCircle,
        When::InCall,
    ),
    (
        KeyAction::ToggleGoLive,
        "Voice",
        Icon::ScreenShare,
        When::InCall,
    ),
    (
        KeyAction::ToggleStreamPause,
        "Voice",
        Icon::Pause,
        When::Sharing,
    ),
    (
        KeyAction::ToggleStreamDraw,
        "Voice",
        Icon::Pen,
        When::Sharing,
    ),
    (KeyAction::PauseAll, "Voice", Icon::Pause, When::InCall),
    (
        KeyAction::Soundboard,
        "Voice",
        Icon::Soundboard,
        When::InCall,
    ),
    (KeyAction::SaveClip, "Voice", Icon::Clips, When::InCall),
    (KeyAction::MarkMoment, "Voice", Icon::Flag, When::Sharing),
    (
        KeyAction::SaveScreenshot,
        "Voice",
        Icon::Camera,
        When::InCall,
    ),
    (
        KeyAction::ToggleTtsPanel,
        "Voice",
        Icon::Volume,
        When::Always,
    ),
    (KeyAction::ToggleOverlay, "App", Icon::Gamepad, When::Always),
    (
        KeyAction::ToggleOverlayLock,
        "App",
        Icon::Lock,
        When::Always,
    ),
    (
        KeyAction::NextAccount,
        "Account",
        Icon::User,
        When::Accounts,
    ),
    (
        KeyAction::PreviousAccount,
        "Account",
        Icon::User,
        When::Accounts,
    ),
];

/// The rows of a server's or a conversation's menu the palette offers:
/// those that need no place on the screen to open at, each as the menu's
/// click does it, the question that asks first with it.
fn of_place(choice: MenuChoice) -> bool {
    matches!(
        choice,
        MenuChoice::Invite
            | MenuChoice::MarkRead
            | MenuChoice::ServerSettings
            | MenuChoice::ServerNotifications
            | MenuChoice::EditServerProfile
            | MenuChoice::ChannelsRoles
            | MenuChoice::CreateChannel
            | MenuChoice::CreateCategory
            | MenuChoice::CollapseAllCategories
            | MenuChoice::LeaveServer
            | MenuChoice::MyPermissions
            | MenuChoice::EditChannel
            | MenuChoice::DuplicateChannel
            | MenuChoice::DeleteChannel
            | MenuChoice::PinChannel
            | MenuChoice::UnpinChannel
            | MenuChoice::JoinThread
            | MenuChoice::LeaveThread
            | MenuChoice::JumpToDate
            | MenuChoice::JumpToFirst
            | MenuChoice::Gallery
            | MenuChoice::ExportChat
            | MenuChoice::DeleteAll
            | MenuChoice::StopDeleteAll
            | MenuChoice::Pin
            | MenuChoice::Unpin
            | MenuChoice::EditGroup
            | MenuChoice::LeaveGroup
            | MenuChoice::CloseDm
            | MenuChoice::CopyLink
    )
}

/// The most settings a search lists.
const SETTINGS: usize = 12;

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
    let fresh = stale.then(|| {
        let mut commands = commands(app);
        if app.quick.finder.begun() {
            name_both_ways(&mut commands);
        }
        commands
    });
    app.quick.show_commands(&search, fresh);
    true
}

/// Gives each command its name in the other language too.
fn name_both_ways(commands: &mut [Command]) {
    let others = backcord_iced_kit::i18n::others();
    for command in commands {
        command.also = others(&command.found.name);
    }
}

/// Has the next page of Settings laid out a moment later for what's typed
/// in the palette ([`gather`]), unless the search has them all, one is on
/// its way or nothing is typed. It stops as the palette closes.
pub fn gathers(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let typed = state
        .switcher
        .as_deref()
        .and_then(query)
        .is_some_and(|query| !query.trim().is_empty());
    if !typed || app.quick.gathering.is_some() || app.quick.finder.is_whole(state) {
        return Task::none();
    }
    let (task, handle) = crate::after(
        std::time::Duration::from_millis(30),
        Message::Switcher(crate::switcher::Event::Gather),
    )
    .abortable();
    app.quick.gathering = Some(handle.abort_on_drop());
    task
}

/// Lays out the next page of Settings for the palette's search, one a
/// message, and finds again what's typed.
pub fn gather(app: &mut App) -> Task<Message> {
    app.quick.gathering = None;
    let state = app.client.state();
    if state.switcher.as_deref().and_then(query).is_none() {
        return Task::none();
    }
    if !app.quick.finder.begun() {
        name_both_ways(&mut app.quick.commands);
    }
    let brought = app.quick.finder.next_page(app.ctx());
    app.quick.finder.take(brought, app.client.state());
    app.quick.find_commands_again();
    gathers(app)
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
            also: Vec::new(),
        });
    };
    let on_off = |on: bool| tr(if on { "On" } else { "Off" }).to_owned();
    // As the account's card shows them: out of a call, how the next starts.
    let silenced = crate::account::silenced(app);
    let offered = |when: When| match when {
        When::Always => true,
        When::InCall => in_call,
        When::Sharing => state.voice.sharing.is_some(),
        When::Accounts => state.saved_accounts.len() > 1,
        When::Open => open,
        When::RandomVoice => app.layout.prefs.random_voice.unwrap_or(false),
        When::RecordMic => app.layout.prefs.record_mic.unwrap_or(false),
    };
    for entry in ACTS {
        if !offered(entry.when) {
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
    for &(action, group, icon, when) in KEYS {
        if offered(when) {
            let name = tr(action.label()).to_owned();
            add(
                "Actions",
                name,
                group,
                icon,
                String::new(),
                Run::Key(action),
            );
        }
    }
    let server = match &state.navigation {
        Navigation::Server(id) => Some(id.as_str()),
        _ => None,
    };
    for (id, group) in [
        (server, "Server"),
        (state.selected.as_deref(), "Conversation"),
    ] {
        let Some(id) = id else {
            continue;
        };
        let is_server = group == "Server";
        for choice in crate::place_menus::place_choices(app, id, false) {
            // The server's own do for its channels.
            let twice = !is_server
                && server.is_some()
                && matches!(
                    choice,
                    MenuChoice::Invite | MenuChoice::CreateChannel | MenuChoice::CreateCategory
                );
            if !of_place(choice) || twice {
                continue;
            }
            let name = match choice {
                MenuChoice::Invite if is_server => tr("Invite to server"),
                MenuChoice::CreateChannel if is_server => tr("Create channel"),
                choice => crate::place_menus::label(choice),
            };
            add(
                group,
                name.to_owned(),
                group,
                crate::place_menus::icon(choice),
                String::new(),
                Run::Place(id.to_owned(), choice),
            );
        }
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
/// none; else those the fuzzy search finds, those that have its words
/// whole first and the best first.
pub fn found(commands: &[Command], query: &str) -> Vec<Found> {
    let query = query.trim();
    if query.is_empty() {
        return commands
            .iter()
            .map(|command| command.found.clone())
            .collect();
    }
    let words = fold(query);
    let mut scored: Vec<(bool, u32, &Command)> = commands
        .iter()
        .filter_map(|command| {
            let whole = has_words(&words, command);
            // An accent left out is found by its words alone.
            let score = score(query, command).or_else(|| whole.then_some(1))?;
            Some((whole, score, command))
        })
        .collect();
    scored.sort_by_key(|(whole, score, _)| Reverse((*whole, *score)));
    scored
        .into_iter()
        .map(|(_, _, command)| Found {
            heading: None,
            ..command.found.clone()
        })
        .collect()
}

/// Whether a command's name, in either language, with its group has each of
/// the `words`, folded.
fn has_words(words: &str, command: &Command) -> bool {
    let Found { name, place, .. } = &command.found;
    let mut text = fold(&format!("{place} {name}"));
    for also in &command.also {
        text.push(' ');
        text.push_str(&fold(also));
    }
    let mut words = words.split_whitespace().peekable();
    words.peek().is_some() && words.all(|word| text.contains(word))
}

/// How well `query` finds a command: by its name, in either language, or
/// less well by its group and name together ("plugin silent").
fn score(query: &str, command: &Command) -> Option<u32> {
    let found = &command.found;
    let by_name = std::iter::once(found.name.as_str())
        .chain(command.also.iter().copied())
        .filter_map(|name| fuzzy(query, name.chars()))
        .max()
        .map(|score| score * 2);
    let together = found.place.chars().chain([' ']).chain(found.name.chars());
    by_name.max(fuzzy(query, together))
}

/// The place among the `commands` of the plugin that shows as `name`.
fn plugin_at(commands: &[Command], name: &str) -> Option<usize> {
    commands
        .iter()
        .position(|command| matches!(command.run, Run::Plugin(_)) && command.found.name == name)
}

/// Whether `places` list the command `at`.
fn listed(places: &[Found], at: usize) -> bool {
    places.iter().any(|place| place.run == Some(at))
}

/// Adds what Settings' search finds for `query` to the `places` found among
/// the `commands`: after those that have its words whole and before those
/// that only have its letters, or last when only a slip forgiven finds it.
/// A setting becomes a command too: a plain switch flips, with whether it's
/// on, and any other opens where it is on its page.
pub fn add_settings(
    commands: &mut Vec<Command>,
    places: &mut Vec<Found>,
    query: &str,
    finder: &crate::settings::Finder,
) {
    let query = query.trim();
    if query.is_empty() {
        return;
    }
    let hits = finder.find(query);
    let words = fold(query);
    let first = if hits.slips {
        places.len()
    } else {
        places
            .iter()
            .take_while(|place| {
                place
                    .run
                    .and_then(|run| commands.get(run))
                    .is_some_and(|command| has_words(&words, command))
            })
            .count()
    };
    // The pages and the plugins are commands already: found here by the
    // other words for them.
    let mut found: Vec<(u32, usize)> = Vec::new();
    for (score, page) in &hits.pages {
        let at = commands
            .iter()
            .position(|command| matches!(&command.run, Run::Settings(own) if own == page));
        found.extend(at.map(|at| (*score, at)));
    }
    for (score, card) in &hits.cards {
        found.extend(plugin_at(commands, &card.name).map(|at| (*score, at)));
    }
    for (score, row) in hits.rows {
        if plugin_at(commands, &row.label).is_some() {
            continue;
        }
        let switch = finder.switch(&row);
        let (_, title, icon) = crate::settings::pages()
            .find(|(section, ..)| *section == row.section)
            .unwrap_or((row.section, "Settings", Icon::Settings));
        found.push((score, commands.len()));
        commands.push(Command {
            found: Found {
                id: String::new(),
                name: crate::settings::quiet_label(&row.label),
                place: tr(title).to_owned(),
                unread: false,
                mentions: 0,
                face: Face::Icon(icon),
                detail: switch
                    .as_ref()
                    .map(|(on, _)| tr(if *on { "On" } else { "Off" }).to_owned())
                    .unwrap_or_default(),
                tag: None,
                heading: None,
                marks: Vec::new(),
                join: None,
                run: None,
            },
            run: match switch {
                Some((_, flip)) => Run::Flip(flip),
                None => Run::Setting(row.section, row.label),
            },
            also: Vec::new(),
        });
    }
    found.sort_by_key(|(score, _)| Reverse(*score));
    let rest = places.split_off(first);
    let full = places.len() + SETTINGS;
    for (_, at) in found {
        if places.len() == full {
            break;
        }
        if !listed(places, at) {
            places.push(Found {
                heading: None,
                run: Some(at),
                ..commands[at].found.clone()
            });
        }
    }
    for place in rest {
        if place.run.is_none_or(|at| !listed(places, at)) {
            places.push(place);
        }
    }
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
        // The share window first, as its button: the keybind may go live
        // at once with what was shared last.
        Run::Key(KeyAction::ToggleGoLive) => {
            use crate::call::{Event, Popup};
            let sharing = app.client.state().voice.sharing.is_some();
            let event = if sharing {
                Event::StopSharing
            } else {
                Event::Open(Popup::Share)
            };
            crate::call::update(app, event)
        }
        Run::Key(action) => crate::keybinds::run_action(app, action),
        Run::Place(id, choice) => crate::place_menus::choose_place(app, id, choice),
        Run::Settings(section) => app.open_settings(section),
        Run::Setting(section, label) => {
            let opened = app.open_settings(section);
            let shown = app.settings_event(Event::Find(section, label));
            Task::batch([opened, shown])
        }
        Run::Flip(flip) | Run::Plugin(flip) => app.settings_apply(Event::Pref(flip)),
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
