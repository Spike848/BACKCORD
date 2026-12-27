//! App Lock over the windows of other accounts. An account's window
//! (`status.rs`, Double Call in `call_tools.rs`) is a BACKCORD of its own, on the
//! folder `windows/ID` of the one that opened it, here the main one. With no
//! App Lock in its own settings it borrows the main one's: it reads it from
//! the main one's `layout.json` as it starts, so it starts locked, locks
//! as the main one locks, and opens with that password written in either.
//! With a password of its own it keeps to that. A BACKCORD on any other
//! folder (`--data-dir`) opens the same login, so with none of its own it
//! borrows the usual folder's the same way (`backcord_core::app_lock_file`),
//! but hears nothing of it after its start.
//!
//! The two aren't tied as a chat window is to its main one (`chatwin.rs`):
//! an account's window outlives the main one, which finds it again at its
//! next start. So it's the account's window that listens, on a pipe (a
//! socket off Windows) with a name nobody can guess, which it leaves in a
//! file in its folder; the main window writes it a line for each change.
//! What goes wrong on the way locks the window or leaves it as it is, and
//! never opens it. The password's hash goes on that pipe only, never in an
//! argument, the environment or a log.
//!
//! Stream Proof goes the same way ([`Told::Proof`]): an account's window has
//! chats of its own on the screen the main one shares. It answers in a file
//! in its folder once they're hidden, as the pipe goes one way only.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError, mpsc},
    time::{Duration, Instant},
};

use backcord_core::app_lock_file::{self, WINDOWS, main_of};
use iced::{
    Subscription, Task,
    futures::{Stream, stream},
};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    app_lock,
    chatwin::{self, LockSet, Proof},
    layout::Prefs,
};

/// The file an account's window leaves in its folder while it listens, with
/// where: a random word between these two.
const MARK: &str = "app-lock.";
const MARK_END: &str = ".link";
/// What its pipe or socket is called, before the same word.
#[cfg(windows)]
const PIPE: &str = r"\\.\pipe\backcord-app-lock-";
#[cfg(unix)]
const SOCKET: &str = "backcord-app-lock-";
/// The longest line taken, and how long one may take to come.
const LONGEST: usize = 4096;
const READ_FOR: Duration = Duration::from_secs(2);
/// How long a window that's there is tried, and how often.
const PATIENCE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(50);
/// How long after it could not listen a window tries again.
const AGAIN: Duration = Duration::from_secs(30);
/// In the folder of the accounts' windows while the main one hides its
/// chats: how, for a window that starts meanwhile.
const PROOF: &str = "stream-proof.json";
/// In an account's window's folder: the last time it hid its chats, as the
/// main window counts them.
const COVERED: &str = "stream-proof.done";

/// What the main window tells, each with App Lock's settings there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Told {
    /// It locked, or did for the time without use, which each window has its
    /// own of.
    Lock(LockSet),
    Idle(LockSet),
    /// Its settings changed.
    Set(LockSet),
    /// It was opened with its password.
    Unlock(LockSet),
    /// Whether the chats hide there, and how.
    Proof(Proof),
    /// This window couldn't hear the main one for a while, or not what it
    /// said: that may have been a lock.
    #[serde(skip)]
    Lost,
}

thread_local! {
    /// This window's own settings, while it borrows the main one's.
    static OWN: RefCell<Option<LockSet>> = const { RefCell::new(None) };
    /// This window's settings as the accounts' windows it opened know them.
    static SET: RefCell<Option<LockSet>> = const { RefCell::new(None) };
    /// This window started on the preview, which has no account to lock.
    static PREVIEWED: Cell<bool> = const { Cell::new(false) };
    /// Stream Proof as the accounts' windows were last told it.
    static PROVED: Cell<Option<Proof>> = const { Cell::new(None) };
}

