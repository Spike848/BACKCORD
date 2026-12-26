//! The Discord token lives in the OS credential store, next to BACKCORD's Matrix
//! session, and never in Matrix. So does the key [`crate::cache`] encrypts
//! its files with.

use std::sync::{Mutex, OnceLock};

use anyhow::{Result, anyhow, bail};
use keyring::Entry;

const SERVICE: &str = "io.github.spike848.BACKCORD";
/// The linked Discord account, set by linking by QR code or by the developer
/// probe's store-token command.
const ACCOUNT: &str = "discord-token";
/// Where the first probe kept the token; moved to `ACCOUNT` when read.
const EARLIER_ACCOUNT: &str = "discord-probe-token";
/// The key of the files [`crate::cache`] keeps, in hex.
const CACHE_KEY: &str = "discord-cache-key";
/// The accounts whose logins BACKCORD keeps to switch to, as JSON of their
/// ids, the last used first. Each one's login, name and avatar are kept
/// apart, as [`Kept`] under `SAVED_TOKEN` and its id, so no entry nears the
/// 2,560 bytes (1,280 UTF-16 characters) one entry of Windows' credential
/// store holds, however long the names and avatars.
const SAVED: &str = "discord-accounts";
const SAVED_TOKEN: &str = "discord-token-";
/// The email address or phone number each account signs in with, as READY
/// gives it, under this and its id: an account Discord signed out shows on
/// the sign-in screen with it already typed, as Discord's own does.
const SIGN_IN_NAME: &str = "discord-sign-in-";
/// The key pair of an account's lasting verification codes in end-to-end
/// encrypted calls ([`crate::dave_keys`]), under this and its id.
const DAVE_KEY: &str = "discord-dave-key-";
/// The most accounts kept.
pub const MOST_SAVED: usize = 20;

/// A short fingerprint of a login for the log: it tells two logins apart
/// without showing either.
pub fn fingerprint(token: &str) -> String {
    use sha2::{Digest, Sha256};
    if token.is_empty() {
        return "none".to_owned();
    }
    let hash = Sha256::digest(token.as_bytes());
    format!(
        "{:02x}{:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2], hash[3]
    )
}

/// What is kept of a saved account under its own entry.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    token: String,
    name: String,
    #[serde(default)]
    avatar: Option<String>,
    /// Discord ended this login (signed out from Devices, a new password,
    /// a security check): the account stays, its name and picture, for the
    /// sign-in screen to offer signing in to it again, but with no login.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ended: bool,
    /// The logins this account had before whose files wait on this computer,
    /// as the cache names them, for the account's next one
    /// ([`claim`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
}

impl Kept {
    /// The logins whose files wait for `token`, this account's now: those
    /// noted, and the one kept until now.
    fn waiting(&self, token: &str) -> Vec<String> {
        let now = crate::cache::login_of(token);
        let mut waiting = self.files.clone();
        if !self.token.is_empty() {
            waiting.push(crate::cache::login_of(&self.token));
        }
        waiting.retain(|login| *login != now);
        waiting.dedup();
        waiting
    }
}

/// An account BACKCORD keeps a login for, to switch to without signing in
/// again: its id, name and avatar as last seen.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// An account Discord signed out of this device: offered on the sign-in
/// screen to sign in to again, its email address or phone number typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedOut {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// What it signs in with, when READY gave it.
    pub sign_in_name: Option<String>,
    /// How many accounts to switch to the list has before it.
    pub before: usize,
}

/// One More Window: this BACKCORD's own account, pinned for as long as it
/// runs, so another window's login never takes its place; none in the
/// usual window, which uses the linked account.
static PINNED: Mutex<Option<String>> = Mutex::new(None);
static PIN_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The environment variable a window of its own for an account is started
/// with, naming the saved account's id.
pub const WINDOW_ACCOUNT: &str = "BACKCORD_WINDOW_ACCOUNT";

/// Pins this BACKCORD to the saved account `id` for as long as it runs:
/// the linked account in the credential store stays as it is.
pub fn pin(id: &str) -> Result<()> {
    // Not one Discord signed out: pinned to no login, it would connect with
    // none and be refused.
    let kept = live(id)?.ok_or_else(|| anyhow!("BACKCORD keeps no login for account {id}"))?;
    *checked() = None;
    PIN_MODE.store(true, std::sync::atomic::Ordering::Relaxed);
    *PINNED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(kept.token);
    Ok(())
}

fn pinned() -> bool {
    PIN_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether what's kept stays in memory: with the test server, and in the unit
/// tests, which leave the computer's own credential store alone.
fn in_memory() -> bool {
    cfg!(test) || crate::client::test_server().is_some()
}

/// What the credential store would keep, while it stays in memory.
fn test_store() -> &'static Mutex<std::collections::HashMap<String, String>> {
    static STORE: OnceLock<Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(Mutex::default)
}

/// Asks the OS credential store again when it fails for a moment (a
/// service still starting with the system, a busy one), about two seconds
/// in all, rather than taking a passing failure for a login that's gone.
/// An entry that isn't there is an answer, given at once.
fn patiently<T>(mut ask: impl FnMut() -> keyring::Result<T>) -> keyring::Result<T> {
    const WAITS_MS: [u64; 4] = [100, 250, 500, 1000];
    let mut waits = WAITS_MS.iter();
    loop {
        match ask() {
            Err(keyring::Error::NoEntry) => return Err(keyring::Error::NoEntry),
            Err(error) => match waits.next() {
                Some(&wait) => {
                    tracing::warn!(%error, wait_ms = wait, "the OS credential store failed; asking again");
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                }
                None => return Err(error),
            },
            answer => return answer,
        }
    }
}

