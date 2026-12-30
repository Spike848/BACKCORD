//! Pop Out Chat: a conversation (a channel, a DM, a group, a thread, a forum
//! post) in a window of its own, beside BACKCORD's. "Open in New Window" in
//! the conversation's menu, the header's button, Ctrl+Shift and a click on
//! it in the sidebar, or Shift and a middle click there opens one; asked
//! for again, the one open comes to the front.
//!
//! A chat window is another BACKCORD on the same folder and account, as an
//! account's window is (`status.rs`), started with the conversation in
//! [`ROOM`]: the whole client, so sending, replies, reactions, files, typing
//! and reading all work, and Discord keeps it and the main window in step
//! as it does two devices. It shows the conversation alone, with no server
//! list, sidebar or account card; its title is the conversation's name; it
//! keeps its size, place and Stay on Top for each conversation in
//! `chatwin.json`, and leaves `layout.json` to the main window. It has no
//! tray icon, notifications, sounds, keybinds or automations of its own:
//! those stay the main window's. It ends when it's closed, or when the
//! BACKCORD that opened it ends. See docs/client/chatwin.md.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, VecDeque},
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use backcord_core::{
    application::{Action, DiscordLink},
    backcord_discord::{
        kept_file,
        outside_window_rest::is_snowflake,
        own_activity,
        service::{REFUSED_LOGIN, arm_timed_for, disarm_timed_for},
    },
    extras::TimedAsk,
};
use iced::{Size, Subscription, Task, window};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    layout::{Hushed, LastVoice, Layout, LostCall, Prefs},
    pictures::Icon,
};

/// The longest line read from a chat window, in bytes: past any command
/// written in a composer.
const LONGEST_LINE: usize = 64 * 1024;
/// The longest a timed message waits to go, and to be sent, in ms: the most
/// the plug-in offers, and a day.
const LONGEST_TIMED: u64 = 7 * 24 * 60 * 60 * 1000;
const LONGEST_HELD: u64 = 24 * 60 * 60 * 1000;
/// How long after a chat window ended what it armed still waits for its
/// message, which it may have sent last.
#[cfg(not(test))]
const LAST_SENT: Duration = Duration::from_secs(2);

/// The environment variable a chat window is started with: its
/// conversation's id.
pub const ROOM: &str = "BACKCORD_CHAT_WINDOW";
/// Set with it by the BACKCORD that opens the window, which the window
/// then follows on its standard input and tells on its standard output. It's
/// a word made for that window, which what it asks ([`Ask`]) starts with:
/// without a log file its log goes there too, with what others wrote in it.
const PARENT: &str = "BACKCORD_CHAT_WINDOW_PARENT";
/// Where the windows' places and the ones open are kept, in the data folder.
const FILE: &str = "chatwin.json";
/// Held by the BACKCORD that's changing it, and how long the others wait.
const LOCK: &str = "chatwin.lock";
const HOLD_WAIT: Duration = Duration::from_secs(1);

/// A chat window's first size and its least, in the app's units.
const FIRST: Size = Size::new(760.0, 620.0);
pub const LEAST: Size = Size::new(440.0, 360.0);
/// The most a side is asked to be, whatever the file says.
const MOST: f32 = 16384.0;
/// The most windows opened again at the start.
const RESTORED: usize = 12;
/// How long after one of them the next opens.
const BETWEEN: Duration = Duration::from_millis(250);
/// How long after the window last moved its place is written.
const KEEP_AFTER: Duration = Duration::from_secs(1);
/// How long until what couldn't be written is tried again: twice as long after
/// each try, up to the longest.
const AGAIN: Duration = Duration::from_secs(5);
const AGAIN_MOST: Duration = Duration::from_secs(60);

/// What a chat window is told, and what its buttons ask.
#[derive(Clone, Debug)]
pub enum Event {
    /// The header's button: the conversation in a window of its own.
    Open(String),
    /// A chat window: the account is there, so its conversation opens.
    Show,
    /// A chat window: asked for again in the main window, it comes forward.
    Front,
    /// A chat window: the BACKCORD that opened it ended.
    ParentGone,
    /// A chat window: the main window is on another account now.
    Close,
    /// A chat window: its account was signed out, or Discord ended its login.
    Ended,
    /// A chat window's Stay on Top, or Remove From Top.
    OnTop(bool),
    /// A chat window: App Lock locked the main window, with its settings as
    /// they are there now. `idle` when it was for the time without use,
    /// which this window has its own of.
    Lock {
        idle: bool,
        after: usize,
        hash: String,
    },
    /// A chat window: the main window's lock was opened with its password.
    Unlock,
    /// A chat window: App Lock's settings changed in the main window.
    LockSet(LockSet),
    /// A chat window: a chat's password for Encrypted Messages changed in
    /// the main window.
    Secret(Secret),
    /// A chat window: Security's switches as they are in the main window.
    Guards(Guards),
    /// A chat window: Stream Proof as it is in the main window.
    StreamProof(Proof),
    /// A chat window: the custom plug-ins' commands, which run in the main
    /// window.
    Commands(Vec<String>),
    /// A chat window: how the account was left muted and deafened, in the
    /// main window or another chat window, which its next call starts as.
    Hushed(String, Hushed),
    /// A chat window opened again: the call it was in as the graphics card
    /// was lost, which it joins again.
    Rejoin(LostCall),
    /// A chat window: every other window hides its chats, as this one asked
    /// for the time numbered so.
    Hidden(u64),
    /// A chat window: the games the main window found running, by name, and
    /// whether it looked for them already. This window's per-game settings go
    /// by them; it looks for none itself.
    Games(Vec<String>, bool),
    /// The main window: the games running changed.
    GamesChanged,
    /// The main window: the next of the windows kept from before opens.
    OpenNext,
    /// The main window: a chat window said how the account was left there,
    /// lost the graphics card, or shares.
    SaidLeft,
}

/// The main window hears at once what its chat windows mute and deafen, and
/// tells them the games running as they change.
pub fn subscription() -> Option<Subscription<Message>> {
    if is_child() || WINDOWS.with_borrow(HashMap::is_empty) {
        return None;
    }
    let left = Subscription::run(|| {
        iced::futures::stream::unfold((), |()| async {
            SAID_LEFT.notified().await;
            Some((Message::ChatWin(Event::SaidLeft), ()))
        })
    });
    let games = Subscription::run(|| {
        let mut running = own_activity::running();
        // One that came since the windows were last told counts too.
        running.mark_changed();
        iced::futures::stream::unfold(running, |mut running| async move {
            running.changed().await.ok()?;
            Some((Message::ChatWin(Event::GamesChanged), running))
        })
    });
    Some(Subscription::batch([left, games]))
}

/// Tells the chat windows the games running when they changed: their calls
/// have per-game settings too, and looking for games in each window would
/// find the same ones again. Nothing before this one's session began.
pub fn tell_games(now: &own_activity::Running) {
    if is_child()
        || now.session == 0
        || WINDOWS.with_borrow(HashMap::is_empty)
        || GAMES.with_borrow(|told| told.as_ref() == Some(now))
    {
        return;
    }
    tell_all(&json_line("games", &(&*now.games, now.looked)));
    GAMES.set(Some(now.clone()));
}

/// Tells them the games running now, if they weren't yet: after every
/// message, as a window just opened hears of them only here.
pub fn tell_running() {
    if is_child() || WINDOWS.with_borrow(HashMap::is_empty) {
        return;
    }
    let now = {
        let running = games_running();
        let now = running.borrow();
        if GAMES.with_borrow(|told| told.as_ref() == Some(&*now)) {
            return;
        }
        // Let go of before the pipes are written to, which may take a while.
        now.clone()
    };
    tell_games(&now);
}

#[cfg(not(test))]
fn games_running() -> tokio::sync::watch::Receiver<own_activity::Running> {
    own_activity::running()
}

/// The tests' threads share nothing: each has games of its own.
#[cfg(test)]
fn games_running() -> tokio::sync::watch::Receiver<own_activity::Running> {
    RUNNING.with(tokio::sync::watch::Sender::subscribe)
}

/// What a chat window asks the main one to do, which has the custom plug-ins,
/// the messages to delete and `layout.json`. It goes as JSON, on one line
/// whatever was typed in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Ask {
    /// The next message in `channel` is a timed one, or it wasn't sent.
    Timed {
        channel: String,
        after_ms: u64,
        held_ms: u64,
    },
    Untimed {
        channel: String,
    },
    /// A custom plug-in's command, as typed in `room`.
    Command {
        room: String,
        text: String,
    },
    /// The account was muted or deafened here, or no longer is: kept for its
    /// next call, whichever window it's in.
    Hushed {
        user: String,
        left: Hushed,
    },
    /// The Discord call the window of `room` is in now, or no longer is:
    /// kept should this BACKCORD lose the graphics card.
    Calling {
        room: String,
        call: Option<LastVoice>,
    },
    /// The window of `room` lost the graphics card for good and ends: it's to
    /// open again on the CPU, and join `call` again.
    Lost {
        room: String,
        call: Option<LostCall>,
    },
    /// The window of `room` shows its chats hidden, as asked for the
    /// `turn`th time ([`Proof::turn`]): a screen may be shared.
    Covered {
        room: String,
        turn: u64,
    },
    /// The window of `room` shares a screen, or is about to, or no longer
    /// does: every other window hides its chats too, and it hears once they
    /// have ([`Event::Hidden`]).
    Hide {
        room: String,
        proof: Proof,
    },
}

/// What the chat windows said, until the window's thread takes it in.
#[derive(Default)]
struct Said {
    /// How an account was left ([`Ask::Hushed`]).
    hushed: Vec<(String, Hushed)>,
    /// The call each window is in ([`Ask::Calling`]), by conversation.
    calls: HashMap<String, LastVoice>,
    /// The windows that lost the graphics card ([`Ask::Lost`]).
    lost: Vec<(String, Option<LostCall>)>,
    /// The last time each hid its chats ([`Ask::Covered`]).
    covered: HashMap<String, u64>,
    /// What those that share ask ([`Ask::Hide`]).
    hides: BTreeMap<String, Proof>,
}

type Left = Mutex<Said>;

fn said(left: &Left) -> std::sync::MutexGuard<'_, Said> {
    left.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether `room` of `user` is a Discord account's call.
fn is_call(user: &str, room: &str) -> bool {
    is_snowflake(user) && room.starts_with("discord:")
}

/// Told as [`Left`] takes one in: the main window may be at rest, and what a
/// chat window muted waited for its next change, lost if killed first.
static SAID_LEFT: tokio::sync::Notify = tokio::sync::Notify::const_new();

impl Ask {
    /// Whether it's one a chat window asks: a channel is an id, nothing goes
    /// at once or waits longer than the plug-in offers, and an account is a
    /// Discord or a Matrix one.
    fn sound(&self) -> bool {
        match self {
            Self::Timed {
                channel,
                after_ms,
                held_ms,
            } => {
                is_snowflake(channel)
                    && (1..=LONGEST_TIMED).contains(after_ms)
                    && *held_ms <= LONGEST_HELD
            }
            Self::Untimed { channel } => is_snowflake(channel),
            Self::Command { text, .. } => text.trim_start().starts_with('/'),
            Self::Covered { .. } | Self::Hide { .. } => true,
            Self::Hushed { user, .. } => is_snowflake(user) || user.starts_with('@'),
            Self::Calling { call, .. } => call
                .as_ref()
                .is_none_or(|call| is_call(&call.user, &call.room)),
            Self::Lost { call, .. } => call
                .as_ref()
                .is_none_or(|call| is_call(&call.user, &call.room)),
        }
    }

