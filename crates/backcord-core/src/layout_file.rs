//! The data folder's `layout.json`, where the window keeps its
//! arrangement and the settings that are the window's own.

use std::{
    io::{self, Write as _},
    path::Path,
    time::Duration,
};

use serde_json::Value;

/// The file, in the data folder.
pub const LAYOUT: &str = "layout.json";
/// What the window keeps at once, by key, until the file has it.
pub const NOTED: &str = "layout.json.now";
/// The copy of the file each start of the window keeps as it reads it.
pub const LAST: &str = "layout.json.last";

/// The file's bytes, or none when there's no file. Another program, as an
/// antivirus, may hold it for a moment: it's tried again before that's an
/// error.
pub fn bytes_on_disk(root: &Path) -> io::Result<Option<Vec<u8>>> {
    bytes_of(&root.join(LAYOUT))
}

fn bytes_of(path: &Path) -> io::Result<Option<Vec<u8>>> {
    const TRIES: u32 = 5;
    const BETWEEN: Duration = Duration::from_millis(20);
    let mut tried = 1;
    loop {
        match std::fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) if tried >= TRIES => return Err(error),
            Err(_) => {
                tried += 1;
                std::thread::sleep(BETWEEN);
            }
        }
    }
}

/// A data folder's settings, only read: an empty layout for a missing
/// file, and [`io::ErrorKind::InvalidData`] for one that isn't a layout,
/// which stays where it is. What was noted since is read as stubbornly: it
/// may be a password just set.
pub fn peek(root: &Path) -> io::Result<Value> {
    let bytes = bytes_on_disk(root)?.unwrap_or_else(|| b"{}".to_vec());
    let mut layout = object(&bytes)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "layout.json isn't a layout"))?;
    let noted = bytes_of(&root.join(NOTED))?.and_then(|bytes| object(&bytes));
    if let Some(Value::Object(noted)) = noted {
        for (key, value) in noted {
            layout[key.as_str()] = value;
        }
    }
    Ok(layout)
}

fn object(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .filter(Value::is_object)
}

/// Writes `bytes` as `root`'s `layout.json`: to a file beside it, then over
/// it, so a crash or a power cut mid-write leaves the old file whole
/// rather than a short one that reads as empty. The bytes reach the disk
/// before the name does.
pub fn write(root: &Path, bytes: &[u8]) -> io::Result<()> {
    write_as(root, LAYOUT, bytes)
}

/// [`write`] of `name` in `folder`, made if it's missing: the settings'
/// copies are written as they are.
pub fn write_as(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    write_with(folder, name, |file| file.write_all(bytes))
}

/// [`write_as`], with what `fill` writes. One that fails leaves the file that
/// was there, and nothing beside it, which would take room from a full disk.
fn write_with(
    folder: &Path,
    name: &str,
    fill: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let beside = folder.join(format!("{name}.tmp"));
    let written = std::fs::File::create(&beside)
        .and_then(|mut file| {
            fill(&mut file)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&beside, folder.join(name)));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    #[test]
    fn a_disk_that_fills_halfway_leaves_the_old_layout() {
        let folder = tempfile::tempdir().expect("a folder");
        super::write(folder.path(), b"{\"a\": 1}").expect("written");
        let failed = super::write_with(folder.path(), super::LAYOUT, |file| {
            file.write_all(b"{\"a\"")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        assert!(failed.is_err());
        let kept = std::fs::read(folder.path().join(super::LAYOUT)).expect("kept");
        assert_eq!(kept, b"{\"a\": 1}");
        assert!(!folder.path().join("layout.json.tmp").exists());
    }

    #[test]
    fn the_layout_is_replaced_whole() {
        let folder = tempfile::tempdir().expect("a folder");
        super::write(folder.path(), b"{\"a\": 1}").expect("written");
        super::write(folder.path(), b"{\"a\": 2}").expect("written again");
        let kept = std::fs::read(folder.path().join(super::LAYOUT)).expect("kept");
        assert_eq!(kept, b"{\"a\": 2}");
        assert!(!folder.path().join("layout.json.tmp").exists());
    }

    #[test]
    fn another_file_is_written_the_same_way_in_a_folder_made_for_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let copies = folder.path().join("copies");
        super::write_as(&copies, "1.json", b"{}").expect("written");
        assert_eq!(std::fs::read(copies.join("1.json")).expect("kept"), b"{}");
        assert!(!copies.join("1.json.tmp").exists());
    }
}