fn read(account: &str) -> Result<Option<String>> {
    read_as(account, true)
}

/// As [`read`], asked once when not `patient`: the lists the sign-in
/// screen shows are read on the window's thread, where two seconds of
/// asking again for each entry froze it for up to a minute.
fn read_as(account: &str, patient: bool) -> Result<Option<String>> {
    if in_memory() {
        return Ok(test_store()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(account)
            .cloned());
    }
    let entry = named(account)?;
    let answer = if patient {
        patiently(|| entry.get_password())
    } else {
        entry.get_password()
    };
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => bail!("could not read a saved account from the OS credential store"),
    }
}

fn write(account: &str, value: Option<&str>) -> Result<()> {
    if in_memory() {
        let mut store = test_store()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match value {
            Some(value) => store.insert(account.to_owned(), value.to_owned()),
            None => store.remove(account),
        };
        return Ok(());
    }
    let entry = named(account)?;
    match value {
        Some(value) => patiently(|| entry.set_password(value))
            .map_err(|_| anyhow!("could not save an account in the OS credential store")),
        None => match patiently(|| entry.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => bail!("could not remove an account from the OS credential store"),
        },
    }
}

/// The ids of the accounts kept, the last used first.
fn ids() -> Vec<String> {
    ids_as(true)
}

fn ids_as(patient: bool) -> Vec<String> {
    match read_as(SAVED, patient) {
        Ok(Some(list)) => serde_json::from_str(&list).unwrap_or_default(),
        Ok(None) => vec![],
        Err(error) => {
            tracing::warn!(%error, "could not read the saved Discord accounts");
            vec![]
        }
    }
}

/// The login [`ended`] was last told of, whose files [`forget`] leaves.
static ENDED: Mutex<Option<String>> = Mutex::new(None);

/// Held while the list of saved accounts is read and written back, so
/// two changes at once (a switch, an import, the sign-in saving its
/// account) don't each write the list as they read it, one's entry lost.
static LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The ids of the accounts kept, to change: a list that can't be read
/// stops the change rather than being written back empty, every saved
/// account lost with it.
fn ids_to_change() -> Result<Vec<String>> {
    let Some(list) = read(SAVED)? else {
        return Ok(vec![]);
    };
    match serde_json::from_str(&list) {
        Ok(ids) => Ok(ids),
        // One that can't be read is kept aside, for its logins to be found
        // by hand, and a new list begins: every change failing on it
        // would leave no way to save an account again.
        Err(error) => {
            tracing::warn!(%error, "the saved Discord accounts' list was unreadable; kept aside");
            write(&format!("{SAVED}.unreadable"), Some(&list))?;
            Ok(vec![])
        }
    }
}

/// What is kept of the saved account `id`, if anything.
fn kept(id: &str) -> Result<Option<Kept>> {
    kept_as(id, true)
}

fn kept_as(id: &str, patient: bool) -> Result<Option<Kept>> {
    Ok(read_as(&format!("{SAVED_TOKEN}{id}"), patient)?
        .and_then(|kept| serde_json::from_str(&kept).ok()))
}

/// The saved account `id`'s login, unless Discord ended it.
fn live(id: &str) -> Result<Option<Kept>> {
    Ok(kept(id)?.filter(|kept| !kept.ended))
}

/// Forgets the saved account `id`'s entry, what it signs in with and the
/// files it left here, unless it's the one linked.
fn drop_kept(id: &str) -> Result<()> {
    let entry = kept(id).ok().flatten();
    write(&format!("{SAVED_TOKEN}{id}"), None)?;
    // A window of its own has a data folder of its own.
    if let Some(entry) = entry.filter(|_| !pinned()) {
        for login in entry.waiting("") {
            crate::cache::forget_aside(&login);
        }
        crate::cache::forget_window(id);
    }
    write(&format!("{SIGN_IN_NAME}{id}"), None)?;
    write(&format!("{DAVE_KEY}{id}"), None)
}

/// The verification key kept for account `id`, as
/// [`crate::dave_keys`] wrote it.
pub(crate) fn dave_key(id: &str) -> Result<Option<String>> {
    read(&format!("{DAVE_KEY}{id}"))
}

pub(crate) fn keep_dave_key(id: &str, key: &str) -> Result<()> {
    write(&format!("{DAVE_KEY}{id}"), Some(key))
}

/// The accounts kept to switch to, the last used first.
pub fn saved() -> Vec<Saved> {
    // Bot Accounts: which of them are bots, for their badge.
    let mut bots = std::collections::HashSet::new();
    let saved = ids_as(false)
        .into_iter()
        .filter_map(|id| {
            let kept = kept_as(&id, false)
                .ok()
                .flatten()
                .filter(|kept| !kept.ended)?;
            if crate::botlogin::is_bot(&kept.token) {
                bots.insert(id.clone());
            }
            Some(Saved {
                id,
                name: kept.name,
                avatar: kept.avatar,
            })
        })
        .collect();
    crate::botlogin::listed(bots);
    saved
}