    /// Does it, for the chat window numbered `window`; how an account was
    /// left waits in `left`.
    fn run(&self, window: u64, left: &Left) {
        match self {
            Self::Timed {
                channel,
                after_ms,
                held_ms,
            } => arm_timed_for(window, channel, *after_ms, Duration::from_millis(*held_ms)),
            Self::Untimed { channel } => disarm_timed_for(window, Some(channel)),
            Self::Command { room, text } => {
                backcord_core::plugins::run_command(text, room);
            }
            Self::Hushed { user, left: now } => {
                let mut left = said(left);
                left.hushed.retain(|(of, _)| of != user);
                left.hushed.push((user.clone(), *now));
                SAID_LEFT.notify_one();
            }
            Self::Calling { room, call } => {
                let mut left = said(left);
                match call {
                    Some(call) => left.calls.insert(room.clone(), call.clone()),
                    None => left.calls.remove(room),
                };
            }
            Self::Lost { room, call } => {
                said(left).lost.push((room.clone(), call.clone()));
                SAID_LEFT.notify_one();
            }
            // The main window looks for it while it waits.
            Self::Covered { room, turn } => {
                said(left).covered.insert(room.clone(), *turn);
            }
            Self::Hide { room, proof } => {
                let mut left = said(left);
                if proof.active {
                    left.hides.insert(room.clone(), *proof);
                } else {
                    left.hides.remove(room);
                }
                SAID_LEFT.notify_one();
            }
        }
    }
}

/// A chat's password as it was just set in the main window, with whether
/// what's sent there goes encrypted; none when it was removed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret {
    pub room: String,
    pub password: Option<String>,
    pub send: bool,
}

/// Without the password, which mustn't reach a log.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("room", &self.room)
            .field("send", &self.send)
            .finish_non_exhaustive()
    }
}

/// App Lock's settings as they are in the main window: a chat window kept
/// those it opened with, and went on locking with the password before, or
/// with App Lock turned off.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockSet {
    pub on: bool,
    pub after: Option<usize>,
    pub hash: Option<String>,
}

/// Without the password's hash, which mustn't reach a log.
impl std::fmt::Debug for LockSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockSet")
            .field("on", &self.on)
            .field("after", &self.after)
            .finish_non_exhaustive()
    }
}

impl LockSet {
    pub(crate) fn of(prefs: &Prefs) -> Self {
        Self {
            on: prefs.app_lock.unwrap_or(false),
            after: prefs.app_lock_after,
            hash: prefs.app_lock_password_hash.clone(),
        }
    }

    /// Whether `prefs` say the same, looked at after every message.
    pub(crate) fn is(&self, prefs: &Prefs) -> bool {
        self.on == prefs.app_lock.unwrap_or(false)
            && self.after == prefs.app_lock_after
            && self.hash == prefs.app_lock_password_hash
    }

    /// Whether it locks: it's on, with a password.
    pub(crate) fn armed(&self) -> bool {
        self.on && self.hash.is_some()
    }

    fn line(&self) -> String {
        json_line("lockset", self)
    }
}

/// Security's switches that change what's sent, kept or shown, which a chat
/// window would else have as they were when it opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guards {
    encrypted_messages: bool,
    encrypted_archives: bool,
    strip_metadata: bool,
    anonymous_names: bool,
    invisible_chars: bool,
    clean_delete: bool,
    opsec: bool,
    private_bookmarks: bool,
    scam_links: bool,
    suspicious_files: bool,
}

impl Guards {
    fn now() -> Self {
        use backcord_core::security;
        Self {
            encrypted_messages: security::encrypted_messages(),
            encrypted_archives: security::encrypted_archives(),
            strip_metadata: security::strip_metadata(),
            anonymous_names: security::anonymous_names(),
            invisible_chars: security::strip_invisible(),
            clean_delete: security::clean_delete(),
            opsec: security::opsec(),
            private_bookmarks: security::private_bookmarks(),
            scam_links: security::scam_links(),
            suspicious_files: security::file_warnings(),
        }
    }

    /// Sets them, in the core and as this window's Settings show them.
    fn apply(self, prefs: &mut Prefs) {
        use backcord_core::security;
        security::set_encrypted_messages(self.encrypted_messages);
        security::set_encrypted_archives(self.encrypted_archives);
        security::set_strip_metadata(self.strip_metadata);
        security::set_anonymous_names(self.anonymous_names);
        security::set_strip_invisible(self.invisible_chars);
        security::set_clean_delete(self.clean_delete);
        security::set_opsec(self.opsec);
        security::set_private_bookmarks(self.private_bookmarks);
        security::set_scam_links(self.scam_links);
        security::set_file_warnings(self.suspicious_files);
        prefs.encrypted_messages = Some(self.encrypted_messages);
        prefs.encrypted_archives = Some(self.encrypted_archives);
        prefs.strip_metadata = Some(self.strip_metadata);
        prefs.anonymous_names = Some(self.anonymous_names);
        prefs.invisible_chars = Some(self.invisible_chars);
        prefs.clean_delete = Some(self.clean_delete);
        prefs.opsec = Some(self.opsec);
        prefs.private_bookmarks = Some(self.private_bookmarks);
        prefs.scam_links = Some(self.scam_links);
        prefs.suspicious_files = Some(self.suspicious_files);
    }

    fn line(self) -> String {
        json_line("guards", &self)
    }
}

/// Stream Proof as it is in the main window, whose stream a chat window
/// doesn't know of: it went on showing its messages to who watched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub active: bool,
    pub offered: bool,
    pub blur: bool,
    pub blackout: bool,
    /// Which time the chats are asked to hide, for the answer once they are.
    #[serde(default)]
    pub turn: u64,
    /// Whoever says so takes what's asked by a window below; one of an
    /// earlier version doesn't.
    #[serde(default)]
    pub listens: bool,
    /// It's for a window that shares, not the main one.
    #[serde(default)]
    pub asked: bool,
}

impl Proof {
    fn line(self) -> String {
        json_line("proof", &self)
    }
}

/// Tells the chat windows Stream Proof when it changed, or one opened since.
pub fn tell_proof(app: &App) {
    if is_child() || WINDOWS.with_borrow(HashMap::is_empty) {
        return;
    }
    let now = app.proof_told();
    if PROOF.replace(Some(now)) != Some(now) {
        tell_all(&now.line());
    }
}

/// Whether every chat window has shown its chats hidden since the main
/// window asked for the `turn`th time.
pub fn all_covered(turn: u64) -> bool {
    // A chat window opens none of its own.
    if is_child() {
        return true;
    }
    WINDOWS.with_borrow_mut(|windows| {
        LEFT.with(|left| {
            let left = said(left);
            windows
                .iter_mut()
                .all(|(room, open)| left.covered.get(room) == Some(&turn) || !open.alive())
        })
    })
}

/// A chat window tells the main one that its chats are hidden, asked for the
/// `turn`th time.
pub fn say_covered(turn: u64) {
    if let Some(room) = child_room() {
        ask_main(&Ask::Covered { room, turn });
    }
}

/// A chat window asks the main one to have every other window hide its chats
/// while this one shares, when that changed.
pub fn tell_asks(app: &App) {
    let Some(room) = child_room() else {
        return;
    };
    let now = app.proof_asks();
    let before = OWN.with_borrow_mut(|own| std::mem::replace(&mut own.asks, now));
    if before != now && (before.active || now.active) && !ask_main(&Ask::Hide { room, proof: now })
    {
        tracing::warn!("the main window can't be told of a share");
    }
}

/// What the chat windows open that share ask.
pub fn asks() -> Vec<(String, Proof)> {
    let mut asks: Vec<_> = LEFT.with(|left| {
        let hides = &said(left).hides;
        hides
            .iter()
            .map(|(room, ask)| (room.clone(), *ask))
            .collect()
    });
    asks.retain(|(room, _)| is_open(room));
    asks
}

/// Whether `room` has a window open.
pub fn is_open(room: &str) -> bool {
    WINDOWS.with_borrow_mut(|windows| windows.get_mut(room).is_some_and(Open::alive))
}

/// Tells the chat window of `room` that every other hides its chats, as it
/// asked for the `turn`th time.
pub fn say_heard(room: &str, turn: u64) {
    WINDOWS.with_borrow_mut(|windows| {
        if let Some(open) = windows.get_mut(room) {
            open.tell(&json_line("hidden", &turn));
        }
    });
}

/// A line of `word` and `value`, which JSON keeps on one line. It always
/// can be written; were it not, `word` alone closes the window told.
fn json_line(word: &str, value: &impl Serialize) -> String {
    let json = serde_json::to_string(value).unwrap_or_default();
    format!("{word} {json}")
}

/// A chat window's place as `chatwin.json` keeps it: its size in the
/// desktop's pixels, where its frame was, and whether it stays on top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub width: u32,
    pub height: u32,
    pub position: Option<[i32; 2]>,
    pub on_top: bool,
}

/// `chatwin.json`: each conversation's place, and the windows open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub places: BTreeMap<String, Place>,
    pub open: Vec<String>,
}

/// A chat window the main window opened.
struct Open {
    /// Its process and the pipe it's told on; none in the tests.
    process: Option<(std::process::Child, std::process::ChildStdin)>,
    /// Whether it's in front, as it last said.
    focused: Arc<AtomicBool>,
    /// Whether it's in a call, as it last said.
    calling: Arc<AtomicBool>,
}

impl Open {
    fn alive(&mut self) -> bool {
        match &mut self.process {
            Some((child, _)) => matches!(child.try_wait(), Ok(None)),
            None => true,
        }
    }

    /// Asks it to come to the front.
    fn front(&mut self) {
        self.tell("front");
    }

    /// Writes it a line, which [`told_line`] reads there. A window that can't
    /// be told ends: it would go on without the lock, or send in the clear
    /// to a chat that goes encrypted now.
    fn tell(&mut self, line: &str) {
        #[cfg(test)]
        TOLD.with_borrow_mut(|told| told.push(line.to_owned()));
        if let Some((child, pipe)) = &mut self.process
            && let Err(error) = writeln!(pipe, "{line}").and_then(|()| pipe.flush())
        {
            tracing::warn!(%error, "a chat window can't be told; it ends");
            child.kill().ok();
        }
    }
}

/// App Lock locked this window: the chat windows lock too, or with
/// `idle`, each that was idle as long.
pub fn tell_locked(prefs: &Prefs, idle: bool) {
    let Some(hash) = &prefs.app_lock_password_hash else {
        return;
    };
    let after = prefs
        .app_lock_after
        .unwrap_or(crate::app_lock::AFTER_DEFAULT);
    let word = if idle { "idle" } else { "lock" };
    tell_all(&format!("{word} {after} {hash}"));
    // That line has them all.
    LOCK_SET.set(Some(LockSet::of(prefs)));
}

/// Tells the chat windows App Lock's settings when they changed. Not while
/// it's locked here: turned off, they open the chat windows, which only who
/// wrote the password may do.
pub fn tell_lock_set(app: &App) {
    let prefs = &app.layout.prefs;
    if is_child()
        || app.lock.locked
        || WINDOWS.with_borrow(HashMap::is_empty)
        || LOCK_SET.with_borrow(|told| told.as_ref().is_some_and(|told| told.is(prefs)))
    {
        return;
    }
    let now = LockSet::of(prefs);
    tell_all(&now.line());
    LOCK_SET.set(Some(now));
}