/// The App Lock a window on `root` without one of its own is under: the
/// main one's, or when that has none and is an account's window too, that
/// of the one it belongs to; else that of the `usual` folders. One that
/// can't be read may be on: it locks, with a hash no password matches.
fn over(root: &Path, usual: &[PathBuf]) -> Option<LockSet> {
    let over = app_lock_file::over(root, usual)?;
    Some(over.set.map_or_else(
        || LockSet {
            on: true,
            after: None,
            hash: Some(String::new()),
        },
        |set| LockSet {
            on: set.on,
            after: set.after,
            hash: set.hash,
        },
    ))
}

/// The usual folders this window goes by. The preview has no account to
/// lock, and the tests never read the settings of whoever runs them.
fn usual(app: &App) -> Vec<PathBuf> {
    if cfg!(test) || app.client.state().preview {
        return Vec::new();
    }
    app_lock_file::usual_over(app.client.root())
}

/// The folder whose App Lock this window is under, where the wrong
/// passwords are counted, for every window that goes by it.
pub fn folder(app: &App) -> PathBuf {
    let root = app.client.root();
    let borrowed = (borrows() || chatwin::is_child())
        .then(|| app_lock_file::in_force(root, &usual(app)))
        .flatten();
    borrowed.map_or_else(|| root.to_owned(), |over| over.folder)
}

/// Whether this window goes by the main one's App Lock.
pub fn borrows() -> bool {
    OWN.with_borrow(Option::is_some)
}

/// Whose App Lock shuts this window, so the lock says what opens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Own,
    /// The main window's, which opens this one with it.
    Main,
    /// The usual folder's, in a BACKCORD started on another folder: its
    /// password opens this one, and nothing done there is heard here.
    Usual,
    /// One that can't be read: no password opens this window until it can.
    Unread,
}

impl Whose {
    /// What to do to open the window, in English.
    pub fn words(self) -> &'static str {
        match self {
            Self::Own => "Write your App Lock password to open it.",
            Self::Main => {
                "Write the App Lock password of BACKCORD's main window, or unlock that window: this one opens with it."
            }
            Self::Usual => {
                "Write the App Lock password of the BACKCORD you usually use on this computer."
            }
            Self::Unread => {
                "BACKCORD can't read its main window's settings, so no password opens this one yet. Open the main window, which repairs them, and unlock it. If this one stays locked, write that password here."
            }
        }
    }
}

pub fn whose(app: &App) -> Whose {
    let child = chatwin::is_child();
    if !child && !borrows() {
        Whose::Own
    } else if app.layout.prefs.app_lock_password_hash.as_deref() == Some("") {
        Whose::Unread
    } else if child || main_of(app.client.root()).is_some() {
        Whose::Main
    } else {
        Whose::Usual
    }
}

fn put(prefs: &mut Prefs, set: LockSet) {
    prefs.app_lock = Some(set.on);
    prefs.app_lock_after = set.after;
    prefs.app_lock_password_hash = set.hash;
}

/// Goes by `set`, the main window's, from here on: in memory only.
fn borrow(app: &mut App, set: LockSet) {
    let prefs = &mut app.layout.prefs;
    OWN.with_borrow_mut(|own| {
        own.get_or_insert_with(|| LockSet::of(prefs));
    });
    put(prefs, set);
}

/// As a window starts, before it locks: an account's window with no App
/// Lock of its own takes the main one's. So does a chat window of its,
/// which may open again while it's still locked.
pub fn start(app: &mut App) {
    PREVIEWED.set(app.client.state().preview);
    if !chatwin::is_child()
        && let Some(proof) = main_of(app.client.root()).and_then(proof_of)
    {
        app.start_lent(proof);
    }
    if !app_lock::armed(&app.layout.prefs)
        && let Some(set) = over(app.client.root(), &usual(app))
    {
        if chatwin::is_child() {
            put(&mut app.layout.prefs, set);
        } else {
            borrow(app, set);
        }
    }
}

