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
    let copy = copy_of(root, name);
    let fresh = copy.with_extension("copy.new");
    std::fs::write(&fresh, &bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&fresh, &copy).map_err(|error| error.to_string())?;
    std::fs::write(sum_of(root, name), &sum).map_err(|error| error.to_string())?;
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
    match std::fs::write(&path, &copy) {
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

/// `--repair`: puts the checked copy back whatever the file is like.
pub fn repair(root: &Path, name: &str) -> Result<(), String> {
    let copy = verified_copy(root, name).ok_or_else(|| {
        format!("no checked copy of {name}: turn on Startup Integrity Check first")
    })?;
    let path = root.join(name);
    if let Ok(bytes) = std::fs::read(&path)
        && bytes != copy
    {
        let _ = std::fs::write(root.join(format!("{name}.broken")), bytes);
    }
    std::fs::write(&path, copy).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(repair(root, "layout.json").is_err());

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
        assert!(repair(root, "layout.json").is_ok());
        assert_eq!(std::fs::read(root.join("layout.json")).unwrap(), b"{}");
    }
}