/// The lock was opened here with its password: the chat windows' too.
pub fn tell_unlocked() {
    tell_all("unlock");
}

/// A chat's password was set here, or with none removed: the chat windows
/// send there as this one does from now on.
pub fn tell_secret(secret: &Secret) {
    if !is_child() {
        tell_all(&json_line("secret", secret));
    }
}

/// Tells the chat windows Security's switches when they changed: as
/// Settings changes one, and after each change for any other way.
pub fn tell_guards() {
    let now = Guards::now();
    if !is_child() && GUARDS.replace(Some(now)) != Some(now) {
        tell_all(&now.line());
    }
}

/// Tells the chat windows how the account was left muted and deafened when
/// that changed: each reads it only as it opens, and a call begun there
/// opened a microphone muted here since.
pub fn tell_hushed(app: &App) {
    if is_child() || WINDOWS.with_borrow(HashMap::is_empty) {
        return;
    }
    let Some(user) = crate::account::whose(app.client.state()) else {
        return;
    };
    let Some(&left) = app.layout.hushed.get(user) else {
        return;
    };
    let known = HUSHED.with_borrow(|told| {
        told.as_ref()
            .is_some_and(|(of, was)| of == user && *was == left)
    });
    if !known {
        let now = (user.to_owned(), left);
        tell_all(&json_line("hushed", &now));
        HUSHED.set(Some(now));
    }
}

/// A chat window has the main one keep how `user` was left.
pub fn hand_hushed(user: String, left: Hushed) {
    if !ask_main(&Ask::Hushed { user, left }) {
        tracing::warn!("the main window can't be told of a mute; it lasts until this one closes");
    }
}

/// The main window keeps how the account was left in the chat windows, and
/// its call, if one goes on, is muted or deafened so: a chat window said it
/// was muted while the call here went on hearing.
pub fn take_hushed(app: &mut App) {
    let left = LEFT.with(|left| std::mem::take(&mut said(left).hushed));
    for (user, left) in left {
        crate::call::follow_left(app, &user, left);
        crate::call::keep_left(app, user, left);
    }
}

/// The Discord call a chat window still open is in, after the conversation
/// that window is of.
pub(crate) fn call_in_window() -> Option<(String, LastVoice)> {
    let room = WINDOWS.with_borrow_mut(|windows| {
        windows.iter_mut().find_map(|(room, open)| {
            (open.calling.load(Ordering::Relaxed) && open.alive()).then(|| room.clone())
        })
    })?;
    let call = LEFT.with(|left| said(left).calls.get(&room).cloned())?;
    Some((room, call))
}

/// A chat window that lost the graphics card for good has the main one open
/// it again on the CPU, and join `call` again: started again by itself, the
/// main window wouldn't know it. Whether the main window was told.
pub(crate) fn hand_on_lost(call: Option<LostCall>) -> bool {
    child_room().is_some_and(|room| ask_main(&Ask::Lost { room, call }))
}

/// Opens `room`'s window, on the CPU if `on_cpu`, and has it join `call`
/// again.
pub(crate) fn rejoin(app: &App, room: &str, call: Option<&LostCall>, on_cpu: bool) {
    let preview = app.client.state().preview;
    let (locked, prefs) = (app.lock.locked, &app.layout.prefs);
    if let Err(error) = open_window(app.client.root(), room, preview, locked, prefs, on_cpu) {
        tracing::warn!(%error, "could not open a chat window again on the CPU");
        return;
    }
    if let Some(call) = call {
        WINDOWS.with_borrow_mut(|windows| {
            if let Some(open) = windows.get_mut(room) {
                open.tell(&json_line("rejoin", call));
            }
        });
    }
}

/// Opens again, on the CPU, the chat windows that lost the graphics card.
fn open_lost(app: &App) {
    for (room, call) in LEFT.with(|left| std::mem::take(&mut said(left).lost)) {
        tracing::info!("a chat window lost the graphics card; opening it on the CPU");
        // The one that ends would only be asked to come forward.
        if let Some(open) = WINDOWS.with_borrow_mut(|windows| windows.remove(&room)) {
            let_go(open);
        }
        rejoin(app, &room, call.as_ref(), true);
    }
}

/// Tells the chat windows the custom plug-ins' commands when they changed.
fn tell_commands() {
    if WINDOWS.with_borrow(HashMap::is_empty) {
        return;
    }
    let now = backcord_core::plugins::commands();
    if COMMANDS.with_borrow(|told| *told != now) {
        tell_all(&json_line("commands", &now));
        COMMANDS.set(now);
    }
}

/// Has Discord send this window what's written in the chat windows' servers,
/// as they open or close and as it connects again: a large server sends its
/// messages only to who asked, and without them a timed message sent in a
/// chat window was never deleted.
pub fn hear_servers(app: &mut App) {
    if is_child() {
        return;
    }
    // One closed by its own close button, or that died, says nothing here.
    let ended = WINDOWS.with_borrow_mut(|windows| {
        let before = windows.len();
        windows.retain(|_, open| open.alive());
        windows.len() < before
    });
    if ended {
        HEARD.set(false);
    }
    if !app.client.state().discord_online {
        if !WINDOWS.with_borrow(HashMap::is_empty) {
            HEARD.set(false);
        }
        return;
    }
    if HEARD.replace(true) {
        return;
    }
    let mut servers: Vec<String> = WINDOWS.with_borrow(|windows| {
        windows
            .keys()
            .filter_map(|room| backcord_core::discord::parse_room(room))
            .map(|(guild, _)| backcord_core::discord::server_id(guild))
            .collect()
    });
    servers.sort_unstable();
    servers.dedup();
    app.client.dispatch(Action::HearServers(servers));
}

fn tell_all(line: &str) {
    WINDOWS.with_borrow_mut(|windows| {
        for open in windows.values_mut() {
            open.tell(line);
        }
    });
}

/// The main window's account changed: its chat windows, which are the one's
/// before, close, and don't open again as the next one's.
fn close_others(app: &App) {
    let Some(user) = &app.client.state().discord_user else {
        return;
    };
    let before = ACCOUNT.with_borrow_mut(|account| {
        if account.as_ref() == Some(user) {
            None
        } else {
            account.replace(user.clone())
        }
    });
    if before.is_some() {
        close_all(app.client.root(), "close");
    }
}

/// The main window's account was signed out: its chat windows close, and
/// keep nothing more of it.
pub fn signed_out(root: &Path) {
    if !is_child() {
        close_all(root, "ended");
    }
}

/// Ends the chat windows, told `why`, and forgets they were open.
fn close_all(root: &Path, why: &str) {
    RESTORING.with_borrow_mut(VecDeque::clear);
    tell_all(why);
    let windows = WINDOWS.with_borrow_mut(std::mem::take);
    if !windows.is_empty() {
        HEARD.set(false);
    }
    windows.into_values().for_each(let_go);
    LEFT.with(|left| said(left).lost.clear());
    keep(root, Change::NoneOpen);
}

/// Lets go of a chat window, which ends: its pipe closed, it does whether or
/// not it read what it was told last.
fn let_go(open: Open) {
    let Some((mut child, pipe)) = open.process else {
        return;
    };
    drop(pipe);
    // Waited for, or it stays listed as a process.
    let waited = std::thread::Builder::new()
        .name("backcord-chatwin".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            child.wait().ok();
        });
    if let Err(error) = waited {
        tracing::warn!(%error, "a chat window's end isn't waited for");
    }
}

/// What a line from the main window asks of a chat window. One of a
/// password or of Security's switches that can't be read closes it: it
/// could send in the clear to a chat that goes encrypted now. One of App
/// Lock's settings that can't be read changes nothing: locked, it stays so.
fn told_line(line: &str) -> Option<Event> {
    let (word, json) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    match word {
        "secret" => return Some(serde_json::from_str(json).map_or(Event::Close, Event::Secret)),
        "guards" => return Some(serde_json::from_str(json).map_or(Event::Close, Event::Guards)),
        "lockset" => return serde_json::from_str(json).ok().map(Event::LockSet),
        "proof" => {
            return Some(serde_json::from_str(json).map_or(Event::Close, Event::StreamProof));
        }
        "commands" => return serde_json::from_str(json).ok().map(Event::Commands),
        "hushed" => {
            let told: Option<(String, Hushed)> = serde_json::from_str(json).ok();
            return told.map(|(user, left)| Event::Hushed(user, left));
        }
        "rejoin" => return serde_json::from_str(json).ok().map(Event::Rejoin),
        "hidden" => return json.parse().ok().map(Event::Hidden),
        "games" => {
            let told: Option<(Vec<String>, bool)> = serde_json::from_str(json).ok();
            return told.map(|(games, looked)| Event::Games(games, looked));
        }
        _ => {}
    }
    let mut words = line.trim().splitn(3, ' ');
    match words.next()? {
        "front" => Some(Event::Front),
        "unlock" => Some(Event::Unlock),
        "close" => Some(Event::Close),
        "ended" => Some(Event::Ended),
        word @ ("lock" | "idle") => Some(Event::Lock {
            idle: word == "idle",
            after: words.next()?.parse().ok()?,
            hash: words.next()?.to_owned(),
        }),
        _ => None,
    }
}

/// [`told_line`], for the window's tests.
#[cfg(test)]
pub fn heard(line: &str) -> Option<Event> {
    told_line(line)
}

/// What a chat window knows of itself.
#[derive(Default)]
struct Own {
    /// Its conversation was opened.
    shown: bool,
    /// Its login ended, so it closes.
    ended: bool,
    on_top: bool,
    /// Whether its conversation is read in front, and whether it's in a
    /// call, as the main window was last told.
    front: bool,
    call: bool,
    /// Its Discord call, as the main window was last told.
    voice: Option<LastVoice>,
    /// The place last kept.
    place: Option<Place>,
    /// The custom plug-ins' commands, as the main window last told them.
    commands: Vec<String>,
    /// What the main window was last asked for a share here.
    asks: Proof,
}

thread_local! {
    /// This BACKCORD is a chat window, of this conversation. The window's
    /// thread reads it; any other reads the same from the environment.
    static CHILD: RefCell<Option<String>> = RefCell::new(from_environment());
    static OWN: RefCell<Own> = RefCell::new(Own::default());
    /// The main window's chat windows, by conversation, and whether those
    /// kept were opened again at this start.
    static WINDOWS: RefCell<HashMap<String, Open>> = RefCell::new(HashMap::new());
    /// The Discord account the main window was last on, by user id.
    static ACCOUNT: RefCell<Option<String>> = const { RefCell::new(None) };
    static RESTORED_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Those of them still to open ([`open_next`]).
    static RESTORING: RefCell<VecDeque<String>> = const { RefCell::new(VecDeque::new()) };
    /// Security's switches as the chat windows were last told them.
    static GUARDS: std::cell::Cell<Option<Guards>> = const { std::cell::Cell::new(None) };
    /// App Lock's settings as they were last told them.
    static LOCK_SET: RefCell<Option<LockSet>> = const { RefCell::new(None) };
    /// Stream Proof as they were last told it.
    static PROOF: std::cell::Cell<Option<Proof>> = const { std::cell::Cell::new(None) };
    /// The custom plug-ins' commands as they were last told them.
    static COMMANDS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// How the account was left, as they were last told it.
    static HUSHED: RefCell<Option<(String, Hushed)>> = const { RefCell::new(None) };
    /// The games running as they were last told them.
    static GAMES: RefCell<Option<own_activity::Running>> = const { RefCell::new(None) };
    /// What they said of it, which outlives the window that did.
    static LEFT: Arc<Left> = Arc::default();
    /// Discord was told, since it last connected, of the servers of the chat
    /// windows open now.
    static HEARD: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn from_environment() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    std::env::var(ROOM).ok().filter(|room| !room.is_empty())
}

