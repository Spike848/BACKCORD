//! Startup Integrity Check (Settings → Plugins) and `--repair`: a copy of
//! a settings file beside it, with its SHA-256, put back when the file is
//! missing, empty or broken as BACKCORD starts. The copy is there only
//! while the check is on, so its being there is what says the check is on
//! before the settings file, which holds the switch, is read.

use std::path::{Path, PathBuf};

use sha2::Digest;

fn copy_of(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.copy"))
}

fn sum_of(root: &Path, name: &str) -> PathBuf {
    root.join(format!("{name}.copy.sha256"))
}

/// SHA-256 as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    sha2::Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// Whether `bytes` read as a JSON object, as a settings file is.
fn readable(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|value| value.is_object())
}

/// Copies `root/name` beside itself with its SHA-256, when it reads; gives
/// the sum.
pub fn back_up(root: &Path, name: &str) -> Result<String, String> {
    let bytes = std::fs::read(root.join(name)).map_err(|error| error.to_string())?;
    if !readable(&bytes) {
        return Err(format!("{name} isn't readable; the copy is left as it was"));
    }
    let sum = sha256_hex(&bytes);
    let (copy, copy_sum) = (copy_of(root, name), sum_of(root, name));
    // Both written before either takes its place: a copy whose sum found no
    // room wouldn't check out, and the good one before it would be gone.
    let fresh = root.join(format!("{name}.copy.new"));
    let fresh_sum = root.join(format!("{name}.copy.sha256.new"));
    let written = std::fs::write(&fresh, &bytes)
        .and_then(|()| std::fs::write(&fresh_sum, &sum))
        .and_then(|()| std::fs::rename(&fresh, &copy))
        .and_then(|()| std::fs::rename(&fresh_sum, &copy_sum));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&fresh);
        let _ = std::fs::remove_file(&fresh_sum);
        return Err(error.to_string());
    }
    Ok(sum)
}

/// The copy, when its SHA-256 still matches and it reads.
pub fn verified_copy(root: &Path, name: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(copy_of(root, name)).ok()?;
    let sum = std::fs::read_to_string(sum_of(root, name)).ok()?;
    (sum.trim() == sha256_hex(&bytes) && readable(&bytes)).then_some(bytes)
}

/// Whether the check is on for `name`: a copy is kept.
pub fn kept(root: &Path, name: &str) -> bool {
    copy_of(root, name).exists()
}

/// Deletes the copy, as the check is turned off.
pub fn forget(root: &Path, name: &str) {
    let _ = std::fs::remove_file(copy_of(root, name));
    let _ = std::fs::remove_file(sum_of(root, name));
}

/// As BACKCORD starts: when a copy is kept and `root/name` is missing,
/// empty or doesn't read, puts the copy back if it checks out, keeping the
/// broken file as `name.broken`. Gives the bytes put back.
pub fn restore_if_broken(root: &Path, name: &str) -> Option<Vec<u8>> {
    if !kept(root, name) {
        return None;
    }
    let path = root.join(name);
    match std::fs::read(&path) {
        Ok(bytes) if readable(&bytes) => return None,
        Ok(bytes) if !bytes.is_empty() => {
            let _ = std::fs::write(root.join(format!("{name}.broken")), bytes);
        }
        // There, but held by another program, as an antivirus: not broken.
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(%error, name, "the file can't be read; its copy stays aside");
            return None;
        }
        _ => {}
    }
    let Some(copy) = verified_copy(root, name) else {
        tracing::warn!(name, "the file is broken and its copy doesn't check out");
        return None;
    };
    match crate::layout_file::write_as(root, name, &copy) {
        Ok(()) => {
            tracing::warn!(
                name,
                "the file was missing or broken; its checked copy is back"
            );
            Some(copy)
        }
        Err(error) => {
            tracing::warn!(%error, name, "could not put the copy back");
            None
        }
    }
}

/// `--repair`: puts the checked copy back whatever the file is like, but
/// for the keys `stay` names, which stay as they are now: the copy may be
/// from before App Lock had its password. When the file doesn't read, they're
/// as the first of `else_in`'s files that does has them.
pub fn repair(root: &Path, name: &str, stay: &[&str], else_in: &[&str]) -> Result<(), String> {
    let copy = verified_copy(root, name).ok_or_else(|| {
        format!("no checked copy of {name}: turn on Startup Integrity Check first")
    })?;
    let now = std::iter::once(&name)
        .chain(else_in)
        .find_map(|name| object(&std::fs::read(root.join(name)).ok()?));
    let copy = match now {
        Some(now) => keeping(copy, &now, stay)?,
        None => copy,
    };
    let path = root.join(name);
    if let Ok(bytes) = std::fs::read(&path)
        && bytes != copy
    {
        let _ = std::fs::write(root.join(format!("{name}.broken")), bytes);
    }
    crate::layout_file::write_as(root, name, &copy).map_err(|error| error.to_string())
}

