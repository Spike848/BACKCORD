//! App Lock over another account's window: it goes by the main one's until
//! it has a password of its own, and nothing but a password opens it.

use super::{shows, start};
use crate::{
    account_lock::{self, TOLD, Told, Whose},
    app::{App, Message},
    app_lock::{Event as Lock, armed},
    chatwin::LockSet,
    settings::{Event as Settings, Pref, Section},
};

const MAIN: &str = "open sesame";
const OTHER: &str = "another one";

fn hash(password: &str) -> String {
    backcord_core::security::lock_hash(password).expect("a hash")
}

fn set(on: bool, hash: &str) -> LockSet {
    LockSet {
        on,
        after: Some(1),
        hash: Some(hash.to_owned()),
    }
}

/// A data folder whose App Lock is on with `hash`, or that has none.
fn keep(folder: &tempfile::TempDir, hash: Option<&str>) {
    let layout = hash.map_or_else(
        || serde_json::json!({}),
        |hash| serde_json::json!({"app_lock": true, "app_lock_password_hash": hash}),
    );
    std::fs::write(folder.path().join("layout.json"), layout.to_string()).expect("written");
}

/// The main window's folder and, in it, that of another account's window.
fn folders() -> (tempfile::TempDir, tempfile::TempDir) {
    let main = tempfile::tempdir_in(super::local()).expect("test folder");
    let windows = main.path().join("windows");
    std::fs::create_dir_all(&windows).expect("its folder");
    let account = tempfile::Builder::new()
        .prefix("7")
        .tempdir_in(windows)
        .expect("test folder");
    (main, account)
}

fn tell(app: &mut App, told: Told) {
    let _ = app.update(Message::AppLock(Lock::Told(told)));
}

fn write(app: &mut App, password: &str) {
    let _ = app.update(Message::AppLock(Lock::Typed(password.into())));
    let _ = app.update(Message::AppLock(Lock::Unlock));
}

/// With the main window locked, another account's stayed readable.
#[test]
fn an_accounts_window_goes_by_the_main_ones_app_lock() {
    let (main, folder) = folders();
    let first = hash(MAIN);
    keep(&main, Some(&first));
    let mut app = start(&folder, true);
    assert!(app.lock.locked, "it starts locked");
    assert!(shows(&app, "BACKCORD is locked"));
    assert!(shows(&app, Whose::Main.words()), "whose password it asks");
    write(&mut app, "wrong one");
    assert!(app.lock.locked);
    write(&mut app, MAIN);
    assert!(!app.lock.locked, "the main window's password, here");

    tell(&mut app, Told::Lock(set(true, &first)));
    assert!(app.lock.locked, "with the main window");
    tell(&mut app, Told::Unlock(set(true, &first)));
    assert!(!app.lock.locked, "and opened with it");

    // The link lost locks it, and never opens it.
    tell(&mut app, Told::Lost);
    assert!(app.lock.locked);
    tell(&mut app, Told::Lost);
    assert!(app.lock.locked);

    // Changed in the main window: the one before opens it no more.
    tell(&mut app, Told::Set(set(true, &hash(OTHER))));
    assert!(app.lock.locked, "a new password opens nothing");
    write(&mut app, MAIN);
    assert!(app.lock.locked);
    write(&mut app, OTHER);
    assert!(!app.lock.locked);

    // Turned off there, with its password.
    let _ = app.update(Message::AppLock(Lock::LockNow));
    assert!(app.lock.locked);
    tell(&mut app, Told::Set(set(false, &first)));
    assert!(!app.lock.locked && !armed(&app.layout.prefs));
    tell(&mut app, Told::Lost);
    assert!(!app.lock.locked, "nothing to lock with");

    // Turned on there while this window is open.
    tell(&mut app, Told::Set(set(true, &first)));
    assert!(!app.lock.locked && armed(&app.layout.prefs));
    tell(&mut app, Told::Lock(set(true, &first)));
    assert!(app.lock.locked);

    // None of it is written in this window's own settings.
    crate::layout::flush(folder.path());
    let kept = std::fs::read_to_string(folder.path().join("layout.json")).unwrap_or_default();
    assert!(!kept.contains("app_lock"), "{kept}");
}

/// The main window's settings can't be read: this one locks, and opens once
/// they can.
#[test]
fn an_accounts_window_that_cant_read_the_main_ones_lock_starts_shut() {
    let (main, folder) = folders();
    std::fs::write(main.path().join("layout.json"), "{broken").expect("written");
    let mut app = start(&folder, true);
    assert!(app.lock.locked);
    assert!(shows(&app, Whose::Unread.words()), "what to do");
    write(&mut app, MAIN);
    assert!(app.lock.locked);
    keep(&main, Some(&hash(MAIN)));
    write(&mut app, MAIN);
    assert!(!app.lock.locked);
}