/// Makes this test's thread a chat window of `room`, or the main window.
#[cfg(test)]
pub fn set_child(room: Option<&str>) {
    CHILD.set(room.map(str::to_owned));
    OWN.set(Own::default());
}

/// Makes this test's thread a new start, whose kept windows aren't opened yet.
#[cfg(test)]
pub fn forget_start() {
    RESTORED_ONCE.set(false);
    RESTORING.with_borrow_mut(VecDeque::clear);
    ACCOUNT.set(None);
    WINDOWS.with_borrow_mut(HashMap::clear);
    LOCK_SET.set(None);
    HUSHED.set(None);
    GAMES.set(None);
    PROOF.set(None);
    HEARD.set(true);
}

/// Whether this BACKCORD is a chat window.
pub fn is_child() -> bool {
    CHILD.with_borrow(Option::is_some)
}

/// The conversation this chat window is of.
pub fn child_room() -> Option<String> {
    CHILD.with_borrow(Clone::clone)
}

/// Whether Pop Out Chat is on.
pub fn on(prefs: &Prefs) -> bool {
    prefs.chatwin.unwrap_or(false)
}

/// Whether this window offers Open in New Window: the main one, with the
/// plug-in on.
pub fn offers(app: &App) -> bool {
    on(&app.layout.prefs) && !is_child()
}

/// A click on a conversation in the sidebar with Ctrl and Shift held opens
/// its window.
pub fn click_opens(app: &App) -> bool {
    offers(app) && app.modifiers.control() && app.modifiers.shift()
}

/// A middle click there with Shift held does, in place of a tab.
pub fn middle_opens(app: &App) -> bool {
    offers(app) && app.modifiers.shift()
}

/// The layout a window starts with: as read, or for a chat window, the
/// one [`chat_layout`] makes of it.
pub fn layout(mut layout: Layout) -> Layout {
    if is_child() {
        chat_layout(&mut layout);
    }
    layout
}

/// A chat window's layout: the conversation alone, without the
/// server list, the channel list and the account card, and nothing that
/// acts by itself, which stays the main window's: keybinds (but push to
/// talk's), the automations, the presence and status plug-ins, the tools that listen,
/// scheduled messages, Message Logger's log, the update check, sounds,
/// Gift Auto Redeem and Auto-Save Files, Channel Bridge and Giveaway
/// Joiner, and the "mq" plug-ins that drive the desktop or a device
/// (Discord Status and Voice State Export leave a chat window alone
/// themselves, in `small_tools.rs`, and so do most "mq" ones in their modules).
/// What changes how a message is written or sent stays as it is: Secret
/// Guard, Undo Send and Confirm Mass Mentions among it.
fn chat_layout(layout: &mut Layout) {
    layout.conversation_alone = true;
    // Push to talk's stay: a call held here has only this window to hear
    // them, and without one it would send, or stay muted, all along.
    layout.keybinds.retain(|binding| binding.action.talks());
    layout.channel_tabs = Default::default();
    layout.split_chat_room = None;
    layout.placement = None;
    // Rejoin Voice is the main window's: joined here, its call would leave it.
    layout.last_voice = None;
    layout.lost_call = None;
    let prefs = &mut layout.prefs;
    prefs.chatwin = Some(false);
    prefs.split_chat = Some(false);
    prefs.risky_on.clear();
    prefs.tools_on.clear();
    prefs.presence_on.clear();
    prefs.status_cycler = Some(false);
    prefs.auto_bump = Some(false);
    prefs.fake_typing = Some(false);
    prefs.questify = Some(false);
    prefs.scheduled_messages = Some(false);
    prefs.message_logger = Some(false);
    prefs.ghost_ping_alert = Some(false);
    // Media Only and Text Only delete once: from the main window.
    prefs.auto_purge_on.clear();
    prefs.relationship_notifier = Some(false);
    prefs.badge_farmer = Some(false);
    prefs.custom_activity = Some(false);
    prefs.music_presence = Some(false);
    // Each of these writes its file whole, from what its own window saw.
    prefs.name_history = Some(false);
    prefs.presence_lab = Some(false);
    prefs.stalking = Some(false);
    // The main window sees the same of these: messages sent, groups left,
    // and the profiles kept on disk.
    prefs.send_trail = Some(false);
    prefs.mutual_scanner = Some(false);
    {
        use crate::settings::people_plus::Switch;
        for switch in [Switch::Streaks, Switch::RememberYou] {
            prefs.people_plus.remove(switch.key());
        }
    }
    // The plug-ins that say so on their page: what's done once, writes a
    // whole file or answers to one window (`BatchPlugin::main_window_only`).
    crate::settings::batches::leave_to_main_window(prefs);
    // Status Alerts and Keep Awake in Calls are the main window's too:
    // told once, asked of the desktop once.
    prefs.status_alerts = Some(false);
    prefs.sysplus_keep_awake = Some(false);
    prefs.check_for_updates = Some(false);
    prefs.island = Some(false);
    prefs.perf_bar = Some(false);
    prefs.disable_all_sounds = true;
}

/// `chatwin.json` as it is, with this window's changes that wait to be
/// written; nothing for a missing or unreadable one, and a broken one is set
/// aside.
pub fn read_kept(root: &Path) -> Kept {
    // Before the file is: one written in between is made twice, which does
    // what it does once.
    let waiting: Vec<Change> = lock(&WAITING)
        .iter()
        .filter(|waiting| waiting.root == root)
        .map(|waiting| waiting.change.clone())
        .collect();
    let mut kept: Kept = kept_file::read(&root.join(FILE));
    for change in &waiting {
        change.apply(&mut kept);
    }
    kept
}

/// A change to `chatwin.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    /// A conversation's window is there now.
    Place(String, Place),
    /// A conversation's window opened.
    Opened(String),
    /// It closed by its own button.
    Closed(String),
    /// None is open any more.
    NoneOpen,
}

impl Change {
    fn apply(&self, kept: &mut Kept) {
        match self {
            Self::Place(room, place) => {
                kept.places.insert(room.clone(), *place);
            }
            Self::Opened(room) => {
                if !kept.open.contains(room) {
                    kept.open.push(room.clone());
                }
            }
            Self::Closed(room) => kept.open.retain(|open| open != room),
            Self::NoneOpen => kept.open.clear(),
        }
    }
}

/// A change not on disk yet, to the `chatwin.json` of `root`.
#[derive(Clone)]
struct Waiting {
    number: u64,
    root: PathBuf,
    change: Change,
}

/// The changes not on disk yet, in order.
static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Has `change` made in `chatwin.json`, off the window's thread: a disk that's
/// slow, or a scanner that holds the file, held the window up. A place waits a
/// moment for the window to stop moving; the rest is written at once.
fn keep(root: &Path, change: Change) {
    // The tests' threads share nothing: each writes at once.
    if cfg!(test) {
        wait_to_write(root, change);
        write_waiting(Some(root), true);
    } else {
        hand(root, change);
    }
}

/// Puts `change` among those waiting.
fn wait_to_write(root: &Path, change: Change) {
    static NUMBERS: AtomicU64 = AtomicU64::new(0);
    let mut waiting = lock(&WAITING);
    // Of a window's places only the last counts.
    if let Change::Place(room, _) = &change {
        waiting.retain(|before| {
            before.root != root
                || !matches!(&before.change, Change::Place(moved, _) if moved == room)
        });
    }
    waiting.push(Waiting {
        number: NUMBERS.fetch_add(1, Ordering::Relaxed),
        root: root.to_owned(),
        change,
    });
}

/// Hands `change` to the thread that writes them.
fn hand(root: &Path, change: Change) {
    /// Told whether to write at once.
    static KEEPER: OnceLock<mpsc::Sender<bool>> = OnceLock::new();
    let now = !matches!(change, Change::Place(..));
    wait_to_write(root, change);
    let keeper = KEEPER.get_or_init(|| {
        let (sender, asked) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-chatwin-keep".into())
            .spawn(move || write_as_asked(&asked));
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to keep the chat windows; they're written at once");
        }
        sender
    });
    if keeper.send(now).is_err() {
        write_waiting(None, false);
    }
}

/// Writes the changes as they come, for as long as BACKCORD runs; with none it
/// sleeps. Those that couldn't be written are tried again.
fn write_as_asked(asked: &mpsc::Receiver<bool>) {
    let mut again = AGAIN;
    let mut left = false;
    loop {
        let now = if left {
            match asked.recv_timeout(again) {
                Ok(now) => now,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    again = (again * 2).min(AGAIN_MOST);
                    true
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            again = AGAIN;
            match asked.recv() {
                Ok(now) => now,
                Err(_) => return,
            }
        };
        if !now {
            let by = Instant::now() + KEEP_AFTER;
            // Until then, or a change that doesn't wait.
            while let Some(rest) = by.checked_duration_since(Instant::now())
                && let Ok(false) = asked.recv_timeout(rest)
            {}
        }
        left = !write_waiting(None, false);
    }
}

/// Writes the changes waiting for `only`, or for every folder; whether none is
/// left. The `last` time, as BACKCORD ends, another BACKCORD that's changing
/// the file is waited for no further.
fn write_waiting(only: Option<&Path>, last: bool) -> bool {
    let mut roots: Vec<PathBuf> = lock(&WAITING)
        .iter()
        .map(|waiting| waiting.root.clone())
        .filter(|root| only.is_none_or(|only| only == root))
        .collect();
    roots.sort();
    roots.dedup();
    let mut whole = true;
    for root in roots {
        whole &= write_folder(&root, last);
    }
    whole
}

/// Writes those waiting for `root`; whether none is left.
fn write_folder(root: &Path, last: bool) -> bool {
    /// Each folder's is held by the one writing there, so an older change
    /// never lands last; and a folder that another BACKCORD holds keeps
    /// nobody from writing to the others.
    static WRITING: Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>> = Mutex::new(BTreeMap::new());
    let turn = lock(&WRITING).entry(root.to_owned()).or_default().clone();
    let _writing = lock(&turn);
    let mut here = lock(&WAITING).clone();
    here.retain(|waiting| waiting.root == root);
    if here.is_empty() {
        return true;
    }
    if let Err(error) = change_file(root, &here, last) {
        tracing::warn!(%error, "could not keep the chat windows yet");
        return false;
    }
    lock(&WAITING).retain(|left| here.iter().all(|done| done.number != left.number));
    true
}

/// Makes `changes` in `root`'s `chatwin.json`, replaced whole, with no other
/// BACKCORD doing so between its being read and written: the main window and
/// each chat window are one each. One that can't be read now stays as it is.
fn change_file(root: &Path, changes: &[Waiting], last: bool) -> std::io::Result<()> {
    if !root.is_dir() {
        // Deleted, it isn't made again for this; on a disk pulled out, it
        // may be back.
        return if kept_file::disk_gone(root) {
            Err(std::io::ErrorKind::NotFound.into())
        } else {
            Ok(())
        };
    }
    // Until this returns. A folder that can't be locked is written all the
    // same.
    let held = kept_file::hold(&root.join(LOCK), HOLD_WAIT);
    if !last && matches!(held, Err(std::fs::TryLockError::WouldBlock)) {
        return Err(std::io::Error::other("another BACKCORD is changing them"));
    }
    let before: Kept = kept_file::try_read(&root.join(FILE))?;
    let mut kept = before.clone();
    for waiting in changes {
        waiting.change.apply(&mut kept);
    }
    if kept == before {
        return Ok(());
    }
    let beside = root.join(format!("{FILE}.{}.tmp", std::process::id()));
    let written = serde_json::to_vec(&kept)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&beside, bytes))
        .and_then(|()| std::fs::rename(&beside, root.join(FILE)));
    if let Err(error) = &written {
        std::fs::remove_file(&beside).ok();
        kept_file::note(&beside, error);
    }
    written
}

