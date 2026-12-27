//! Reading and writing the files sealed with the login's key.

use super::*;

/// Deletes what this login kept as `file`, if it's this login's: there may be
/// another's in its place, or one that couldn't be read when it was wanted,
/// and neither goes for having nothing to keep. Without the login's key
/// nothing was read, so nothing is deleted.
pub(super) fn delete_mine(file: &Path) -> std::io::Result<()> {
    let _swapping = lock(&SWAPPING);
    delete_mine_held(file)
}

/// [`delete_mine`] with [`SWAPPING`] held.
pub(super) fn delete_mine_held(file: &Path) -> std::io::Result<()> {
    let Some(login) = current_login().filter(|_| keeps_files()) else {
        return Ok(());
    };
    let kept = place_of(file, &login);
    if unread(&kept) {
        return Err(std::io::Error::other(
            "the one kept couldn't be read, so it stays",
        ));
    }
    match sealed::owner(&kept) {
        Ok(owner) if owner == login => std::fs::remove_file(&kept),
        Err(error) if passing(&error) => Err(error),
        _ => Ok(()),
    }
}

/// Deletes `owner`'s `file`, wherever its files are by now; one that couldn't
/// be read when it was wanted stays.
pub(super) fn delete_for(file: &Path, owner: &Owner) {
    let _swapping = lock(&SWAPPING);
    if owner.forgotten() {
        return;
    }
    let (place, login) = place_for(file, owner);
    if !unread(&place) && sealed::owner(&place).is_ok_and(|whose| whose == login) {
        delete_kept(&place);
    }
}

/// Moves `from` to `to`, making its folder first; whether it did.
pub(super) fn move_file(from: &Path, to: &Path) -> bool {
    if let Some(folder) = to.parent()
        && let Err(error) = std::fs::create_dir_all(folder)
    {
        tracing::warn!(%error, "could not set a Discord login's files aside");
        return false;
    }
    if let Err(error) = std::fs::rename(from, to) {
        tracing::warn!(%error, "could not set a Discord login's files aside");
        return false;
    }
    true
}

/// Writes `bytes` to `file` sealed with this computer's key, as what
/// `owner` names is. Without a key nothing is written, least of all plain.
pub(crate) fn write_owned(file: &Path, owner: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let Some(key) = current_key() else {
        anyhow::bail!("there's no key to encrypt it with");
    };
    seal_owned(file, &key, owner, bytes)
}

pub(crate) fn seal_owned(file: &Path, key: &Key, owner: &str, bytes: &[u8]) -> anyhow::Result<()> {
    write_lasting(file, true, |writer| {
        let mut sealing = sealed::seal(writer, key, &hash(owner))?;
        sealing.write_all(bytes)?;
        sealing.finish()?;
        Ok(())
    })
}

/// What [`write_owned`] kept in `file` for `owner`; none for anyone else.
pub(crate) fn read_owned(file: &Path, owner: &str) -> Option<Vec<u8>> {
    open_owned(file, &current_key()?, owner)
}