/// The accounts Discord signed out of this device, the last first, for the
/// sign-in screen to offer again.
pub fn signed_out() -> Vec<SignedOut> {
    let mut before = 0;
    ids_as(false)
        .into_iter()
        .filter_map(|id| {
            let kept = kept_as(&id, false).ok().flatten()?;
            if !kept.ended {
                before += 1;
                return None;
            }
            let sign_in_name = read_as(&format!("{SIGN_IN_NAME}{id}"), false)
                .ok()
                .flatten();
            Some(SignedOut {
                id,
                name: kept.name,
                avatar: kept.avatar,
                sign_in_name,
                before,
            })
        })
        .collect()
}

/// Keeps what `id` signs in with, its email address or phone number, for
/// the sign-in screen once Discord signs it out; written only when it
/// changed.
pub fn note_sign_in_name(id: &str, name: &str) -> Result<()> {
    let key = format!("{SIGN_IN_NAME}{id}");
    if read(&key)?.as_deref() == Some(name) {
        return Ok(());
    }
    write(&key, Some(name))
}

/// The id of the account `token` is a login of, which its first part is.
pub(crate) fn account_id(token: &str) -> Option<String> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let first = crate::botlogin::raw(token).split('.').next()?;
    let id = URL_SAFE_NO_PAD.decode(first.trim_end_matches('=')).ok()?;
    let id = String::from_utf8(id).ok()?;
    (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

/// Gives `token` what the account's logins before it kept on this computer:
/// its drafts, bookmarks, scheduled messages and the rest, set aside as
/// Discord signed it out ([`forget`]). `id` is the account's, when Discord
/// said it; else the login's own first part does. Before the login's files
/// are read; it writes to disk.
pub fn claim(id: Option<&str>, token: &str) {
    let Some(id) = id.map(str::to_owned).or_else(|| account_id(token)) else {
        return;
    };
    // A window of its own has other files than those noted.
    if !pinned() {
        claim_noted(&id, token);
    }
    claim_found(&id, token);
}

/// Gives `token` the files here no saved account's login owns, when the
/// account file with them is of the same account: what a login nobody noted
/// left, as one refreshed or ended in a window of its own, or before BACKCORD
/// noted them.
fn claim_found(id: &str, token: &str) {
    let ours = crate::cache::login_of(token);
    let mut found = crate::cache::account_files();
    found.retain(|(_, login)| *login != ours);
    if found.is_empty() {
        return;
    }
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for other in ids_as(false).iter().filter(|other| *other != id) {
        // Whose they are can't be told: another time.
        let Ok(entry) = kept_as(other, false) else {
            return;
        };
        if let Some(entry) = entry {
            let theirs = entry.waiting("");
            found.retain(|(_, login)| !theirs.contains(login));
        }
    }
    if found.is_empty() {
        return;
    }
    let Ok(key) = cache_key() else {
        return;
    };
    for (file, login) in found {
        if crate::cache::account_in(&file, &key).as_deref() == Some(id) {
            let all = crate::cache::adopt(&login, token);
            tracing::info!(all, "the account took over files an earlier login left");
        }
    }
}

/// [`claim`] for the logins noted with the account.
fn claim_noted(id: &str, token: &str) {
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Ok(Some(mut entry)) = kept_as(id, false) else {
        return;
    };
    let mut left = entry.waiting(token);
    if left.is_empty() {
        return;
    }
    left.retain(|earlier| !crate::cache::adopt(earlier, token));
    if left.is_empty() {
        tracing::info!("the account's new login took over its files");
    } else {
        tracing::warn!("some of the account's files are still its last login's");
    }
    // The one kept until now is told by its token as long as that stays.
    entry.files = left;
    let written = serde_json::to_string(&entry)
        .map_err(anyhow::Error::from)
        .and_then(|entry| write(&format!("{SAVED_TOKEN}{id}"), Some(&entry)));
    if let Err(error) = written {
        tracing::warn!(%error, "could not note that an account's files moved");
    }
}

/// Discord ended `account`'s login: its entry stays among the saved
/// accounts, in its place, its name and picture, but with no login, so
/// Switch Accounts and the sign-in screen offer it to sign in to again
/// rather than forgetting it. [`forget`], which follows, leaves its files
/// for its next login.
pub fn ended(account: &Saved) -> Result<()> {
    let linked = load().ok().filter(|token| !token.is_empty());
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut files = kept(&account.id)
        .ok()
        .flatten()
        .map_or_else(Vec::new, |entry| entry.waiting(""));
    let login = linked
        .as_deref()
        .map(crate::cache::login_of)
        .or_else(crate::cache::linked_login);
    ENDED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone_from(&login);
    if !pinned()
        && let Some(login) = login
        && !files.contains(&login)
    {
        files.push(login);
    }
    let kept = Kept {
        token: String::new(),
        name: account.name.clone(),
        avatar: account.avatar.clone(),
        ended: true,
        files,
    };
    let mut list = ids_to_change()?;
    write(
        &format!("{SAVED_TOKEN}{}", account.id),
        Some(&serde_json::to_string(&kept)?),
    )?;
    if list.contains(&account.id) {
        return Ok(());
    }
    for dropped in put_first(&mut list, &account.id, None) {
        drop_kept(&dropped)?;
    }
    save_list(&list)
}

/// Discord refused `token`, the saved account `id`'s, which isn't linked: the
/// account stays, signed out, for the sign-in screen to offer, and its files
/// wait for its next login. The linked login is left alone. False when it has
/// another login by now, or this is the one linked ([`ended`] is for that).
pub fn saved_ended(id: &str, token: &str) -> Result<bool> {
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(entry) = live(id)?.filter(|entry| entry.token == token) else {
        return Ok(false);
    };
    if load().is_ok_and(|linked| linked == token) {
        return Ok(false);
    }
    let kept = Kept {
        files: entry.waiting(""),
        token: String::new(),
        name: entry.name,
        avatar: entry.avatar,
        ended: true,
    };
    write(
        &format!("{SAVED_TOKEN}{id}"),
        Some(&serde_json::to_string(&kept)?),
    )?;
    Ok(true)
}

fn save_list(list: &[String]) -> Result<()> {
    if list.is_empty() {
        return write(SAVED, None);
    }
    write(SAVED, Some(&serde_json::to_string(list)?))
}

/// Puts `id` first in `list` and trims it to `MOST_SAVED`, the least
/// recently used going first but never `keep`; returns those dropped.
fn put_first(list: &mut Vec<String>, id: &str, keep: Option<&str>) -> Vec<String> {
    list.retain(|kept| kept != id);
    list.insert(0, id.to_owned());
    let mut dropped = Vec::new();
    while list.len() > MOST_SAVED {
        let Some(at) = list.iter().rposition(|kept| Some(kept.as_str()) != keep) else {
            break;
        };
        dropped.push(list.remove(at));
    }
    dropped
}

/// Keeps the linked account's login as `account`'s, to switch back to. The
/// account `keep`, about to be switched to, is never dropped to make room.
pub fn remember(account: &Saved, keep: Option<&str>) -> Result<()> {
    let token = load()?;
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let kept = Kept {
        // What an earlier login left and this one hasn't taken yet.
        files: kept(&account.id)?.map_or_else(Vec::new, |entry| entry.waiting(&token)),
        token,
        name: account.name.clone(),
        avatar: account.avatar.clone(),
        ended: false,
    };
    let mut list = ids_to_change()?;
    write(
        &format!("{SAVED_TOKEN}{}", account.id),
        Some(&serde_json::to_string(&kept)?),
    )?;
    for dropped in put_first(&mut list, &account.id, keep) {
        drop_kept(&dropped)?;
    }
    save_list(&list)
}

/// Keeps `token` as the saved account `account`'s login, as Import Tokens
/// does: it becomes the first to switch to, and the one used last stays.
pub fn keep_saved(account: &Saved, token: &str) -> Result<()> {
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let kept = Kept {
        token: token.to_owned(),
        name: account.name.clone(),
        avatar: account.avatar.clone(),
        ended: false,
        files: kept(&account.id)?.map_or_else(Vec::new, |entry| entry.waiting(token)),
    };
    let mut list = ids_to_change()?;
    write(
        &format!("{SAVED_TOKEN}{}", account.id),
        Some(&serde_json::to_string(&kept)?),
    )?;
    let last = list.first().cloned();
    for dropped in put_first(&mut list, &account.id, last.as_deref()) {
        drop_kept(&dropped)?;
    }
    save_list(&list)
}

/// The login kept for the saved account `id`, to sign in with from the
/// sign-in screen.
pub fn saved_login(id: &str) -> Result<String> {
    live(id)?
        .map(|kept| kept.token)
        .ok_or_else(|| anyhow!("BACKCORD no longer has that account's login"))
}

/// Links the saved account `id` in place of the one linked, whose login
/// stays where [`remember`] put it. What the cache kept stays, each login's
/// apart ([`crate::cache::load`]): the account switched to shows as it was
/// left, its avatar and everyone's at once.
///
/// It's written over the linked one, never after deleting it: when the
/// credential store won't take it, the account linked until now stays.
pub fn use_saved(id: &str) -> Result<()> {
    let kept = live(id)?.ok_or_else(|| anyhow!("BACKCORD no longer has that account's login"))?;
    store(&kept.token)
}

/// The linked account as [`remember`] takes it, for a switch before Discord
/// said whose login it is: its id from the login itself, its name and
/// picture as last kept, or else its id for a name. None without a login. An
/// error when the credential store can't say, or the login doesn't say whose
/// it is: there may be one, of which this is the only copy.
pub fn linked_account() -> Result<Option<Saved>> {
    let listed = || {
        let list = read(SAVED)?;
        Ok(list.map_or_else(Vec::new, |list| {
            serde_json::from_str(&list).unwrap_or_default()
        }))
    };
    whose(load(), listed, kept)
}

/// [`linked_account`], of the login `linked`, among those `listed` as
/// `kept` has them.
fn whose(
    linked: Result<String>,
    listed: impl FnOnce() -> Result<Vec<String>>,
    kept: impl Fn(&str) -> Result<Option<Kept>>,
) -> Result<Option<Saved>> {
    let token = match linked {
        Ok(token) if token.is_empty() => return Ok(None),
        Ok(token) => token,
        Err(error) if error.is::<NotLinked>() => return Ok(None),
        Err(error) => return Err(error),
    };
    // Kept already, as a bot's, whose id here isn't the one its login says.
    for id in listed()? {
        if let Some(entry) = kept(&id)?
            && entry.token == token
        {
            return Ok(Some(named_as_kept(id, Some(entry))));
        }
    }
    let id = account_id(&token).ok_or_else(|| anyhow!("the login doesn't say whose it is"))?;
    let entry = kept(&id)?;
    Ok(Some(named_as_kept(id, entry)))
}

fn named_as_kept(id: String, entry: Option<Kept>) -> Saved {
    match entry {
        Some(entry) => Saved {
            id,
            name: entry.name,
            avatar: entry.avatar,
        },
        None => Saved {
            name: id.clone(),
            id,
            avatar: None,
        },
    }
}

/// Links the saved account `id` for a start that names it, as Discord's
/// `--account` does: whether it switched. The linked account stays only
/// when it's `id`, or when its login isn't kept to switch back to, which
/// an error says.
pub fn link_at_start(id: &str) -> Result<bool> {
    let wanted = live(id)?.ok_or_else(|| anyhow!("BACKCORD keeps no login for account {id}"))?;
    match load() {
        Ok(linked) if linked == wanted.token => return Ok(false),
        Ok(linked) => {
            let kept_elsewhere = ids().iter().any(|other| {
                kept(other)
                    .ok()
                    .flatten()
                    .is_some_and(|kept| kept.token == linked)
            });
            if !kept_elsewhere {
                bail!("the linked account's login isn't kept to switch back to");
            }
        }
        Err(error) if error.is::<NotLinked>() => {}
        Err(error) => return Err(error),
    }
    use_saved(id)?;
    Ok(true)
}

/// Unlinks the account on this device without ending its session, for
/// another to sign in; a login [`remember`] kept stays, and what the cache
/// kept, as when switching.
pub fn park() -> Result<()> {
    switch_away()
}

/// Forgets the saved account `id` and its login.
pub fn forget_saved(id: &str) -> Result<()> {
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut list = ids_to_change()?;
    drop_kept(id)?;
    list.retain(|kept| kept != id);
    save_list(&list)
}

/// Forgets every saved account and its login, those Discord signed out too.
/// One that can't be forgotten doesn't keep the others.
pub fn forget_all_saved() {
    for id in ids() {
        if let Err(error) = forget_saved(&id) {
            tracing::warn!(%error, "could not forget a saved Discord account");
        }
    }
}

/// The linked login and what it kept, but not the saved accounts nor what
/// they left.
fn forget_linked(token: Option<&str>) -> Result<()> {
    crate::cache::forget(token);
    // The key stays: the windows of their own for other accounts (each its
    // own data folder) seal their files with the same one, and lost it
    // when one account logged out; this one's files are gone already.
    unlink()
}

/// The linked login alone, to switch to another: the cache and the key its
/// files are encrypted with stay, so a login switched back to reads its own.
/// Forgetting the cache here, as unlinking does, took the account's name and
/// avatar until Discord's READY, and every picture kept, which downloaded
/// again.
fn switch_away() -> Result<()> {
    unlink()
}

/// Forgets the linked login; the cache's key stays ([`forget_linked`]).
fn unlink() -> Result<()> {
    *checked() = None;
    if pinned() {
        *PINNED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        return Ok(());
    }
    *linked_here() = None;
    if crate::client::test_server().is_some() {
        *test_link()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        return Ok(());
    }
    delete_each([ACCOUNT, EARLIER_ACCOUNT], |account| {
        Entry::new(SERVICE, account)?.delete_credential()
    })
}

/// Deletes each of `accounts`, asked again when the store fails for a
/// moment; one that stays doesn't keep the others.
fn delete_each<const N: usize>(
    accounts: [&str; N],
    mut delete: impl FnMut(&str) -> keyring::Result<()>,
) -> Result<()> {
    let mut stayed = false;
    for account in accounts {
        match patiently(|| delete(account)) {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => stayed = true,
        }
    }
    if stayed {
        bail!("could not remove the token from the OS credential store");
    }
    Ok(())
}

fn entry() -> Result<Entry> {
    named(ACCOUNT)
}

fn named(account: &str) -> Result<Entry> {
    Entry::new(SERVICE, account).map_err(|_| anyhow!("could not access the OS credential store"))
}

/// With the test server, the link lasts while BACKCORD runs. It starts linked,
/// with [`crate::client::TEST_TOKEN`], unless `BACKCORD_DISCORD_TEST_UNLINKED` is
/// set, which shows linking against the fake.
fn test_link() -> &'static Mutex<Option<String>> {
    static LINK: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    LINK.get_or_init(|| {
        let unlinked = std::env::var_os("BACKCORD_DISCORD_TEST_UNLINKED").is_some();
        Mutex::new((!unlinked).then(|| crate::client::TEST_TOKEN.to_owned()))
    })
}