/// Writes what waits, now: as the window ends.
pub fn flush() {
    write_waiting(None, true);
}

// The main window's part.

/// Opens `room` in a window of its own, or brings the one it has forward.
pub fn open(app: &mut App, room: &str) -> Task<Message> {
    if !offers(app) {
        return Task::none();
    }
    let state = app.client.state();
    if !state
        .rooms
        .iter()
        .any(|known| known.id == room && known.has_text())
    {
        return Task::none();
    }
    let preview = state.preview;
    let root = app.client.root().to_owned();
    if let Err(error) = open_window(
        &root,
        room,
        preview,
        app.lock.locked,
        &app.layout.prefs,
        false,
    ) {
        tracing::warn!(%error, "could not open a chat window");
        app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(format!(
            "Could not open the chat in a new window: {error}"
        )));
    }
    Task::none()
}

/// `locked` is whether App Lock, set as in `prefs`, shuts the main window
/// now; `on_cpu`, whether the window draws on the CPU though this one draws
/// on the graphics card.
fn open_window(
    root: &Path,
    room: &str,
    preview: bool,
    locked: bool,
    prefs: &Prefs,
    on_cpu: bool,
) -> std::io::Result<()> {
    WINDOWS.with_borrow_mut(|windows| {
        windows.retain(|_, open| open.alive());
        if let Some(open) = windows.get_mut(room) {
            open.front();
            return Ok(());
        }
        let mut open = spawn(root, room, preview, on_cpu)?;
        // It reads them from `layout.json`, written a moment after a change.
        let guards = Guards::now();
        open.tell(&guards.line());
        if GUARDS.get().is_none() {
            GUARDS.set(Some(guards));
        }
        // With App Lock it starts locked, as any BACKCORD does, and stays so
        // until it hears this: the password was already written here.
        if !locked {
            open.tell(&LockSet::of(prefs).line());
            open.tell("unlock");
        }
        let commands = backcord_core::plugins::commands();
        if !commands.is_empty() {
            open.tell(&json_line("commands", &commands));
        }
        windows.insert(room.to_owned(), open);
        HEARD.set(false);
        // Told after this message, as `layout.json` may be behind.
        HUSHED.set(None);
        GAMES.set(None);
        PROOF.set(None);
        keep(root, Change::Opened(room.to_owned()));
        Ok(())
    })
}

/// Starts the chat window's BACKCORD: on this one's folder, so with its
/// account, themes and settings, and with pipes to tell it to come forward
/// and to hear whether it's in front. Its end of them closes with this
/// BACKCORD, which is how it knows to end.
#[cfg(not(test))]
fn spawn(root: &Path, room: &str, preview: bool, on_cpu: bool) -> std::io::Result<Open> {
    use std::process::{Command, Stdio};
    // The version that's running, though an upgrade replaced its file: the
    // two talk over the pipes and share the folder.
    let program =
        backcord_core::stream_worker::running_backcord().map_err(std::io::Error::other)?;
    tracing::info!(room, "opening a chat window");
    let mut command = Command::new(program);
    if preview {
        command.arg("--preview");
    }
    // Safe Mode is the chat windows' too.
    if backcord_core::sysplus_safe::active() {
        command.arg("--safe-mode");
    }
    // The renderer this one draws with, which started, unless the window
    // lost the graphics card.
    command.args([
        "--renderer",
        if crate::renderer::gpu() && !on_cpu {
            "gpu"
        } else {
            "software"
        },
    ]);
    // It goes the way this one does (`tunnel.rs`).
    match backcord_core::discord::network_env() {
        Some((name, network)) => command.env(name, network),
        None => command.env_remove("BACKCORD_WORKER_NETWORK"),
    };
    let word = word();
    let mut child = command
        .arg("--data-dir")
        .arg(root)
        .env(ROOM, room)
        .env(PARENT, &word)
        .env_remove("BACKCORD_RESTARTED")
        .env_remove("BACKCORD_GPU_FALLBACK_REASON")
        // Its own size, on the test display too.
        .env_remove("BACKCORD_UI_TEST_SIZE")
        .env_remove("BACKCORD_UI_TEST_CONTROL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let focused = Arc::new(AtomicBool::new(false));
    let calling = Arc::new(AtomicBool::new(false));
    if let Some(told) = child.stdout.take() {
        let (focused, calling) = (focused.clone(), calling.clone());
        let left = LEFT.with(Arc::clone);
        let room = room.to_owned();
        let heard = std::thread::Builder::new()
            .name("backcord-chatwin".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                /// The windows opened, each with a number of its own.
                static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                let window = OPENED.fetch_add(1, Ordering::Relaxed);
                hear(told, &word, window, &focused, &calling, &left);
                focused.store(false, Ordering::Relaxed);
                calling.store(false, Ordering::Relaxed);
                // It shares nothing any more.
                if said(&left).hides.remove(&room).is_some() {
                    SAID_LEFT.notify_one();
                }
                // What it armed and never sent mustn't take a later message.
                std::thread::sleep(LAST_SENT);
                disarm_timed_for(window, None);
            });
        if let Err(error) = heard {
            tracing::warn!(%error, "a chat window's focus isn't followed");
        }
    }
    let pipe = child.stdin.take();
    Ok(Open {
        process: pipe.map(|pipe| (child, pipe)),
        focused,
        calling,
    })
}

/// In the tests nothing starts: what was asked for is kept to read.
#[cfg(test)]
fn spawn(root: &Path, room: &str, preview: bool, on_cpu: bool) -> std::io::Result<Open> {
    if on_cpu {
        SPAWNED_ON_CPU.with_borrow_mut(|spawned| spawned.push(room.to_owned()));
    }
    SPAWNED.with_borrow_mut(|spawned| spawned.push((root.to_owned(), room.to_owned(), preview)));
    Ok(Open {
        process: None,
        focused: Arc::new(AtomicBool::new(false)),
        calling: Arc::new(AtomicBool::new(false)),
    })
}