/// The preview was left for the sign-in screen, which offers the saved
/// login: the window is under the usual folder's App Lock from here on.
pub fn left_preview(app: &mut App) -> Task<Message> {
    if !PREVIEWED.get() || app.client.state().preview {
        return Task::none();
    }
    let open = !app_lock::armed(&app.layout.prefs);
    start(app);
    if open {
        app_lock::shut(app)
    } else {
        Task::none()
    }
}

/// The main window's App Lock couldn't be read as this one started: it's
/// read again as a password is tried, or nothing would open this one
/// without the main window.
pub fn read_again(app: &mut App) {
    if borrows()
        && app.layout.prefs.app_lock_password_hash.as_deref() == Some("")
        && let Some(set) = over(app.client.root(), &usual(app))
    {
        borrow(app, set);
    }
}

/// A password was set here, with the main one's written: from here on this
/// window's App Lock is its own. Whether it wasn't.
pub fn make_own() -> bool {
    OWN.take().is_some()
}

/// An account's window hears the main one.
pub fn hear(app: &mut App, told: Told) -> Task<Message> {
    if let Told::Proof(proof) = told {
        return app.lent_stream_proof(proof);
    }
    let borrowed = borrows();
    // A chat window hears its own main one, and a password of this window's
    // own stays the only one.
    if chatwin::is_child() || (app_lock::armed(&app.layout.prefs) && !borrowed) {
        return Task::none();
    }
    let idle = matches!(told, Told::Idle(_));
    match told {
        Told::Lock(set) | Told::Idle(set) if set.armed() => {
            borrow(app, set);
            if app.lock.locked {
                return Task::none();
            }
            let event = if idle {
                app_lock::Event::Check
            } else {
                app_lock::Event::LockNow
            };
            app_lock::update(app, event)
        }
        // Locked, it stays so, and opens with the password as it is now.
        Told::Set(set) if set.armed() => {
            borrow(app, set);
            Task::none()
        }
        // Turned off with its password, in a main window that's open.
        Told::Set(_) if borrowed => {
            if let Some(own) = OWN.take() {
                put(&mut app.layout.prefs, own);
            }
            app_lock::open(app)
        }
        Told::Unlock(set) if borrowed && set.armed() && app.lock.locked => {
            borrow(app, set);
            chatwin::tell_unlocked();
            tell(app, Told::Unlock);
            app_lock::open(app)
        }
        Told::Lost if borrowed && !app.lock.locked => {
            app_lock::update(app, app_lock::Event::LockNow)
        }
        _ => Task::none(),
    }
}

// The main window's part.

/// Tells the accounts' windows open now what happened here, with App
/// Lock's settings.
pub fn tell(app: &App, what: fn(LockSet) -> Told) {
    if chatwin::is_child() {
        return;
    }
    let set = LockSet::of(&app.layout.prefs);
    SET.set(Some(set.clone()));
    send(app.client.root(), &what(set));
}

/// Tells them App Lock's settings when they changed: not while it's locked
/// here, as turned off they open the windows.
pub fn tell_set(app: &App) {
    if chatwin::is_child() || app.lock.locked {
        return;
    }
    let prefs = &app.layout.prefs;
    match SET.with_borrow(|told| told.as_ref().map(|told| told.is(prefs))) {
        Some(true) => {}
        Some(false) => tell(app, Told::Set),
        // Nothing changed since the start.
        None => SET.set(Some(LockSet::of(prefs))),
    }
}

/// Tells them whether the chats hide here, when that changed or they're asked
/// again.
pub fn tell_proof(app: &App) {
    if chatwin::is_child() {
        return;
    }
    let now = app.proof_lent();
    if PROVED.replace(Some(now)) == Some(now) {
        return;
    }
    // The tests tell nobody.
    if !cfg!(test) {
        keep_proof(app.client.root(), now);
        hand_out(app.client.root(), &Told::Proof(now));
    }
}

/// Leaves `proof` for the accounts' windows that start from now on.
fn keep_proof(root: &Path, proof: Proof) {
    let windows = root.join(WINDOWS);
    let place = windows.join(PROOF);
    let kept = if proof.active {
        if !windows.is_dir() {
            return;
        }
        serde_json::to_vec(&proof)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(&place, json))
    } else {
        std::fs::remove_file(&place)
    };
    if let Err(error) = kept
        && error.kind() != ErrorKind::NotFound
    {
        tracing::warn!(%error, "an account's window that starts now won't hide its chats");
    }
}