/// No Discord account is linked on this device, which [`load`] says rather
/// than failing.
#[derive(Debug)]
pub struct NotLinked;

impl std::fmt::Display for NotLinked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no Discord account is linked")
    }
}

impl std::error::Error for NotLinked {}

/// The login this BACKCORD signed in with when the OS credential store
/// wouldn't keep it ([`store_signed_in`]): it's the linked one while
/// BACKCORD runs, so the person gets in, and the next start asks for a
/// sign-in again.
static LINKED_HERE: Mutex<Option<String>> = Mutex::new(None);

fn linked_here() -> std::sync::MutexGuard<'static, Option<String>> {
    LINKED_HERE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Links the login a sign-in just got: [`store`], or, when the OS
/// credential store won't keep it (Windows' Credential Manager turned off
/// by a policy, a profile that can't save credentials, a store that keeps
/// failing), for as long as BACKCORD runs, so a sign-in Discord accepted
/// never leaves the person on the sign-in screen. Whether it was saved for
/// the next start.
pub fn store_signed_in(token: &str) -> Result<bool> {
    let token = clean(token)?;
    match store(&token) {
        Ok(()) => Ok(true),
        Err(error) => {
            tracing::error!(
                %error,
                "the OS credential store didn't keep the login; it lasts while BACKCORD runs"
            );
            *linked_here() = Some(token);
            Ok(false)
        }
    }
}