#[cfg(test)]
thread_local! {
    /// The games this test's thread finds running.
    pub static RUNNING: tokio::sync::watch::Sender<own_activity::Running> =
        tokio::sync::watch::channel(own_activity::Running::default()).0;
    /// The lines this test's thread wrote its chat windows.
    pub static TOLD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The chat windows this test's thread asked for.
    pub static SPAWNED: RefCell<Vec<(PathBuf, String, bool)>> = const { RefCell::new(Vec::new()) };
    /// Those of them to draw on the CPU.
    pub static SPAWNED_ON_CPU: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The lines this test's thread wrote the main window as a chat window.
    pub static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Sets whether the chat window of `room` says it's in front.
#[cfg(test)]
pub fn set_focused(room: &str, focused: bool) {
    WINDOWS.with_borrow(|windows| {
        if let Some(open) = windows.get(room) {
            open.focused.store(focused, Ordering::Relaxed);
        }
    });
}

/// Has the chat window of `room` end as its own close button ends it: its
/// process is over, and nothing told this window.
#[cfg(test)]
pub fn end_by_hand(room: &str) {
    // This test's own program, which only lists its tests and ends.
    let mut child = std::process::Command::new(std::env::current_exe().expect("this test"))
        .arg("--list")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("a process");
    let pipe = child.stdin.take().expect("its input");
    child.wait().expect("its end");
    WINDOWS.with_borrow_mut(|windows| {
        windows.get_mut(room).expect("its window").process = Some((child, pipe));
    });
}

/// Sets whether the chat window of `room` says it's in a call.
#[cfg(test)]
pub fn set_calling(room: &str, calling: bool) {
    WINDOWS.with_borrow(|windows| {
        if let Some(open) = windows.get(room) {
            open.calling.store(calling, Ordering::Relaxed);
        }
    });
}

/// What a chat window says of its focus, as a line of its output.
fn focus_line(line: &str) -> Option<bool> {
    match line.trim() {
        "focus 1" => Some(true),
        "focus 0" => Some(false),
        _ => None,
    }
}

/// The line a chat window whose word is `word` says it's in a call with, or
/// no longer is.
fn call_line(word: &str, calling: bool) -> String {
    format!("call {word} {}", u8::from(calling))
}

/// What a line of a chat window's output says of its call; none without its
/// `word`, as a line of its log could hold an update back for good.
fn called_line(word: &str, line: &str) -> Option<bool> {
    match line.trim().strip_prefix("call ")?.strip_prefix(word)? {
        " 1" => Some(true),
        " 0" => Some(false),
        _ => None,
    }
}

/// A word nobody else knows, for a chat window's [`PARENT`] and where an
/// account's window listens (`account_lock.rs`). Each `RandomState` hashes
/// with keys the system made at random.
pub(crate) fn word() -> String {
    use std::hash::{BuildHasher, RandomState};
    let half = |at: u8| RandomState::new().hash_one(at);
    format!("{:016x}{:016x}", half(0), half(1))
}

/// Hands `heard` each whole line of `told`, until it ends. One past
/// [`LONGEST_LINE`] is left out to its end, and so is one cut short.
fn each_line(told: impl Read, mut heard: impl FnMut(&str)) {
    let mut told = std::io::BufReader::new(told);
    let mut line = Vec::new();
    let mut too_long = false;
    loop {
        line.clear();
        let most = LONGEST_LINE as u64;
        match told.by_ref().take(most).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let whole = line.ends_with(b"\n");
        if whole && !too_long {
            heard(&String::from_utf8_lossy(&line));
        }
        too_long = !whole;
    }
}

/// Follows what the chat window numbered `window` tells until it ends: its
/// focus, its call, and what it asks with its `word`. The rest, as its log,
/// is let by.
fn hear(
    told: impl Read,
    word: &str,
    window: u64,
    focused: &AtomicBool,
    calling: &AtomicBool,
    left: &Left,
) {
    each_line(told, |line| {
        if let Some(front) = focus_line(line) {
            focused.store(front, Ordering::Relaxed);
        } else if let Some(call) = called_line(word, line) {
            calling.store(call, Ordering::Relaxed);
        } else if let Some(ask) = asked_line(word, line) {
            ask.run(window, left);
        }
    });
}

/// The line a chat window whose word is `word` asks with.
fn ask_line(word: &str, ask: &Ask) -> String {
    json_line(&format!("ask {word}"), ask)
}

/// What a line of a chat window's output asks; none for one without its
/// `word`, or that isn't sound.
fn asked_line(word: &str, line: &str) -> Option<Ask> {
    let json = line
        .trim()
        .strip_prefix("ask ")?
        .strip_prefix(word)?
        .strip_prefix(' ')?;
    serde_json::from_str(json).ok().filter(Ask::sound)
}

/// Whether `room` is read in a chat window in front.
pub fn reading(room: &str) -> bool {
    WINDOWS.with_borrow(|windows| {
        windows
            .get(room)
            .is_some_and(|open| open.focused.load(Ordering::Relaxed))
    })
}

/// Whether a chat window still open is in a call, which ends with this
/// BACKCORD. One that died is in none, whatever it said last.
pub fn calling() -> bool {
    WINDOWS.with_borrow_mut(|windows| {
        windows
            .values_mut()
            .any(|open| open.calling.load(Ordering::Relaxed) && open.alive())
    })
}

/// Whether an alert stays untold here: all of them in a chat window, whose
/// sounds and notifications are the main window's; in the main window, a
/// message of a conversation read in its chat window in front.
pub fn hushes(alert: &backcord_core::chat::Alert) -> bool {
    // A stage's chat window doesn't show an invitation to speak there.
    let invited = alert.notice == Some(backcord_core::chat::OwnNotice::Invited);
    is_child() || (!alert.call && !invited && !alert.room.is_empty() && reading(&alert.room))
}

/// After each change. A chat window opens its conversation once the
/// account is there; the main window opens those kept again, once, with
/// "Open chat windows again at startup" on, and else forgets them.
pub fn sync(app: &App) -> Task<Message> {
    let state = app.client.state();
    let ready = crate::signin::workspace(app) && (state.preview || state.discord_online);
    if is_child() {
        tell_main(app);
        // Discord ended its login: signed out in the main window, or a new
        // password there. It can't connect again, and the sign-in is the
        // main window's.
        let refused = matches!(
            &state.discord_link,
            Some(DiscordLink::Failed(note)) if note == REFUSED_LOGIN
        );
        if refused && !OWN.with_borrow_mut(|own| std::mem::replace(&mut own.ended, true)) {
            return Task::done(Message::ChatWin(Event::Ended));
        }
        if ready
            && app.shell.window.is_some()
            && !OWN.with_borrow_mut(|own| std::mem::replace(&mut own.shown, true))
        {
            return Task::done(Message::ChatWin(Event::Show));
        }
        return Task::none();
    }
    close_others(app);
    open_lost(app);
    tell_guards();
    tell_commands();
    if !ready || !on(&app.layout.prefs) || RESTORED_ONCE.replace(true) {
        return Task::none();
    }
    let root = app.client.root();
    let kept = read_kept(root).open;
    if kept.is_empty() {
        return Task::none();
    }
    if !app.layout.prefs.chatwin_restore.unwrap_or(false) {
        keep(root, Change::NoneOpen);
        return Task::none();
    }
    RESTORING.set(kept.into_iter().take(RESTORED).collect());
    open_next(app)
}

/// Opens the next of the windows kept from before, and has the one after it
/// follow in a moment: each starts a process, which this window waits for,
/// and all at once they held it up just as it came. One the person opened
/// meanwhile stays where it is.
fn open_next(app: &App) -> Task<Message> {
    if !on(&app.layout.prefs) {
        RESTORING.with_borrow_mut(VecDeque::clear);
    }
    let next = RESTORING.with_borrow_mut(|rooms| {
        std::iter::from_fn(|| rooms.pop_front())
            .find(|room| !WINDOWS.with_borrow(|windows| windows.contains_key(room)))
    });
    let Some(room) = next else {
        return Task::none();
    };
    let (locked, prefs) = (app.lock.locked, &app.layout.prefs);
    let preview = app.client.state().preview;
    if let Err(error) = open_window(app.client.root(), &room, preview, locked, prefs, false) {
        tracing::warn!(%error, "could not open a chat window again");
    }
    if RESTORING.with_borrow(VecDeque::is_empty) {
        return Task::none();
    }
    crate::after(BETWEEN, Message::ChatWin(Event::OpenNext))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(room) => open(app, &room),
        Event::Show => {
            let Some(room) = child_room() else {
                return Task::none();
            };
            OWN.with_borrow_mut(|own| own.shown = true);
            // Listed on this computer, it's open since before Discord
            // answered: opened again, it would load again.
            if app.client.state().selected.as_ref() != Some(&room) {
                app.client.dispatch(Action::OpenChat(room));
            }
            app.sync()
        }
        Event::Front if is_child() => {
            // It may show another conversation by now, and it's this one
            // that was asked for. Not opened yet, it comes by itself.
            let back = child_room().filter(|room| {
                OWN.with_borrow(|own| own.shown)
                    && app.client.state().selected.as_ref() != Some(room)
            });
            let Some(room) = back else {
                return app.open_window();
            };
            app.client.dispatch(Action::OpenChat(room));
            Task::batch([app.sync(), app.open_window()])
        }
        Event::ParentGone if is_child() => {
            tracing::info!("the BACKCORD that opened this chat window ended");
            saves_its_account();
            app.quit()
        }
        Event::Close if is_child() => {
            tracing::info!("the main window is on another account; this chat window closes");
            saves_its_account();
            app.quit()
        }
        Event::Ended if is_child() => {
            tracing::info!("this chat window's login ended; it closes");
            // The tests' threads share the files' state.
            if !cfg!(test) {
                backcord_core::backcord_discord::cache::let_go();
            }
            app.quit()
        }
        Event::Lock { idle, after, hash } if is_child() => {
            // This window's settings are those of when it opened.
            let prefs = &mut app.layout.prefs;
            prefs.app_lock = Some(true);
            prefs.app_lock_after = Some(after);
            prefs.app_lock_password_hash = Some(hash);
            let event = if idle {
                crate::app_lock::Event::Check
            } else {
                crate::app_lock::Event::LockNow
            };
            crate::app_lock::update(app, event)
        }
        Event::Unlock if is_child() => crate::app_lock::open(app),
        Event::LockSet(set) if is_child() => {
            let prefs = &mut app.layout.prefs;
            prefs.app_lock = Some(set.on);
            prefs.app_lock_after = set.after;
            // One told of no password keeps its own: it could be locked, and
            // nothing would open it.
            if set.hash.is_some() {
                prefs.app_lock_password_hash = set.hash;
            }
            if set.on {
                // Locked, it stays so, and opens with the password as it is now.
                Task::none()
            } else {
                // Turned off with its password, in a main window that's open.
                crate::app_lock::open(app)
            }
        }
        Event::Secret(secret) if is_child() => {
            // At once: what's sent from here on goes as it says.
            backcord_core::security::told_secret_chat(&secret.room, secret.password, secret.send);
            app.client.dispatch(Action::RenderAgain);
            app.sync()
        }
        Event::Guards(guards) if is_child() => {
            guards.apply(&mut app.layout.prefs);
            app.client.dispatch(Action::RenderAgain);
            app.sync()
        }
        Event::StreamProof(proof) if is_child() => {
            let prefs = &mut app.layout.prefs;
            prefs.stream_proof = Some(proof.offered);
            prefs.stream_proof_blur = Some(proof.blur);
            prefs.stream_proof_blackout = Some(proof.blackout);
            app.stream_proof.above = proof.listens;
            app.told_stream_proof(proof.active, proof.turn)
        }
        Event::Hidden(turn) if is_child() => {
            app.stream_proof.heard = Some(turn);
            Task::none()
        }
        Event::Commands(commands) if is_child() => {
            OWN.with_borrow_mut(|own| own.commands = commands);
            Task::none()
        }
        Event::Games(games, looked) if is_child() => {
            own_activity::told_by_main(&games, looked);
            Task::none()
        }
        Event::OpenNext if !is_child() => {
            let next = open_next(app);
            Task::batch([next, app.sync()])
        }
        Event::GamesChanged => {
            tell_running();
            Task::none()
        }
        Event::Hushed(user, left) if is_child() => {
            app.layout.hushed.insert(user, left);
            app.sync()
        }
        Event::Rejoin(lost) if is_child() => {
            app.shell.lost_call = Some(lost);
            app.sync()
        }
        Event::SaidLeft if !is_child() => {
            let asks = app.hear_asks();
            Task::batch([asks, app.sync()])
        }
        Event::SaidLeft
        | Event::Hidden(_)
        | Event::Games(..)
        | Event::OpenNext
        | Event::Front
        | Event::ParentGone
        | Event::Close
        | Event::Ended
        | Event::Lock { .. }
        | Event::Unlock
        | Event::LockSet(_)
        | Event::Secret(_)
        | Event::Guards(_)
        | Event::StreamProof(_)
        | Event::Commands(_)
        | Event::Rejoin(_)
        | Event::Hushed(..) => Task::none(),
        Event::OnTop(on_top) => {
            if !is_child() {
                return Task::none();
            }
            OWN.with_borrow_mut(|own| own.on_top = on_top);
            keeps_placement(app);
            // Maximized, full screen or too small, the window's place isn't
            // kept, but Stay on Top is, with the place last kept.
            let changed = OWN.with_borrow_mut(|own| match &mut own.place {
                Some(place) if place.on_top != on_top => {
                    place.on_top = on_top;
                    Some(*place)
                }
                _ => None,
            });
            if let (Some(place), Some(room)) = (changed, child_room()) {
                keep(app.client.root(), Change::Place(room, place));
            }
            match app.shell.window {
                Some(id) => window::set_level(id, level(on_top)),
                None => Task::none(),
            }
        }
    }
}

fn level(on_top: bool) -> window::Level {
    if on_top {
        window::Level::AlwaysOnTop
    } else {
        window::Level::Normal
    }
}

/// The header's button: in the main window, the open conversation in a
/// window of its own; in a chat window, Stay on Top or Remove From Top.
pub fn header_button(
    prefs: &Prefs,
    selected: Option<&str>,
) -> Option<(Icon, &'static str, Message, bool)> {
    let tr = backcord_iced_kit::i18n::tr;
    if is_child() {
        let on_top = OWN.with_borrow(|own| own.on_top);
        return Some(if on_top {
            (
                Icon::PinOff,
                tr("Remove From Top"),
                Message::ChatWin(Event::OnTop(false)),
                true,
            )
        } else {
            (
                Icon::Pin,
                tr("Stay on Top"),
                Message::ChatWin(Event::OnTop(true)),
                false,
            )
        });
    }
    let room = selected.filter(|_| on(prefs))?;
    Some((
        Icon::Maximize,
        tr("Open in New Window"),
        Message::ChatWin(Event::Open(room.to_owned())),
        false,
    ))
}

// A chat window's part.

/// As a chat window starts: it takes the size, place and Stay on Top kept
/// for its conversation, with the desktop's own title bar, which shows its
/// name; and it follows the BACKCORD that opened it, to come forward when
/// asked and to end with it.
pub fn start_child(app: &mut App) -> Task<Message> {
    let Some(room) = child_room() else {
        return Task::none();
    };
    let kept = read_kept(app.client.root()).places.get(&room).copied();
    let zoom = app.shell.zoom;
    app.shell.own_title_bar = false;
    app.shell.gpu_notice = false;
    app.shell.settings_notice = None;
    app.shell.maximized = false;
    app.shell.position = kept.and_then(|place| place.position);
    app.shell.size = Some(match kept.filter(|_| !app.shell.fixed_size) {
        Some(place) if place.width > 0 && place.height > 0 => Size::new(
            (place.width as f32 / zoom).clamp(LEAST.width, MOST),
            (place.height as f32 / zoom).clamp(LEAST.height, MOST),
        ),
        _ if app.shell.fixed_size => app.shell.frame,
        _ => FIRST,
    });
    let on_top = kept.map_or_else(
        || app.layout.prefs.chatwin_on_top.unwrap_or(false),
        |place| place.on_top,
    );
    OWN.with_borrow_mut(|own| {
        own.on_top = on_top;
        own.place = kept;
    });
    if cfg!(test) {
        return Task::none();
    }
    if std::env::var_os(PARENT).is_none() {
        // Started by hand: there's no main window.
        saves_its_account();
        return Task::none();
    }
    let (sender, told) = tokio::sync::mpsc::unbounded_channel();
    let followed = std::thread::Builder::new()
        .name("backcord-chatwin".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Some(event) = told_line(&line)
                    && sender.send(event).is_err()
                {
                    return;
                }
            }
            // Its end of the pipe closed: the BACKCORD that held it is gone.
            sender.send(Event::ParentGone).ok();
        });
    if let Err(error) = followed {
        // It would go on without its lock and its chats' passwords.
        tracing::warn!(%error, "this chat window can't follow the BACKCORD that opened it");
        return Task::done(Message::ChatWin(Event::ParentGone));
    }
    Task::run(
        iced::futures::stream::unfold(told, |mut told| async move {
            let next = told.recv().await?;
            Some((next, told))
        }),
        Message::ChatWin,
    )
}

