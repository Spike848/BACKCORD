//! The key the kept files are encrypted with, when the credential store
//! didn't give it as the login's files were asked for: it's asked for again
//! while BACKCORD runs. Until it comes nothing is written, least of all
//! plain: the drafts, the scheduled messages and the bookmarks wait in
//! memory, which the person is told once, and are written then.

use std::time::Instant;

use super::*;

/// How long until the key is asked for again: twice as long after each try,
/// up to the longest.
const AGAIN: Duration = Duration::from_secs(5);
const AGAIN_MOST: Duration = Duration::from_secs(60);
/// How long after a try in vain [`try_key`] doesn't ask: each may take the
/// store seconds, and several ask as BACKCORD closes.
const TRIED: Duration = Duration::from_secs(10);

/// Changes as the key comes.
static CAME: std::sync::LazyLock<watch::Sender<()>> =
    std::sync::LazyLock::new(|| watch::Sender::new(()));

/// Whether a login is linked whose files can't be read or written yet, as
/// their key hasn't come.
pub fn waits_for_key() -> bool {
    file().is_some() && current_login().is_some() && current_key().is_none()
}

/// Waits until the login's files have their key; at once when they do.
pub async fn key_comes() {
    let mut came = CAME.subscribe();
    came.wait_for(|()| !waits_for_key()).await.ok();
}

/// Asks for the key again on a thread of its own until it comes or another
/// login does, when [`load`] had none.
pub(crate) fn ask_key_again() {
    if !waits_for_key() {
        return;
    }
    let session = current_session();
    let spawned = std::thread::Builder::new()
        .name("backcord-key".into())
        .spawn(move || {
            let mut wait = AGAIN;
            let mut told = false;
            loop {
                std::thread::sleep(wait);
                wait = (wait * 2).min(AGAIN_MOST);
                if current_session() != session || !waits_for_key() {
                    return;
                }
                if let Ok(key) = crate::token::cache_key() {
                    key_came(session, key);
                    return;
                }
                // Again until a window hears it: it may still be opening.
                told = told || tell_not_kept(NotKept::NoKey);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the key of Discord's files isn't asked for again");
    }
}

/// Asks for the key now, before what waits for it is let go of: BACKCORD
/// closes, or the account changes. Whether the files have it.
pub fn try_key() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    if !waits_for_key() {
        return keeps_files();
    }
    let session = current_session();
    let mut last = lock(&LAST);
    if last.is_some_and(|at| at.elapsed() < TRIED) {
        return false;
    }
    if let Ok(key) = crate::token::cache_key() {
        key_came(session, key);
        return keeps_files();
    }
    *last = Some(Instant::now());
    false
}

/// The files of the login loaded as `session` are read and written with
/// `key` from now on. False when another login was loaded since, or the key
/// came already.
pub(super) fn key_came(session: u64, key: Key) -> bool {
    if !crate::secret::key_comes(|| publish(session, key)) {
        return false;
    }
    tracing::info!("the key of Discord's files came late; what waited for it is written");
    crate::service::auto_delete_key_came();
    CAME.send_replace(());
    wake_keeper();
    true
}

/// Has the files read with `key`, as [`key_came`] says. The lists read as
/// nothing without it and written whole go beside first, to go back in at the
/// next start ([`take_back`]), which joins two lists and loses nothing. The
/// rest is read again by who changes it: BadgeFarmer's ledger, of counts and
/// choices no two of which can be joined, isn't written before it's read.
///
/// The two lists are moved only by the BACKCORD they're of, never a chat
/// window: another's live file moved away came back at the next start, with
/// messages sent since shown as not sent. The messages waiting to be sent
/// are this one's while it holds them; nobody read them as nothing
/// otherwise. Those to delete, which nobody holds, are while no other
/// BACKCORD holds the first.
fn publish(session: u64, key: Key) -> bool {
    let main = !crate::service::chat_window();
    let held = waiting_held();
    // Held until they're moved.
    let free = (main && !held).then(hold_waiting).flatten();
    let _swapping = lock(&SWAPPING);
    let Some(login) = current_login() else {
        return false;
    };
    if current_session() != session || current_key().is_some() {
        return false;
    }
    let ours = [
        auto_delete_file().filter(|_| main && (held || free.is_some())),
        waiting_file().filter(|_| main && held),
    ];
    // A chat window that has them read nothing, which it doesn't write.
    if !main
        && held
        && let Some(file) = waiting_file()
    {
        lock(&UNREAD).insert(place_of(&file, &login));
    }
    for file in ours.into_iter().flatten() {
        let place = place_of(&file, &login);
        let stays = match sealed::owner(&place) {
            Ok(owner) => owner == login && put_beside(&place, &file).is_none(),
            Err(error) => passing(&error),
        };
        if stays {
            lock(&UNREAD).insert(place);
        }
    }
    *lock(&KEY) = Some(key);
    true
}
