//! Delete all DMs' chats left, kept beside the cache, a file for each
//! account, so a run goes on after BACKCORD closes. What's in them is the
//! core's (`application::WipeQueue`).

fn file(user: &str) -> Option<std::path::PathBuf> {
    if user.is_empty() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(crate::cache::file()?.with_file_name(format!("delete-all-dms-{user}.json")))
}

/// What `user`'s last run left, if it didn't end.
pub fn read(user: &str) -> Option<Vec<u8>> {
    std::fs::read(file(user)?).ok()
}

pub fn write(user: &str, queue: &[u8]) {
    if let Some(file) = file(user)
        && let Err(error) = crate::cache::write_bytes(&file, queue)
    {
        tracing::warn!(%error, "could not keep the DMs left to delete");
    }
}

/// Forgets `user`'s run: it ended, or was stopped.
pub fn clear(user: &str) {
    if let Some(file) = file(user) {
        let _ = std::fs::remove_file(file);
    }
}