/// What the main window on `root` left there.
fn proof_of(root: &Path) -> Option<Proof> {
    let json = std::fs::read(root.join(WINDOWS).join(PROOF)).ok()?;
    serde_json::from_slice(&json).ok()
}

/// Whether every account's window open under `root` has shown its chats
/// hidden since it was asked for the `turn`th time.
pub fn all_covered(root: &Path, turn: u64) -> bool {
    chatwin::is_child()
        || marks(root).iter().all(|mark| {
            mark.parent()
                .and_then(|folder| std::fs::read_to_string(folder.join(COVERED)).ok())
                .is_some_and(|done| done.trim() == turn.to_string())
        })
}

/// This account's window, on `root`, shows its chats hidden, as the main one
/// asked for the `turn`th time.
pub fn say_covered(root: &Path, turn: u64) {
    if let Err(error) = std::fs::write(root.join(COVERED), turn.to_string()) {
        tracing::warn!(%error, "the main window can't be told that the chats are hidden");
    }
}

#[cfg(not(test))]
fn send(root: &Path, told: &Told) {
    hand_out(root, told);
}

/// The tests keep what's told, and tell nobody.
#[cfg(test)]
fn send(_root: &Path, told: &Told) {
    TOLD.with_borrow_mut(|all| all.push(told.clone()));
}

#[cfg(test)]
thread_local! {
    /// What this test's thread told the accounts' windows.
    pub static TOLD: RefCell<Vec<Told>> = const { RefCell::new(Vec::new()) };
}

/// Makes this test's thread another window's.
#[cfg(test)]
pub fn forget_window() {
    OWN.set(None);
    SET.set(None);
    PREVIEWED.set(false);
    TOLD.set(Vec::new());
}

/// Writes `told` to each window listening under `root`, on a thread for
/// each: in order, and with none waiting for another that doesn't answer.
fn hand_out(root: &Path, told: &Told) {
    static LINKS: Mutex<BTreeMap<PathBuf, mpsc::Sender<String>>> = Mutex::new(BTreeMap::new());
    let marks = marks(root);
    if marks.is_empty() {
        return;
    }
    let line = match serde_json::to_string(told) {
        Ok(line) => line + "\n",
        Err(error) => {
            tracing::warn!(%error, "the accounts' windows can't be told of App Lock");
            return;
        }
    };
    let mut links = LINKS.lock().unwrap_or_else(PoisonError::into_inner);
    links.retain(|mark, _| mark.exists());
    for mark in marks {
        let link = links.entry(mark.clone()).or_insert_with(|| follower(mark));
        if link.send(line.clone()).is_err() {
            tracing::warn!("an account's window can't be told of App Lock");
        }
    }
}

/// The files the accounts' windows under `root` left, each where it listens.
fn marks(root: &Path) -> Vec<PathBuf> {
    let Ok(windows) = std::fs::read_dir(root.join(WINDOWS)) else {
        return Vec::new();
    };
    windows
        .flatten()
        .filter_map(|window| std::fs::read_dir(window.path()).ok())
        .flat_map(Iterator::flatten)
        .filter(|file| {
            file.file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(MARK) && name.ends_with(MARK_END))
        })
        .map(|file| file.path())
        .collect()
}

/// The thread that writes the window that left `mark` its lines, until it's
/// gone.
fn follower(mark: PathBuf) -> mpsc::Sender<String> {
    let (sender, lines) = mpsc::channel::<String>();
    let spawned = std::thread::Builder::new()
        .name("backcord-app-lock".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            for line in lines {
                match deliver(&mark, &line) {
                    Ok(()) => {}
                    // It ended without taking its file with it.
                    Err(error) if gone(&error) => {
                        std::fs::remove_file(&mark).ok();
                        return;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "an account's window couldn't be told of App Lock");
                    }
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread to tell an account's window of App Lock");
    }
    sender
}

/// Whether nobody listens there any more.
fn gone(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::ConnectionRefused
    )
}