#[test]
fn an_accounts_window_with_its_own_password_keeps_to_it() {
    let (main, folder) = folders();
    let first = hash(MAIN);
    keep(&main, Some(&first));
    keep(&folder, Some(&hash(OTHER)));
    let mut app = start(&folder, true);
    assert!(app.lock.locked && !account_lock::borrows());
    assert!(shows(&app, Whose::Own.words()));
    tell(&mut app, Told::Unlock(set(true, &first)));
    tell(&mut app, Told::Set(set(false, &first)));
    write(&mut app, MAIN);
    assert!(app.lock.locked, "the main window's opens nothing here");
    write(&mut app, OTHER);
    assert!(!app.lock.locked);
    tell(&mut app, Told::Lock(set(true, &first)));
    assert!(!app.lock.locked);
}

/// Ending BACKCORD took the wrong passwords away, and each account's window
/// counted its own.
#[test]
fn wrong_passwords_are_counted_through_a_new_start_and_in_every_window() {
    let (main, folder) = folders();
    keep(&main, Some(&hash(MAIN)));
    let mut app = start(&folder, true);
    for _ in 0..4 {
        write(&mut app, "wrong one");
        assert!(!app.lock.waiting);
    }
    account_lock::forget_window();
    let mut app = start(&main, true);
    assert!(app.lock.locked && !app.lock.waiting);
    write(&mut app, "wrong one");
    assert!(app.lock.waiting, "the fifth, though the first here");

    // A new start waits too: with a wait no slow test outlasts.
    let tries = main.path().join(backcord_core::app_lock_file::TRIES);
    let long = format!(r#"{{"failures":9,"until":{}}}"#, u64::MAX);
    std::fs::write(&tries, long).expect("written");
    account_lock::forget_window();
    let mut app = start(&folder, true);
    assert!(app.lock.locked && app.lock.waiting);
    assert!(shows(&app, crate::app_lock::TOO_MANY));
    let _ = app.update(Message::AppLock(Lock::Waited));
    write(&mut app, MAIN);
    assert!(app.lock.locked && app.lock.waiting, "the wait isn't over");

    // Over, the right one opens it and starts the count again.
    std::fs::write(&tries, r#"{"failures":5,"until":0}"#).expect("written");
    let _ = app.update(Message::AppLock(Lock::Waited));
    write(&mut app, MAIN);
    assert!(!app.lock.locked);
    assert!(!tries.exists());
}

/// Settings there can't take the main window's lock away, and a password of
/// its own asks for the main one's.
#[test]
fn an_accounts_window_gets_its_own_lock_with_the_main_ones_password() {
    let (main, folder) = folders();
    keep(&main, Some(&hash(MAIN)));
    let mut app = start(&folder, true);
    write(&mut app, MAIN);
    let _ = app.update(Message::Settings(Settings::Open(Section::Security)));
    let current = |app: &mut App, password: &str| {
        let _ = app.update(Message::AppLock(Lock::CurrentPassword(password.into())));
    };
    current(&mut app, MAIN);
    let _ = app.update(Message::AppLock(Lock::TurnOff));
    let _ = app.update(Message::Settings(Settings::Pref(Pref::AppLock(false))));
    assert!(
        armed(&app.layout.prefs),
        "it's turned off in the main window"
    );

    current(&mut app, "wrong one");
    let _ = app.update(Message::AppLock(Lock::NewPassword(OTHER.into())));
    let _ = app.update(Message::AppLock(Lock::SetPassword));
    assert!(account_lock::borrows());
    current(&mut app, MAIN);
    let _ = app.update(Message::AppLock(Lock::SetPassword));
    assert!(!account_lock::borrows() && armed(&app.layout.prefs));

    // Kept: its next start goes by it.
    crate::layout::flush(folder.path());
    account_lock::forget_window();
    let mut app = start(&folder, true);
    assert!(app.lock.locked && !account_lock::borrows());
    write(&mut app, MAIN);
    assert!(app.lock.locked);
    write(&mut app, OTHER);
    assert!(!app.lock.locked);
}

/// What the main window tells: each lock, opening and change, and nothing
/// that opens them while it's locked itself.
#[test]
fn the_main_window_tells_the_accounts_windows_of_its_lock() {
    let (main, _folder) = folders();
    let first = hash(MAIN);
    keep(&main, Some(&first));
    let mut app = start(&main, true);
    let is = |told: &[Told], on: bool, hash: &str| {
        let [told] = told else { return false };
        let (Told::Lock(set) | Told::Idle(set) | Told::Set(set) | Told::Unlock(set)) = told else {
            return false;
        };
        set.on == on && set.hash.as_deref() == Some(hash)
    };
    let told = TOLD.take();
    assert!(matches!(told[..], [Told::Lock(_)]) && is(&told, true, &first));
    write(&mut app, "wrong one");
    let _ = app.update(Message::Nothing);
    assert!(TOLD.take().is_empty());
    write(&mut app, MAIN);
    let told = TOLD.take();
    assert!(matches!(told[..], [Told::Unlock(_)]) && is(&told, true, &first));
    let _ = app.update(Message::Nothing);
    assert!(TOLD.take().is_empty(), "nothing changed");
    let _ = app.update(Message::AppLock(Lock::LockNow));
    assert!(matches!(TOLD.take()[..], [Told::Lock(_)]));
    write(&mut app, MAIN);
    TOLD.take();

    let _ = app.update(Message::Settings(Settings::Open(Section::Security)));
    let _ = app.update(Message::AppLock(Lock::CurrentPassword(MAIN.into())));
    let _ = app.update(Message::AppLock(Lock::NewPassword(OTHER.into())));
    let _ = app.update(Message::AppLock(Lock::SetPassword));
    let second = app.layout.prefs.app_lock_password_hash.clone();
    let second = second.expect("a hash");
    assert_ne!(second, first);
    let told = TOLD.take();
    assert!(matches!(told[..], [Told::Set(_)]) && is(&told, true, &second));
    let _ = app.update(Message::AppLock(Lock::CurrentPassword(OTHER.into())));
    let _ = app.update(Message::AppLock(Lock::TurnOff));
    let told = TOLD.take();
    assert!(matches!(told[..], [Told::Set(_)]) && is(&told, false, &second));
}

/// A share started in an account's window hides the main window's chats, which
/// answers once they are; they come back once it's over, or the window that
/// shared is gone.
#[test]
fn an_accounts_window_that_shares_has_the_main_one_hide_first() {
    use crate::stream_proof::Event as Proof;
    use backcord_core::{stream_worker::Source, voice::Command};
    const SETTLED: std::time::Duration = std::time::Duration::from_millis(110);
    let tells = |app: &mut App, event: Proof| {
        let _ = app.update(Message::StreamProof(event));
    };
    let shown = |app: &mut App| {
        let window = app.shell.window.expect("its window");
        iced_runtime::work::presented(window, std::time::Instant::now());
        tells(app, Proof::Look);
        std::thread::sleep(SETTLED);
        tells(app, Proof::Look);
    };
    let (main_folder, folder) = folders();
    let mut main = start(&main_folder, true);
    let mut account = start(&folder, true);
    // Where each listens.
    for folder in [&main_folder, &folder] {
        std::fs::write(folder.path().join("app-lock.a.link"), "there").expect("written");
    }
    let shares = |account: &mut App| {
        let _ = account.share_hidden(Command::SwitchLive, Some(Source::Screen));
        shown(account);
    };
    TOLD.take();
    shares(&mut account);
    assert!(account.share_waits().is_some(), "the main window's show");
    assert!(TOLD.take().contains(&Told::Asks));
    tell(&mut main, Told::Asks);
    assert!(main.stream_hidden() && !main.stream_proof.active);
    shown(&mut main);
    shown(&mut account);
    assert!(account.share_waits().is_some(), "its own didn't answer yet");
    account_lock::say_covered(folder.path(), main.proof_lent().turn);
    shown(&mut main);
    shown(&mut account);
    assert!(account.share_waits().is_none());
    tells(&mut account, Proof::Look);
    tell(&mut main, Told::Asks);
    assert!(!main.stream_hidden(), "nothing is shared any more");

    // It crashed: nothing listens there any more.
    shares(&mut account);
    tell(&mut main, Told::Asks);
    assert!(main.stream_hidden());
    tells(&mut main, Proof::Check);
    assert!(main.stream_hidden(), "it's there");
    std::fs::remove_file(folder.path().join("app-lock.a.link")).expect("removed");
    tells(&mut main, Proof::Check);
    tells(&mut main, Proof::Check);
    assert!(!main.stream_hidden());

    // What an account's window is told of App Lock means nothing here.
    tell(&mut main, Told::Lock(set(true, &hash(MAIN))));
    tell(&mut main, Told::Lost);
    assert!(!main.lock.locked && !account_lock::borrows());
}

/// With the main window closed, an account's window that shares tells the
/// others itself, and waits for them.
#[test]
fn an_accounts_window_that_shares_tells_the_others_with_the_main_one_closed() {
    use backcord_core::{stream_worker::Source, voice::Command};
    let (main_folder, folder) = folders();
    let other = main_folder.path().join("windows").join("8");
    std::fs::create_dir_all(&other).expect("its folder");
    std::fs::write(other.join("app-lock.b.link"), "there").expect("written");
    let mut account = start(&folder, true);
    TOLD.take();
    let _ = account.share_hidden(Command::SwitchLive, Some(Source::Screen));
    let _ = account.update(Message::Nothing);
    let told = TOLD.take();
    let turn = account.proof_asks().turn;
    assert!(
        matches!(told[..], [Told::Proof(proof)] if proof.active && proof.blur && proof.turn == turn),
        "{told:?}"
    );
    assert!(!account_lock::above_covered(folder.path(), turn));
    account_lock::say_covered(&other, turn);
    assert!(account_lock::above_covered(folder.path(), turn));
    // It's called off: theirs come back.
    let _ = account.call_off_share().expect("it waited");
    let _ = account.update(Message::Nothing);
    let told = TOLD.take();
    assert!(
        matches!(told[..], [Told::Proof(proof)] if !proof.active),
        "{told:?}"
    );
}