pub fn store(token: &str) -> Result<()> {
    let token = clean(token)?;
    *checked() = None;
    if pinned() {
        *PINNED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(token);
        return Ok(());
    }
    if crate::client::test_server().is_some() {
        *test_link()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(token);
        return Ok(());
    }
    let entry = entry()?;
    patiently(|| entry.set_password(&token))
        .map_err(|_| anyhow!("could not save the token in the OS credential store"))?;
    // Saved: the store has the linked login again.
    *linked_here() = None;
    Ok(())
}

/// Discord refreshed the login from `old` to `new`: the linked login
/// takes it, and so does every saved account that kept `old` (the one to
/// switch back to, a window of its own's), which would otherwise sign in
/// later with a login Discord had replaced.
pub fn refreshed(old: &str, new: &str) -> Result<()> {
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // A login only this run holds takes the new one too.
    {
        let mut here = linked_here();
        if here.as_deref() == Some(old) {
            *here = Some(new.to_owned());
        }
    }
    // The linked login takes it only while it's still the one replaced:
    // switched to another account meanwhile (the save tried again seconds
    // later), it would put the account switched from back in its place.
    match load() {
        Ok(linked) if linked == old || old.is_empty() => store(new)?,
        Ok(_) => tracing::info!("the login refreshed is no longer the linked one; it stays"),
        Err(error) if error.is::<NotLinked>() => {}
        Err(error) => return Err(error),
    }
    if old.is_empty() || old == new {
        return Ok(());
    }
    for id in ids() {
        if let Some(mut kept) = kept(&id)?.filter(|kept| kept.token == old) {
            // Its files are still the login's before: a window of its own
            // has others than the usual one, and here they're given over
            // after this, which BACKCORD may close before.
            kept.files = kept.waiting(new);
            new.clone_into(&mut kept.token);
            write(
                &format!("{SAVED_TOKEN}{id}"),
                Some(&serde_json::to_string(&kept)?),
            )?;
            tracing::info!(account = %id, "a saved account's login refreshed too");
        }
    }
    Ok(())
}