/// Writes `line` where `mark` says, again for a while when it's busy.
fn deliver(mark: &Path, line: &str) -> std::io::Result<()> {
    let place = std::fs::read_to_string(mark)?;
    let started = Instant::now();
    loop {
        match write_to(&place, line) {
            Err(error) if !gone(&error) && started.elapsed() < PATIENCE => {
                std::thread::sleep(RETRY);
            }
            done => return done,
        }
    }
}

#[cfg(windows)]
fn write_to(place: &str, line: &str) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    /// `SECURITY_IDENTIFICATION`: who listens may know who writes, not act
    /// as them.
    const IDENTIFICATION: u32 = 0x0001_0000;
    if !place.starts_with(PIPE) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut pipe = std::fs::OpenOptions::new()
        .write(true)
        .security_qos_flags(IDENTIFICATION)
        .open(place)?;
    pipe.write_all(line.as_bytes())?;
    // Until it's read. It was written: one that closed meanwhile has it.
    pipe.sync_all().ok();
    Ok(())
}

#[cfg(unix)]
fn write_to(place: &str, line: &str) -> std::io::Result<()> {
    let mut socket = std::os::unix::net::UnixStream::connect(place)?;
    socket.set_write_timeout(Some(READ_FOR))?;
    socket.write_all(line.as_bytes())
}

// The account's window's part.

/// An account's window hears the main one, now or once it starts again.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let root = app.client.root();
    if chatwin::is_child() || main_of(root).is_none() {
        return None;
    }
    Some(
        Subscription::run_with(root.to_owned(), |root| listen(root.clone()))
            .map(|told| app_lock::message(app_lock::Event::Told(told))),
    )
}

/// What the main window tells the account's window on `root`. When it can't
/// be heard, [`Told::Lost`] says so at once, and again once it can.
fn listen(root: PathBuf) -> impl Stream<Item = Told> + Send + 'static {
    let start = (root, None::<Link>, false);
    stream::unfold(start, |(root, mut link, mut lost)| async move {
        loop {
            if let Some(open) = &mut link {
                let heard = open.next().await;
                match heard {
                    Ok(told) => return Some((told, (root, link, lost))),
                    Err(error) => {
                        tracing::warn!(%error, "the main window's App Lock isn't heard");
                        return Some((Told::Lost, (root, None, true)));
                    }
                }
            }
            if lost {
                tokio::time::sleep(AGAIN).await;
            }
            match Link::open(&root) {
                Ok(open) => {
                    link = Some(open);
                    if std::mem::take(&mut lost) {
                        return Some((Told::Lost, (root, link, lost)));
                    }
                }
                Err(error) if !lost => {
                    tracing::warn!(%error, "the main window's App Lock can't be heard");
                    return Some((Told::Lost, (root, None, true)));
                }
                Err(_) => {}
            }
        }
    })
}

/// Where an account's window listens, and the file that says so.
struct Link {
    door: Door,
    mark: PathBuf,
}

impl Link {
    fn open(root: &Path) -> std::io::Result<Self> {
        let word = chatwin::word();
        let (door, place) = Door::open(&word)?;
        let link = Self {
            door,
            mark: root.join(format!("{MARK}{word}{MARK_END}")),
        };
        // Whole or not there, for who reads it meanwhile.
        let beside = root.join(format!("{MARK}{word}.tmp"));
        std::fs::write(&beside, place)?;
        std::fs::rename(&beside, &link.mark)?;
        Ok(link)
    }

    /// The next line; one that can't be read may have been a lock.
    async fn next(&mut self) -> std::io::Result<Told> {
        let from = self.door.answer().await?;
        let line = tokio::time::timeout(READ_FOR, read_line(&from))
            .await
            .unwrap_or_default();
        Ok(serde_json::from_slice(&line).unwrap_or(Told::Lost))
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        std::fs::remove_file(&self.mark).ok();
    }
}