/// The main window no longer saves this chat window's account: this one does,
/// unless that one did as it left.
fn saves_its_account() {
    // The tests' threads share the files' state.
    if !cfg!(test) {
        backcord_core::backcord_discord::cache::main_window_ended();
    }
}

/// What a chat window's own window takes: its least size, and its level.
pub fn window_settings(settings: &mut window::Settings) {
    if !is_child() {
        return;
    }
    settings.min_size = Some(LEAST);
    settings.decorations = true;
    settings.level = level(OWN.with_borrow(|own| own.on_top));
}

/// A chat window keeps its size, its place and Stay on Top for its
/// conversation, in `chatwin.json`, where the main window keeps its own in
/// `layout.json`. Whether this is a chat window, which did.
pub fn keeps_placement(app: &mut App) -> bool {
    let Some(room) = child_room() else {
        return false;
    };
    let frame = app.shell.frame;
    if app.shell.window.is_none()
        || app.shell.full_screen
        || app.shell.maximized
        || app.shell.fixed_size
        || frame.width < LEAST.width
        || frame.height < LEAST.height
    {
        return true;
    }
    app.shell.size = Some(frame);
    let factor = app.window_factor();
    let place = Place {
        width: (frame.width * factor).round() as u32,
        height: (frame.height * factor).round() as u32,
        position: app.shell.position,
        on_top: OWN.with_borrow(|own| own.on_top),
    };
    if OWN.with_borrow_mut(|own| own.place.replace(place)) != Some(place) {
        keep(app.client.root(), Change::Place(room, place));
    }
    true
}

/// A chat window tells the BACKCORD that opened it, as either changes,
/// whether its conversation is read in front, so a message read here neither
/// sounds nor notifies there, and whether it's in a call, which an update
/// there waits for. Locked, or with another conversation or a screen shown,
/// nobody reads its own, and nothing else would tell of its messages.
pub fn tell_main(app: &App) {
    if !is_child() {
        return;
    }
    let state = app.client.state();
    // What's kept of its conversation shows before Discord answers, and has
    // none of the messages that come meanwhile.
    let front = app.shell.focused
        && OWN.with_borrow(|own| own.shown)
        && !app.lock.locked
        && !crate::call::dm::screen_over(app)
        && state.selected == child_room();
    let call = state.voice.active();
    let (front_changed, call_changed) = OWN.with_borrow_mut(|own| {
        (
            std::mem::replace(&mut own.front, front) != front,
            std::mem::replace(&mut own.call, call) != call,
        )
    });
    if front_changed {
        say(&format!("focus {}", u8::from(front)));
    }
    if call_changed {
        say(&call_line(&std::env::var(PARENT).unwrap_or_default(), call));
    }
    // Which one, should the main window lose the graphics card during it.
    let voice = crate::sync::discord_call();
    if OWN.with_borrow(|own| own.voice != voice)
        && let Some(room) = child_room()
    {
        OWN.with_borrow_mut(|own| own.voice.clone_from(&voice));
        ask_main(&Ask::Calling { room, call: voice });
    }
}