pub(crate) fn open_owned(file: &Path, key: &Key, owner: &str) -> Option<Vec<u8>> {
    let (whose, mut opening) = sealed::open(file, key).ok()?;
    if whose != hash(owner) {
        return None;
    }
    let mut bytes = Vec::new();
    opening.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// What `file` holds for this login, as it reads: none when it's missing,
/// another login's, or doesn't read with this key. When the system won't
/// read it (an antivirus or a backup holding it), it's asked again for a
/// moment; after that it's none too, and [`write_sealed`] leaves the file
/// alone, since what it holds is still good.
pub(super) fn read_sealed<T: DeserializeOwned>(file: &Path, what: &str) -> Option<T> {
    let file = mine(file);
    read_with(&file, what, || open_sealed(&file))
}

/// [`read_sealed`] of what `owner` kept in `file` with `key`, wherever its
/// files are by now; and where that is, and the login it's under.
pub(super) fn read_for<T: DeserializeOwned>(
    file: &Path,
    what: &str,
    owner: &Owner,
    key: &Key,
) -> (Option<T>, PathBuf, String) {
    let (place, login) = {
        let _swapping = lock(&SWAPPING);
        place_for(file, owner)
    };
    let read = read_with(&place, what, || {
        let (whose, opening) = sealed::open(&place, key)?;
        if whose != login {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        Ok(opening)
    });
    (read, place, login)
}

/// Reads the `file` that `open` opens, as [`read_sealed`] says.
fn read_with<T: DeserializeOwned>(
    file: &Path,
    what: &str,
    open: impl Fn() -> std::io::Result<sealed::Opening<std::fs::File>>,
) -> Option<T> {
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    loop {
        // An error of the system's own comes out of serde_json as it was.
        let read = open()
            .and_then(|opening| {
                let length = opening.length();
                packed::read(opening, length)
            })
            // Whole in memory while it reads, which takes a fraction of the
            // time of reading it a byte at a time.
            .and_then(|json| serde_json::from_slice(&json).map_err(std::io::Error::from));
        let error = match read {
            Ok(value) => {
                lock(&UNREAD).remove(file);
                return Some(value);
            }
            Err(error) => error,
        };
        if passing(&error) {
            if let Some(wait) = waits.next() {
                std::thread::sleep(wait);
                continue;
            }
            tracing::warn!(%error, "could not read {what}; its file stays as it is");
            lock(&UNREAD).insert(file.to_owned());
            return None;
        }
        match error.kind() {
            // Another login's: whether it's to be left alone is as it was.
            std::io::ErrorKind::PermissionDenied => return None,
            std::io::ErrorKind::NotFound => {}
            _ => tracing::warn!(%error, "could not read {what}"),
        }
        lock(&UNREAD).remove(file);
        return None;
    }
}

/// Whether `error` is the system's, which may pass, rather than what a file
/// holds or that there's none.
pub(super) fn passing(error: &std::io::Error) -> bool {
    error.raw_os_error().is_some() && error.kind() != std::io::ErrorKind::NotFound
}

/// Whether `file` couldn't be read when it was wanted ([`UNREAD`]), so it's
/// neither written nor deleted.
pub(super) fn unread(file: &Path) -> bool {
    lock(&UNREAD).contains(file)
}

/// Opens `file`, encrypted for this login. Another login's, or any without
/// a key, is denied.
pub(super) fn open_sealed(file: &Path) -> std::io::Result<sealed::Opening<std::fs::File>> {
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let (key, login) = (current_key(), current_login());
    let (Some(key), Some(login)) = (key, login) else {
        return Err(denied());
    };
    let (owner, opening) = sealed::open(file, &key)?;
    if owner != login {
        return Err(denied());
    }
    Ok(opening)
}

/// Writes `value` to `file` for this login, encrypted, as it goes. Without
/// a key it isn't kept, which is no error: who mustn't lose it asks
/// [`waits_for_key`]. A file that couldn't be read when it was wanted
/// ([`read_sealed`]) goes beside it first, to go back in at the next start
/// ([`take_back`]); while it still can't be, nothing is written over it.
/// Switched to another account while it's written, it goes with the files of
/// the one it's of ([`commit`]).
pub(super) fn write_sealed(file: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let (Some(key), Some(owner)) = (current_key(), Owner::now()) else {
        return Ok(());
    };
    let written = seal_beside(file, value, &key, &owner.login)?;
    commit(&written, file, &owner)
}

/// [`write_sealed`] with [`SWAPPING`] held.
pub(super) fn write_sealed_held(file: &Path, value: &impl Serialize) -> anyhow::Result<()> {
    let (Some(key), Some(owner)) = (current_key(), Owner::held()) else {
        return Ok(());
    };
    let written = seal_beside(file, value, &key, &owner.login)?;
    commit_held(&written, file, &owner)
}

/// Keeps `value` in `file` for `owner`, encrypted with the `key` it was made
/// with, where its files are by now ([`commit`]); an `empty` one deletes it.
/// False when it's of a login signed out of, whose files are written no more.
pub(super) fn keep_for(
    file: &Path,
    value: &impl Serialize,
    empty: bool,
    key: &Key,
    owner: &Owner,
) -> anyhow::Result<bool> {
    if empty {
        // Another login's file isn't deleted in its place.
        let _swapping = lock(&SWAPPING);
        if !owner.forgotten() && owner.linked() {
            delete_mine_held(file)?;
            return Ok(true);
        }
    }
    let written = seal_beside(file, value, key, &owner.login)?;
    let _swapping = lock(&SWAPPING);
    if owner.forgotten() {
        return Ok(false);
    }
    commit_held(&written, file, owner)?;
    Ok(true)
}

/// Where `owner`'s `file` is by now, and the login it's under, which may have
/// been refreshed since; with [`SWAPPING`] held.
fn place_for(file: &Path, owner: &Owner) -> (PathBuf, String) {
    let current = current_login();
    let login = match &current {
        Some(current) if owner.here() => current.clone(),
        _ => owner.login.clone(),
    };
    let place = if current.as_ref() == Some(&login) {
        place_of(file, &login)
    } else {
        aside_of(file, &login).unwrap_or_else(|| file.to_owned())
    };
    (place, login)
}

/// Writes `value` beside `file`, encrypted for `login`, for [`commit`] to put
/// in its place. On disk for good first: Discord has no copy of most of these.
pub(super) fn seal_beside(
    file: &Path,
    value: &impl Serialize,
    key: &Key,
    login: &str,
) -> anyhow::Result<Partial> {
    write_partial(file, true, |writer| {
        let mut sealing = sealed::seal(writer, key, login)?;
        serde_json::to_writer(&mut sealing, value)?;
        sealing.finish()?;
        Ok(())
    })
}

/// Puts what `owner` wrote for `file` where it belongs by now: in its place;
/// with the files set aside for its login, once another is switched to;
/// nowhere, once it's logged out of. Files are only swapped between one
/// commit and the next, and a commit is a rename: what's slow, writing it,
/// is over, so nobody waits long for another's.
pub(super) fn commit(written: &Partial, file: &Path, owner: &Owner) -> anyhow::Result<()> {
    let _swapping = lock(&SWAPPING);
    commit_held(written, file, owner)
}

/// [`commit`] with [`SWAPPING`] held.
fn commit_held(written: &Partial, file: &Path, owner: &Owner) -> anyhow::Result<()> {
    if owner.forgotten() {
        tracing::info!("a file of a login signed out of isn't written");
        return Ok(());
    }
    // The login may have been refreshed while it was written.
    let (to, login) = place_for(file, owner);
    if login != owner.login {
        sealed::relabel(&written.0, &owner.login, &login)?;
    }
    if unread(&to) {
        clear_unread(&to, file)?;
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::rename(&written.0, &to)?;
    Ok(())
}

/// Makes way for `kept`, where this login's `file` is, which couldn't be read
/// when it was wanted.
fn clear_unread(kept: &Path, file: &Path) -> anyhow::Result<()> {
    let cleared = match sealed::owner(kept) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) if passing(&error) => false,
        _ => put_beside(kept, file).is_some(),
    };
    if !cleared {
        anyhow::bail!("the one kept couldn't be read, so it stays");
    }
    lock(&UNREAD).remove(kept);
    Ok(())
}

/// Writes the account to `writer`, encrypted for `login` and compressed first:
/// it's tens of megabytes on one that learned many people.
pub(super) fn pack(
    writer: impl Write,
    key: &Key,
    login: &str,
    value: &impl Serialize,
) -> anyhow::Result<()> {
    let mut packing = packed::Packing::new(sealed::seal(writer, key, login)?)?;
    serde_json::to_writer(UntilGivenUp(&mut packing), value)?;
    packing.finish()?.finish()?;
    Ok(())
}

/// Passes writes on until [`finish_saving`] has waited long enough: the save
/// fails then, which leaves the file as the last one wrote it.
struct UntilGivenUp<W>(W);

impl<W: Write> Write for UntilGivenUp<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if GIVEN_UP.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(std::io::Error::other("BACKCORD closes"));
        }
        self.0.write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Writes what `fill` puts in the writer to `file`, encrypted for this login:
/// one of many in a folder of theirs, each some login's, rather than one of
/// `login_files`.
pub(super) fn write_sealed_with(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(
        &mut sealed::Sealing<&mut std::io::BufWriter<std::fs::File>>,
    ) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let (Some(key), Some(login)) = (current_key(), current_login()) else {
        return Ok(());
    };
    write_lasting(file, lasting, |writer| {
        let mut sealing = sealed::seal(writer, &key, &login)?;
        fill(&mut sealing)?;
        sealing.finish()?;
        Ok(())
    })
}