#[cfg(windows)]
type Caller = tokio::net::windows::named_pipe::NamedPipeServer;
#[cfg(unix)]
type Caller = tokio::net::UnixStream;

async fn read_line(from: &Caller) -> Vec<u8> {
    let mut line = Vec::new();
    let mut part = [0; 512];
    while line.len() < LONGEST && !line.ends_with(b"\n") {
        if from.readable().await.is_err() {
            break;
        }
        match from.try_read(&mut part) {
            Ok(0) => break,
            Ok(read) => line.extend_from_slice(&part[..read]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => break,
        }
    }
    line
}

/// A named pipe only this machine's programs reach, which Windows lets only
/// this account's write to.
#[cfg(windows)]
struct Door {
    name: String,
    /// The instance the next caller gets: there's always one.
    next: Caller,
}

#[cfg(windows)]
impl Door {
    fn open(word: &str) -> std::io::Result<(Self, String)> {
        let name = format!("{PIPE}{word}");
        let next = Self::instance(&name, true)?;
        Ok((
            Self {
                name: name.clone(),
                next,
            },
            name,
        ))
    }

    fn instance(name: &str, first: bool) -> std::io::Result<Caller> {
        tokio::net::windows::named_pipe::ServerOptions::new()
            .access_outbound(false)
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create(name)
    }

    async fn answer(&mut self) -> std::io::Result<Caller> {
        self.next.connect().await?;
        let next = Self::instance(&self.name, false)?;
        Ok(std::mem::replace(&mut self.next, next))
    }
}

/// A socket only this account's programs may write to. It's outside the
/// data folder, whose path may be too long for a socket's.
#[cfg(unix)]
struct Door {
    listener: tokio::net::UnixListener,
    path: PathBuf,
}

#[cfg(unix)]
impl Door {
    fn open(word: &str) -> std::io::Result<(Self, String)> {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let path = folder.join(format!("{SOCKET}{word}"));
        let place = path.to_str().ok_or(ErrorKind::InvalidInput)?.to_owned();
        let door = Self {
            listener: tokio::net::UnixListener::bind(&path)?,
            path,
        };
        std::fs::set_permissions(&door.path, std::fs::Permissions::from_mode(0o600))?;
        Ok((door, place))
    }

    #[allow(
        clippy::needless_pass_by_ref_mut,
        reason = "Windows's pipe takes its next caller by it"
    )]
    async fn answer(&mut self) -> std::io::Result<Caller> {
        self.listener.accept().await.map(|(caller, _)| caller)
    }
}

#[cfg(unix)]
impl Drop for Door {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).ok();
    }
}

#[cfg(test)]
mod tests {
    use iced::futures::StreamExt;

    use super::*;

    fn set(on: bool, hash: &str) -> LockSet {
        LockSet {
            on,
            after: Some(1),
            hash: Some(hash.to_owned()),
        }
    }

    #[test]
    fn only_an_accounts_window_is_under_another() {
        let account = Path::new("data").join("windows").join("7");
        assert_eq!(main_of(&account), Some(Path::new("data")));
        assert_eq!(main_of(Path::new("data")), None);
        assert_eq!(main_of(&Path::new("data").join("windows")), None);
    }