type Settings = serde_json::Map<String, serde_json::Value>;

fn object(bytes: &[u8]) -> Option<Settings> {
    serde_json::from_slice(bytes).ok()
}

/// `copy` with the keys `stay` names as `now` has them, or without those it
/// hasn't.
fn keeping(copy: Vec<u8>, now: &Settings, stay: &[&str]) -> Result<Vec<u8>, String> {
    let mut settings = object(&copy).unwrap_or_default();
    if stay.iter().all(|key| settings.get(*key) == now.get(*key)) {
        return Ok(copy);
    }
    for key in stay {
        match now.get(*key) {
            Some(value) => settings.insert((*key).to_owned(), value.clone()),
            None => settings.remove(*key),
        };
    }
    serde_json::to_vec(&settings).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_whose_sum_cant_be_written_leaves_the_good_one() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::write(root.join("layout.json"), br#"{"zoom":1}"#).unwrap();
        back_up(root, "layout.json").unwrap();
        std::fs::write(root.join("layout.json"), br#"{"zoom":2}"#).unwrap();
        // A folder where the sum is written first.
        std::fs::create_dir(root.join("layout.json.copy.sha256.new")).unwrap();
        assert!(back_up(root, "layout.json").is_err());
        assert_eq!(
            verified_copy(root, "layout.json").as_deref(),
            Some(&br#"{"zoom":1}"#[..])
        );
        assert!(!root.join("layout.json.copy.new").exists());
    }

    #[test]
    fn a_broken_file_comes_back_from_its_checked_copy() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let path = root.join("layout.json");
        assert_eq!(restore_if_broken(root, "layout.json"), None, "no copy: off");
        std::fs::write(&path, br#"{"theme":"dark"}"#).unwrap();
        let sum = back_up(root, "layout.json").unwrap();
        assert_eq!(sum.len(), 64);
        assert!(kept(root, "layout.json"));
        assert_eq!(restore_if_broken(root, "layout.json"), None, "it reads");

        std::fs::write(&path, b"{\"theme\":").unwrap();
        assert_eq!(
            restore_if_broken(root, "layout.json").as_deref(),
            Some(&br#"{"theme":"dark"}"#[..])
        );
        assert_eq!(std::fs::read(&path).unwrap(), br#"{"theme":"dark"}"#);
        assert_eq!(
            std::fs::read(root.join("layout.json.broken")).unwrap(),
            b"{\"theme\":"
        );

        std::fs::remove_file(&path).unwrap();
        assert!(restore_if_broken(root, "layout.json").is_some(), "missing");

        // A copy that doesn't match its sum isn't put back.
        std::fs::write(root.join("layout.json.copy"), br#"{"theme":"evil"}"#).unwrap();
        std::fs::write(&path, b"").unwrap();
        assert_eq!(restore_if_broken(root, "layout.json"), None);
        assert!(repair(root, "layout.json", &[], &[]).is_err());

        forget(root, "layout.json");
        assert!(!kept(root, "layout.json"));
    }

    #[test]
    fn a_broken_file_is_not_copied_over_the_good_copy() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::write(root.join("layout.json"), b"{}").unwrap();
        back_up(root, "layout.json").unwrap();
        std::fs::write(root.join("layout.json"), b"not json").unwrap();
        assert!(back_up(root, "layout.json").is_err());
        assert!(repair(root, "layout.json", &[], &[]).is_ok());
        assert_eq!(std::fs::read(root.join("layout.json")).unwrap(), b"{}");
    }

    /// `backcord --repair` put back a copy from before App Lock was set, and
    /// BACKCORD opened without its password.
    #[test]
    fn a_copy_put_back_keeps_the_app_lock_of_now() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (name, last) = ("layout.json", "layout.json.last");
        let keys = &crate::app_lock_file::KEYS;
        let path = root.join(name);
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
        };
        let locked = r#"{"app_lock":true,"app_lock_password_hash":"new","theme":"light"}"#;
        std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        back_up(root, name).unwrap();
        std::fs::write(&path, locked).unwrap();
        repair(root, name, keys, &[last]).unwrap();
        let kept = serde_json::json!(
            {"app_lock": true, "app_lock_password_hash": "new", "theme": "dark"}
        );
        assert_eq!(read(), kept);
        // Broken, it's as the last start read it.
        std::fs::write(&path, "{broken").unwrap();
        std::fs::write(root.join(last), locked).unwrap();
        repair(root, name, keys, &[last]).unwrap();
        assert_eq!(read(), kept);
        // Taken away since the copy was made, it doesn't come back.
        back_up(root, name).unwrap();
        std::fs::write(&path, r#"{"app_lock":true}"#).unwrap();
        repair(root, name, keys, &[last]).unwrap();
        assert_eq!(
            read(),
            serde_json::json!({"app_lock": true, "theme": "dark"})
        );
    }
}