/// How many times this run's login was replaced by a new one.
static LOGIN_CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Goes up as [`load`] gives a new login for the same account (a new
/// password, say): what signed in by itself with the one before starts again.
pub fn login_changes() -> u64 {
    LOGIN_CHANGES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The login [`refreshed`] kept is the one to sign in with from now on.
pub fn login_changed() {
    LOGIN_CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The login [`check`] read and when, for [`load_checked`] to take.
static CHECKED: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);
/// How long after [`check`] its login is taken rather than read again.
const CHECKED_FOR: std::time::Duration = std::time::Duration::from_secs(10);

fn checked() -> std::sync::MutexGuard<'static, Option<(std::time::Instant, String)>> {
    CHECKED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether [`load`] gives a login, as the window asks before it opens. The
/// start that follows takes that one with [`load_checked`], so the
/// credential store, slow on some systems, is asked once.
pub fn check() -> Result<()> {
    let token = load()?;
    *checked() = Some((std::time::Instant::now(), token));
    Ok(())
}

/// The login [`check`] just read, once, unless the link changed since, or
/// [`load`]'s.
pub fn load_checked() -> Result<String> {
    // Let go of before `load`, which may store.
    let read = checked().take();
    match read {
        Some((at, token)) if at.elapsed() < CHECKED_FOR => Ok(token),
        _ => load(),
    }
}

pub fn load() -> Result<String> {
    if pinned() {
        return PINNED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .ok_or_else(|| NotLinked.into());
    }
    if crate::client::test_server().is_some() {
        return test_link()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .ok_or_else(|| NotLinked.into());
    }
    // This run's sign-in, which the credential store wouldn't keep, comes
    // before the login an earlier one left there.
    if let Some(token) = linked_here().clone() {
        return Ok(token);
    }
    let linked = entry()?;
    match patiently(|| linked.get_password()) {
        Ok(token) => return Ok(token),
        Err(keyring::Error::NoEntry) => {}
        Err(_) => bail!("could not read the token from the OS credential store"),
    }
    let earlier = named(EARLIER_ACCOUNT)?;
    match patiently(|| earlier.get_password()) {
        Ok(token) => {
            store(&token)?;
            let _ = named(EARLIER_ACCOUNT)?.delete_credential();
            Ok(token)
        }
        Err(keyring::Error::NoEntry) => Err(NotLinked.into()),
        Err(_) => bail!("could not read the token from the OS credential store"),
    }
}

/// The key [`crate::cache`] encrypts its files with, made the first time.
/// With the test server, always the same one, so what a run kept shows in
/// the next, as with Discord.
pub(crate) fn cache_key() -> Result<crate::cache::Key> {
    if in_memory() {
        return Ok([7; 32]);
    }
    // One made at a time: two first asks at once (the cookie saver and the
    // start) each made a key, and the files sealed with the one written
    // first never opened again.
    static MAKING: Mutex<()> = Mutex::new(());
    let _making = MAKING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry = named(CACHE_KEY)?;
    match patiently(|| entry.get_password()) {
        Ok(hex) => {
            if let Some(key) = crate::cache::read_key(&hex) {
                return Ok(key);
            }
        }
        Err(keyring::Error::NoEntry) => {}
        Err(_) => bail!("could not read the cache key from the OS credential store"),
    }
    // None yet, or one that isn't a key: what it encrypted can't be read.
    let key = crate::cache::new_key();
    patiently(|| entry.set_password(&crate::cache::write_key(&key)))
        .map_err(|_| anyhow!("could not save the cache key in the OS credential store"))?;
    Ok(key)
}

/// Forgets the linked account, and its saved login, which logging out
/// ends on Discord. One [`ended`] kept to sign in to again keeps its files
/// too, set aside for its next login. A saved entry that can't be forgotten
/// doesn't keep the link, which goes before that's said.
pub fn forget() -> Result<()> {
    // No login (a window pinned to none) matches every account Discord
    // signed out, which keep none: forgetting it forgets only the link.
    let token = load().ok().filter(|token| !token.is_empty());
    let login = token
        .as_deref()
        .map(crate::cache::login_of)
        .or_else(crate::cache::linked_login);
    // Just ended: its files stay even when its entry couldn't be written.
    let just_ended = ENDED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let mut waits = login.is_some() && just_ended == login;
    let mut forgotten = Ok(());
    for id in ids() {
        let Some(entry) = kept(&id).ok().flatten() else {
            continue;
        };
        if token.as_ref() == Some(&entry.token) {
            forgotten = forgotten.and(forget_saved(&id));
        } else if entry.ended
            && login
                .as_ref()
                .is_some_and(|login| entry.files.contains(login))
        {
            waits = true;
        }
    }
    if waits {
        crate::cache::set_aside();
        unlink()?;
    } else {
        forget_linked(token.as_deref())?;
    }
    forgotten
}

/// Accept the header value as copied from browser developer tools, with or
/// without surrounding quotes or whitespace.
pub fn clean(token: &str) -> Result<String> {
    let token = token.trim().trim_matches(['"', '\'']).trim();
    // Bot Accounts: a bot's login is its token after `Bot `.
    if crate::botlogin::is_bot(token) {
        return crate::botlogin::login(token)
            .ok_or_else(|| anyhow!("That doesn't look like a Discord token."));
    }
    if token.is_empty() || token.contains(char::is_whitespace) {
        bail!("That doesn't look like a Discord token.");
    }
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{MOST_SAVED, clean, patiently, put_first};

    /// A credential store failing for a moment is asked again, and its
    /// answer taken; no entry is an answer at once, never retried.
    #[test]
    fn a_passing_credential_store_failure_is_asked_again() {
        let mut asked = 0;
        let answer = patiently(|| {
            asked += 1;
            if asked < 3 {
                Err(keyring::Error::TooLong("test".into(), 1))
            } else {
                Ok("the login")
            }
        });
        assert_eq!(answer.ok(), Some("the login"));
        assert_eq!(asked, 3);

        let mut asked = 0;
        let answer: keyring::Result<()> = patiently(|| {
            asked += 1;
            Err(keyring::Error::NoEntry)
        });
        assert!(matches!(answer, Err(keyring::Error::NoEntry)));
        assert_eq!(asked, 1);
    }

    /// Signing out deletes both places a login may be in: a passing
    /// failure is asked again, and one that stays doesn't keep the other.
    #[test]
    fn a_login_that_would_not_go_never_keeps_the_other() {
        use super::delete_each;
        let mut failures = 1;
        let mut gone = vec![];
        let deleted = delete_each(["one", "two"], |account| {
            if failures > 0 {
                failures -= 1;
                return Err(keyring::Error::TooLong("test".into(), 1));
            }
            gone.push(account.to_owned());
            Ok(())
        });
        assert!(deleted.is_ok());
        assert_eq!(gone, ["one", "two"]);

        let mut gone = vec![];
        let deleted = delete_each(["one", "two", "three"], |account| match account {
            "one" => Err(keyring::Error::TooLong("test".into(), 1)),
            "two" => Err(keyring::Error::NoEntry),
            _ => {
                gone.push(account.to_owned());
                Ok(())
            }
        });
        assert!(deleted.is_err(), "it's said");
        assert_eq!(gone, ["three"]);
    }

    /// Switched before Discord said whose the login is, the account is kept
    /// under the name it had, or its id.
    #[test]
    fn an_account_switched_from_early_keeps_the_name_it_had() {
        use super::{Kept, named_as_kept};
        let entry = Kept {
            token: "t".into(),
            name: "alice".into(),
            avatar: Some("a.png".into()),
            ended: false,
            files: vec![],
        };
        let known = named_as_kept("1".into(), Some(entry));
        assert_eq!((known.id.as_str(), known.name.as_str()), ("1", "alice"));
        assert_eq!(known.avatar.as_deref(), Some("a.png"));
        let new = named_as_kept("2".into(), None);
        assert_eq!((new.id.as_str(), new.name.as_str()), ("2", "2"));
        assert_eq!(new.avatar, None);
    }

    /// A store that wouldn't say passed for no login: the switch wrote over
    /// the only copy.
    #[test]
    fn a_login_that_cant_be_told_is_no_missing_one() {
        use super::{Kept, NotLinked, whose};
        use anyhow::anyhow;
        let token = "MTIzNDU2Nzg5MDEyMzQ1Njc4.abc.def";
        let none = || Ok(vec![]);
        let kept_none = |_: &str| Ok(None);
        let locked = || anyhow!("the store is locked");
        assert!(
            whose(Err(NotLinked.into()), none, kept_none)
                .unwrap()
                .is_none()
        );
        assert!(whose(Ok(String::new()), none, kept_none).unwrap().is_none());
        let found = whose(Ok(token.into()), none, kept_none).unwrap().unwrap();
        assert_eq!(found.id, "123456789012345678");
        // The store fails at any step, or the login says nothing.
        assert!(whose(Err(locked()), none, kept_none).is_err());
        assert!(whose(Ok(token.into()), || Err(locked()), kept_none).is_err());
        assert!(whose(Ok(token.into()), none, |_: &str| Err(locked())).is_err());
        assert!(whose(Ok("a-bots".into()), none, kept_none).is_err());
        // One that says nothing, kept already.
        let bots = |_: &str| {
            Ok(Some(Kept {
                token: "a-bots".into(),
                name: "bot".into(),
                avatar: None,
                ended: false,
                files: vec![],
            }))
        };
        let found = whose(Ok("a-bots".into()), || Ok(vec!["7".into()]), bots);
        assert_eq!(found.unwrap().unwrap().id, "7");
    }

    #[test]
    fn an_ended_login_is_kept_apart_and_older_entries_read_as_live() {
        use super::Kept;
        let older: Kept = serde_json::from_str(r#"{"token":"t","name":"alice"}"#).unwrap();
        assert!(!older.ended);
        let ended = Kept {
            token: String::new(),
            name: "alice".into(),
            avatar: None,
            ended: true,
            files: vec!["earlier".into()],
        };
        assert_eq!(ended.waiting("now"), ["earlier"]);
        let written = serde_json::to_string(&ended).unwrap();
        assert!(serde_json::from_str::<Kept>(&written).unwrap().ended);
        // A live one is written as before, for an older BACKCORD to read.
        let live = serde_json::to_string(&older).unwrap();
        assert!(!live.contains("ended") && !live.contains("files"), "{live}");
        // Signed in to again with another login, its last one's files wait.
        assert_eq!(older.waiting("t"), Vec::<String>::new());
        assert_eq!(older.waiting("u"), [crate::cache::login_of("t")]);
    }

    #[test]
    fn a_login_says_whose_it_is() {
        // "123456789012345678" in base64.
        let token = "MTIzNDU2Nzg5MDEyMzQ1Njc4.abc.def";
        assert_eq!(
            super::account_id(token).as_deref(),
            Some("123456789012345678")
        );
        for token in ["", "test-token", "YWJj.x.y"] {
            assert_eq!(super::account_id(token), None, "{token}");
        }
    }

    #[test]
    fn the_account_switched_to_is_never_dropped_to_make_room() {
        let mut list: Vec<String> = (0..MOST_SAVED).map(|n| n.to_string()).collect();
        let oldest = list.last().unwrap().clone();
        // Linked by Add an Account, so not yet in the list.
        let dropped = put_first(&mut list, "new", Some(&oldest));
        assert_eq!(list.len(), MOST_SAVED);
        assert_eq!(list[0], "new");
        assert!(list.contains(&oldest));
        assert_eq!(dropped, [(MOST_SAVED - 2).to_string()]);
        // Without one to keep, the oldest goes.
        let dropped = put_first(&mut list, "newer", None);
        assert_eq!(dropped, [oldest]);
        // One already listed moves to the front, and none is dropped.
        assert!(put_first(&mut list, "3", None).is_empty());
        assert_eq!(list[0], "3");
    }

    /// A sign-in the credential store wouldn't keep is still the linked
    /// login while BACKCORD runs, ahead of whatever an earlier one left
    /// there.
    #[test]
    fn a_login_the_credential_store_would_not_keep_is_linked_while_backcord_runs() {
        *super::linked_here() = Some("this-run".into());
        assert_eq!(super::load().unwrap(), "this-run");
        *super::linked_here() = None;
    }

    #[test]
    fn cleans_copied_header_values() {
        assert_eq!(clean("  \"abc.def.ghi\"\n").unwrap(), "abc.def.ghi");
        assert!(clean("   ").is_err());
        assert!(clean("Bearer abc").is_err());
    }
}