    /// The nearest App Lock that's on, through a window opened by another
    /// account's; one that can't be read locks, and no password opens it.
    #[test]
    fn the_app_lock_over_a_window_is_the_nearest_or_shuts_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let account = root.join("windows").join("7");
        let nested = account.join("windows").join("8");
        std::fs::create_dir_all(&nested).expect("folders");
        assert_eq!(over(&nested, &[]), None, "no settings yet");
        std::fs::write(
            root.join("layout.json"),
            r#"{"app_lock":true,"app_lock_after":1,"app_lock_password_hash":"a"}"#,
        )
        .expect("written");
        assert_eq!(over(root, &[]), None, "the main window's own");
        assert_eq!(over(&account, &[]), Some(set(true, "a")));
        assert_eq!(over(&nested, &[]), Some(set(true, "a")));
        // Another data folder goes by the usual one's.
        let usual = [root.to_owned()];
        assert_eq!(over(Path::new("other"), &usual), Some(set(true, "a")));
        std::fs::write(root.join("layout.json"), "{broken").expect("written");
        let shut = over(&account, &[]).expect("locks");
        assert!(shut.armed());
        let hash = shut.hash.expect("a hash");
        assert!(!backcord_core::security::lock_matches("", &hash));
        assert!(root.join("layout.json").exists(), "left as it is");
    }

    /// The main window shares its screen only once each account's window open
    /// said it hid its chats this time, and one that starts later finds out.
    #[test]
    fn every_accounts_window_answers_before_a_screen_is_shared() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        assert!(all_covered(root, 5), "none is open");
        let account = root.join("windows").join("7");
        std::fs::create_dir_all(&account).expect("folders");
        assert!(all_covered(root, 5), "it isn't open");
        std::fs::write(account.join(format!("{MARK}a{MARK_END}")), "there").expect("written");
        assert!(!all_covered(root, 5));
        say_covered(&account, 4);
        assert!(!all_covered(root, 5), "an earlier time");
        say_covered(&account, 5);
        assert!(all_covered(root, 5));
        let mut proof = Proof {
            active: true,
            offered: true,
            blur: true,
            blackout: false,
            turn: 5,
        };
        keep_proof(root, proof);
        assert_eq!(proof_of(root), Some(proof));
        proof.active = false;
        keep_proof(root, proof);
        assert_eq!(proof_of(root), None);
    }

    #[test]
    fn the_hash_stays_out_of_a_log() {
        assert!(!format!("{:?}", Told::Lock(set(true, "digest"))).contains("digest"));
    }

    /// Over the real pipe or socket: in order, whoever writes, with a line
    /// that can't be read taken for a lost one; and a window that died
    /// without taking its file away is forgotten.
    #[test]
    fn an_accounts_window_hears_the_main_one_in_order() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let account = root.join("windows").join("7");
        std::fs::create_dir_all(&account).expect("folders");
        let stale = account.join(format!("{MARK}stale{MARK_END}"));
        #[cfg(windows)]
        let nowhere = format!("{PIPE}nobody-listens-here");
        #[cfg(unix)]
        let nowhere = root.join("nobody").to_str().expect("a path").to_owned();
        std::fs::write(&stale, nowhere).expect("written");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let mut heard = Box::pin(listen(account.clone()));
            // It listens from the first time it's asked.
            let waits = tokio::time::timeout(Duration::from_millis(100), heard.next()).await;
            assert!(waits.is_err(), "nothing told yet");
            let told = [
                Told::Lock(set(true, "a")),
                Told::Unlock(set(true, "a")),
                Told::Idle(set(true, "a")),
                Told::Set(set(false, "a")),
                Told::Proof(Proof {
                    active: true,
                    offered: true,
                    blur: true,
                    blackout: false,
                    turn: 5,
                }),
            ];
            for told in &told {
                hand_out(root, told);
            }
            for told in told {
                let next = tokio::time::timeout(PATIENCE, heard.next()).await;
                assert_eq!(next.expect("in time"), Some(told));
            }
            let mark = marks(root)
                .into_iter()
                .find(|mark| *mark != stale)
                .expect("its file");
            let written = std::thread::spawn(move || deliver(&mark, "nonsense\n"));
            let next = tokio::time::timeout(PATIENCE, heard.next()).await;
            assert_eq!(next.expect("in time"), Some(Told::Lost));
            written.join().expect("the thread").expect("written");
        });
        let started = Instant::now();
        while !marks(root).is_empty() && started.elapsed() < PATIENCE {
            std::thread::sleep(RETRY);
        }
        assert!(marks(root).is_empty(), "neither file is left");
    }
}