/// Writes the main window a line, when one opened this chat window.
#[cfg(not(test))]
fn say(line: &str) {
    if std::env::var_os(PARENT).is_none() {
        return;
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").and_then(|()| out.flush()).ok();
}

/// The tests keep what's said, and tell nobody.
#[cfg(test)]
fn say(line: &str) {
    SAID.with_borrow_mut(|said| said.push(line.to_owned()));
}

/// Asks the main window to do `ask`; whether it was told.
#[cfg(not(test))]
fn ask_main(ask: &Ask) -> bool {
    let Ok(word) = std::env::var(PARENT) else {
        return false;
    };
    let line = ask_line(&word, ask);
    if line.len() >= LONGEST_LINE {
        return false;
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
}

/// The tests keep what's asked, and tell nobody.
#[cfg(test)]
fn ask_main(ask: &Ask) -> bool {
    ASKED.with_borrow_mut(|asked| asked.push(ask.clone()));
    true
}

#[cfg(test)]
thread_local! {
    static ASKED: RefCell<Vec<Ask>> = const { RefCell::new(Vec::new()) };
    /// How many times this test's thread started the custom plug-ins.
    pub static PLUGINS_STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Hands the main window, on this test's thread too, what a chat window
/// asked it.
#[cfg(test)]
pub fn hear_asked() {
    let flag = AtomicBool::new(false);
    for ask in ASKED.take() {
        let line = ask_line("word", &ask) + "\n";
        LEFT.with(|left| hear(line.as_bytes(), "word", 96, &flag, &flag, left));
    }
}

/// Whether the main window was woken for what a chat window said of a mute.
#[cfg(test)]
pub fn said_left() -> bool {
    use iced::futures::FutureExt as _;
    SAID_LEFT.notified().now_or_never().is_some()
}

/// Starts the custom plug-ins, in the main window alone: run in each, they
/// answered a message twice and wrote over each other's
/// `backcord.store`, and one turned off went on in the chat windows.
pub fn start_plugins(root: &Path) {
    if is_child() {
        return;
    }
    #[cfg(test)]
    PLUGINS_STARTED.set(PLUGINS_STARTED.get() + 1);
    backcord_core::plugins::start(root.to_owned());
}

/// Runs a custom plug-in's command typed in `room`, in a chat window through
/// the main one. None when it isn't one; else whether it was run or handed
/// on.
pub fn run_command(typed: &str, room: &str) -> Option<bool> {
    if !is_child() {
        return backcord_core::plugins::run_command(typed, room).then_some(true);
    }
    let name = typed
        .trim()
        .strip_prefix('/')?
        .split(char::is_whitespace)
        .next()?;
    OWN.with_borrow(|own| own.commands.iter().any(|known| known == name))
        .then(|| {
            ask_main(&Ask::Command {
                room: room.to_owned(),
                text: typed.to_owned(),
            })
        })
}

/// Timed Messages in a chat window go in the main one's queue, which still
/// deletes them once this window is closed. Whether this is a chat window.
pub fn hand_timed(ask: TimedAsk<'_>) -> bool {
    if !is_child() {
        return false;
    }
    let ask = match ask {
        TimedAsk::Arm {
            channel,
            after_ms,
            held,
        } => Ask::Timed {
            channel: channel.to_owned(),
            after_ms,
            held_ms: u64::try_from(held.as_millis())
                .unwrap_or(LONGEST_HELD)
                .min(LONGEST_HELD),
        },
        TimedAsk::Disarm { channel } => Ask::Untimed {
            channel: channel.to_owned(),
        },
    };
    if !ask_main(&ask) {
        tracing::warn!("the main window can't be told of a timed message; it stays");
    }
    true
}

/// A chat window's close button: it's no longer one of the windows open,
/// which the main window opens again at its next start. It's on disk before
/// this BACKCORD ends ([`flush`]), and the main window opens the conversation
/// anew only after that, so it never takes that one off the list.
pub fn closing(app: &App) {
    let Some(room) = child_room() else {
        return;
    };
    keep(app.client.root(), Change::Closed(room));
}

/// A chat window's title: its conversation's name.
pub fn title(app: &App) -> Option<String> {
    if !is_child() {
        return None;
    }
    let state = app.client.state();
    let room = state
        .selected
        .as_ref()
        .and_then(|id| state.rooms.iter().find(|room| room.id == *id));
    Some(match room {
        Some(room) if room.direct || room.parent.is_some() || room.name.starts_with('#') => {
            format!("{} - BACKCORD", room.name)
        }
        Some(room) => format!("#{} - BACKCORD", room.name),
        None => backcord_iced_kit::i18n::tr("BACKCORD").to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_windows_focus_is_read_from_its_lines() {
        assert_eq!(focus_line("focus 1"), Some(true));
        assert_eq!(focus_line("focus 0\r"), Some(false));
        assert_eq!(focus_line("2026-12-08 INFO starting"), None);
    }

    #[test]
    fn a_chat_window_reads_what_the_main_one_tells_it() {
        assert!(matches!(told_line("front\r"), Some(Event::Front)));
        assert!(matches!(told_line("unlock"), Some(Event::Unlock)));
        assert!(matches!(told_line("close"), Some(Event::Close)));
        assert!(matches!(told_line("ended"), Some(Event::Ended)));
        assert!(matches!(
            told_line("idle 2 a$b"),
            Some(Event::Lock { idle: true, after: 2, hash }) if hash == "a$b"
        ));
        assert!(matches!(
            told_line("lock 0 a$b"),
            Some(Event::Lock { idle: false, .. })
        ));
        assert!(told_line("lock").is_none() && told_line("other").is_none());
    }

    #[test]
    fn a_password_and_the_switches_reach_a_chat_window_whole_or_close_it() {
        let secret = Secret {
            room: "discord:1:2".into(),
            password: Some("two words\nand \"more\" è".into()),
            send: true,
        };
        let line = json_line("secret", &secret);
        assert!(!line.contains('\n'));
        assert!(matches!(told_line(&line), Some(Event::Secret(told)) if told == secret));
        assert!(!format!("{secret:?}").contains("words"), "not in a log");
        let guards = Guards {
            opsec: true,
            ..Guards::now()
        };
        assert!(matches!(told_line(&guards.line()), Some(Event::Guards(told)) if told == guards));
        // One it can't read may be a password: it doesn't go on without it.
        for broken in ["secret", "secret {", "guards", "guards {}"] {
            assert!(matches!(told_line(broken), Some(Event::Close)), "{broken}");
        }
    }

    /// App Lock's settings come whole, or change nothing, and their hash
    /// stays out of a log.
    #[test]
    fn app_locks_settings_reach_a_chat_window_whole_or_not_at_all() {
        let set = LockSet {
            on: true,
            after: Some(0),
            hash: Some("pbkdf2-sha256$600000$salt$digest".into()),
        };
        let line = set.line();
        assert!(matches!(told_line(&line), Some(Event::LockSet(told)) if told == set));
        assert!(!format!("{:?}", Event::LockSet(set)).contains("digest"));
        for broken in ["lockset", "lockset {", "lockset {}", "lockset {\"on\":0}"] {
            assert!(told_line(broken).is_none(), "{broken}");
        }
    }

    /// What's typed can't end the line it goes on and begin another, and
    /// what isn't a chat window's, or is too much, asks nothing.
    #[test]
    fn a_chat_window_asks_on_one_line_that_cant_be_forged() {
        let timed = Ask::Timed {
            channel: "5".into(),
            after_ms: 3_600_000,
            held_ms: 0,
        };
        let forged = Ask::Command {
            room: "discord:1:2".into(),
            text: format!("/dado \r\n{}\u{2028}\0", ask_line("word", &timed)),
        };
        let line = ask_line("word", &forged);
        assert!(!line.contains(['\n', '\r']));
        assert_eq!(asked_line("word", &line), Some(forged));
        assert_eq!(asked_line("other", &line), None);
        assert_eq!(asked_line("word", "ask word {\"Later\":{}}"), None);
        let timed = |channel: &str, after_ms, held_ms| Ask::Timed {
            channel: channel.into(),
            after_ms,
            held_ms,
        };
        for unsound in [
            timed("../1", 5_000, 0),
            timed("5", 0, 0),
            timed("5", LONGEST_TIMED + 1, 0),
            timed("5", 5_000, LONGEST_HELD + 1),
        ] {
            assert_eq!(asked_line("word", &ask_line("word", &unsound)), None);
        }
        // A line past the most is left out whole, its end too; so is one
        // the window's end cut short.
        let told = format!("{}focus 0\nfocus 1\nfocus 0", "a".repeat(LONGEST_LINE));
        let mut heard = Vec::new();
        each_line(told.as_bytes(), |line| heard.push(line.to_owned()));
        assert_eq!(heard, ["focus 1\n"]);
        // Nor one of a window that lost the graphics card, for a call that
        // isn't Discord's.
        let lost = |user: &str, room: &str| Ask::Lost {
            room: "discord:1:5".into(),
            call: Some(LostCall {
                user: user.into(),
                room: room.into(),
                ..LostCall::default()
            }),
        };
        let line = ask_line("word", &lost("7", "discord:1:6"));
        assert_eq!(asked_line("word", &line), Some(lost("7", "discord:1:6")));
        assert_eq!(asked_line("other", &line), None);
        for (user, room) in [("@me:here", "discord:1:6"), ("7", "matrix:1")] {
            let line = ask_line("word", &lost(user, room));
            assert_eq!(asked_line("word", &line), None);
        }
        let untimed = ask_line(
            "word",
            &Ask::Untimed {
                channel: "5".into(),
            },
        );
        let (focused, calling) = (AtomicBool::new(false), AtomicBool::new(false));
        let told = format!("INFO a log's line\n{untimed}\nfocus 1\nask nonsense\n");
        hear(
            told.as_bytes(),
            "word",
            98,
            &focused,
            &calling,
            &Left::default(),
        );
        assert!(focused.load(Ordering::Relaxed), "the rest is let by");
    }

    /// An update waits for a chat window's call, but not for one that died
    /// in it, nor for what its log says.
    #[test]
    fn a_chat_windows_call_is_heard_until_it_ends_or_the_window_does() {
        let (focused, calling) = (AtomicBool::new(false), AtomicBool::new(false));
        let tell = |told: String| {
            hear(
                told.as_bytes(),
                "word",
                97,
                &focused,
                &calling,
                &Left::default(),
            );
            calling.load(Ordering::Relaxed)
        };
        assert!(!tell("call 1\ncall other 1\ncall word\n".into()));
        assert!(tell(call_line("word", true) + "\n"));
        assert!(!tell(call_line("word", false) + "\n"));

        // This test's own program, which only lists its tests and ends.
        let mut child = std::process::Command::new(std::env::current_exe().expect("this test"))
            .arg("--list")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("a process");
        let pipe = child.stdin.take().expect("its input");
        child.wait().expect("its end");
        let died = Open {
            process: Some((child, pipe)),
            focused: Arc::default(),
            calling: Arc::new(AtomicBool::new(true)),
        };
        WINDOWS.with_borrow_mut(|windows| windows.insert("discord:1:5".into(), died));
        assert!(!super::calling());
        WINDOWS.with_borrow_mut(HashMap::clear);
    }

    /// Both stayed in the chat window: a timed message whose window was
    /// closed never went, and the plug-ins ran in each window.
    #[test]
    fn a_chat_window_hands_on_timed_messages_and_commands() {
        let arm = TimedAsk::Arm {
            channel: "5",
            after_ms: 3_600_000,
            held: Duration::ZERO,
        };
        assert!(!hand_timed(arm), "the main window's own");
        set_child(Some("discord:1:5"));
        assert!(hand_timed(arm));
        assert!(hand_timed(TimedAsk::Disarm { channel: "5" }));
        assert_eq!(run_command("/dado 20", "discord:1:5"), None, "not known");
        let told = told_line(&json_line("commands", &["dado"]));
        let Some(Event::Commands(commands)) = told else {
            panic!("not the commands");
        };
        OWN.with_borrow_mut(|own| own.commands = commands);
        assert_eq!(run_command("/dado 20", "discord:1:5"), Some(true));
        assert_eq!(run_command("dado 20", "discord:1:5"), None);
        set_child(None);
        assert_eq!(
            ASKED.take(),
            [
                Ask::Timed {
                    channel: "5".into(),
                    after_ms: 3_600_000,
                    held_ms: 0,
                },
                Ask::Untimed {
                    channel: "5".into(),
                },
                Ask::Command {
                    room: "discord:1:5".into(),
                    text: "/dado 20".into(),
                },
            ]
        );
    }

    #[test]
    fn the_windows_kept_are_changed_one_key_at_a_time() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        assert_eq!(read_kept(root), Kept::default());
        keep(root, Change::Opened("10".into()));
        let place = Place {
            width: 800,
            height: 600,
            position: Some([40, -20]),
            on_top: true,
        };
        keep(root, Change::Place("10".into(), place));
        let kept = read_kept(root);
        assert_eq!(kept.open, ["10"]);
        assert_eq!(kept.places.get("10"), Some(&place));
        // A file that isn't one reads as nothing, and is set aside.
        std::fs::write(root.join(FILE), b"not json").expect("written");
        assert_eq!(read_kept(root), Kept::default());
        let aside = std::fs::read(root.join(format!("{FILE}.broken"))).expect("set aside");
        assert_eq!(aside, b"not json");
        keep(root, Change::Opened("11".into()));
        assert_eq!(read_kept(root).open, ["11"]);
    }

    /// A chat window moved and closed at once kept its place on one thread
    /// while the other took it off the list: either change could be lost, and
    /// the window came back at the next start.
    #[test]
    fn two_threads_that_change_the_windows_kept_lose_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::thread::scope(|scope| {
            for thread in 0..4 {
                scope.spawn(move || {
                    for number in 0..5 {
                        keep(root, Change::Opened(format!("{thread}{number}")));
                    }
                });
            }
        });
        let kept: Kept = kept_file::read(&root.join(FILE));
        assert_eq!(kept.open.len(), 20, "all on disk");
    }

    /// The window's thread waited for the file while another BACKCORD, or a
    /// scanner, had it. It waits no more, reads its own changes at once, and
    /// they land beside what the other wrote, in order.
    #[test]
    fn a_change_to_the_windows_kept_waits_for_no_other_backcord() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let on_disk = || kept_file::read::<Kept>(&root.join(FILE)).open;
        keep(root, Change::Opened("10".into()));
        // A program another test starts just then has the lock `keep` let go
        // of open too, until it runs.
        let theirs = kept_file::hold(&root.join(LOCK), HOLD_WAIT).expect("nobody has it");
        let started = Instant::now();
        hand(root, Change::Closed("10".into()));
        hand(root, Change::Opened("11".into()));
        let took = started.elapsed();
        assert!(took < HOLD_WAIT / 2, "the window waited {took:?}");
        assert_eq!(read_kept(root).open, ["11"]);
        assert!(!write_waiting(Some(root), false), "it's the other's now");
        assert_eq!(on_disk(), ["10"]);
        // What the other wrote meanwhile stays.
        std::fs::write(root.join(FILE), br#"{"open":["10","12"]}"#).expect("written");
        drop(theirs);
        assert!(write_waiting(Some(root), false));
        assert_eq!(on_disk(), ["12", "11"]);
        assert_eq!(read_kept(root).open, ["12", "11"]);
    }

    /// Closed and opened again, in that order; and what waits as BACKCORD ends
    /// is written though another has the file.
    #[test]
    fn what_waits_is_written_in_order_and_before_the_end() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let place = |width| Place {
            width,
            ..Place::default()
        };
        let _theirs = kept_file::hold(&root.join(LOCK), Duration::ZERO).expect("nobody has it");
        wait_to_write(root, Change::Opened("10".into()));
        wait_to_write(root, Change::Place("10".into(), place(500)));
        wait_to_write(root, Change::Closed("10".into()));
        wait_to_write(root, Change::Opened("10".into()));
        wait_to_write(root, Change::Place("10".into(), place(600)));
        assert!(write_waiting(Some(root), true));
        let kept: Kept = kept_file::read(&root.join(FILE));
        assert_eq!(kept.open, ["10"]);
        assert_eq!(kept.places.get("10"), Some(&place(600)));
        assert!(lock(&WAITING).iter().all(|waiting| waiting.root != root));
    }

    /// Its folder deleted, as by a reset, isn't made again for them.
    #[test]
    fn a_folder_thats_gone_isnt_made_again_for_the_windows_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path().join("gone");
        keep(&root, Change::Opened("10".into()));
        assert!(!root.exists());
        assert_eq!(read_kept(&root), Kept::default());
    }

    #[test]
    fn a_chat_windows_layout_shows_the_conversation_alone_and_runs_nothing() {
        let mut layout = Layout::default();
        layout.prefs.risky_on.insert("auto_reply".into(), true);
        layout.last_voice = Some(crate::layout::LastVoice {
            user: "1".into(),
            room: "discord:10:14".into(),
        });
        layout.prefs.chatwin = Some(true);
        layout.prefs.status_alerts = Some(true);
        layout.prefs.sysplus_keep_awake = Some(true);
        layout.prefs.secret_guard = Some(true);
        layout.prefs.undo_send = Some(true);
        layout.prefs.confirm_mentions = Some(true);
        layout.prefs.send_trail = Some(true);
        layout.prefs.mutual_scanner = Some(true);
        let saved_groups = crate::settings::reply_extras_page::ReplyExtras::SavedGroups.key();
        layout.prefs.mq3_on.insert(saved_groups.into(), true);
        chat_layout(&mut layout);
        assert_eq!(layout.last_voice, None, "the main window's call stays its");
        // Each would write its whole file over the main window's.
        assert_eq!(layout.prefs.send_trail, Some(false));
        assert_eq!(layout.prefs.mutual_scanner, Some(false));
        assert!(!layout.prefs.mq3_on.contains_key(saved_groups));
        assert_eq!(layout.prefs.status_alerts, Some(false));
        assert_eq!(crate::sysplus_awake::wanted(&layout.prefs, true), None);
        // What a message passes as it's sent is the chat window's too.
        assert!(crate::settings::sendguard_settings::secret_guard(&layout.prefs).is_some());
        assert!(crate::settings::sendguard_settings::undo_send(&layout.prefs).is_some());
        assert!(crate::settings::sendguard_settings::confirm_mentions(&layout.prefs).is_some());
        assert!(crate::conversation::hides_channels(&layout));
        assert!(crate::conversation::hides_card(&layout));
        assert_eq!(crate::conversation::navigation(&layout), 0.0);
        assert!(layout.prefs.risky_on.is_empty());
        assert!(!on(&layout.prefs), "a chat window opens none");
        assert!(layout.prefs.disable_all_sounds);
        assert!(!layout.prefs.checks_updates());
    }
}
