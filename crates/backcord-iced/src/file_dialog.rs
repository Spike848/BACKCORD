//! The system's file dialogs, one at a time: the window goes on taking
//! clicks while one is up, so a second click on its button, or another
//! button, opened a second one over the first, whose answer was then lost
//! or taken twice. While one is up, another answers at once as cancelled.

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use rfd::{AsyncFileDialog, FileHandle};

/// Whether one is up.
static UP: AtomicBool = AtomicBool::new(false);

/// The turn of the dialog up, given back as it closes, or as what waits for
/// it is dropped.
struct Turn<'a>(&'a AtomicBool);

impl<'a> Turn<'a> {
    /// None while another has it.
    fn take(up: &'a AtomicBool) -> Option<Self> {
        (!up.swap(true, Ordering::AcqRel)).then(|| Self(up))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A file dialog to show, as rfd's own.
pub fn new() -> Dialog {
    Dialog(AsyncFileDialog::new())
}

pub struct Dialog(AsyncFileDialog);

impl Dialog {
    pub fn set_title(self, title: impl Into<String>) -> Self {
        Self(self.0.set_title(title))
    }

    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        Self(self.0.add_filter(name, extensions))
    }

    pub fn set_directory(self, folder: impl AsRef<Path>) -> Self {
        Self(self.0.set_directory(folder))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self(self.0.set_file_name(name))
    }

    pub async fn pick_file(self) -> Option<FileHandle> {
        let _turn = Turn::take(&UP)?;
        self.0.pick_file().await
    }

    pub async fn pick_files(self) -> Option<Vec<FileHandle>> {
        let _turn = Turn::take(&UP)?;
        self.0.pick_files().await
    }

    pub async fn pick_folder(self) -> Option<FileHandle> {
        let _turn = Turn::take(&UP)?;
        self.0.pick_folder().await
    }

    pub async fn save_file(self) -> Option<FileHandle> {
        let _turn = Turn::take(&UP)?;
        self.0.save_file().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_dialog_doesnt_open_over_the_first() {
        let up = AtomicBool::new(false);
        let first = Turn::take(&up);
        assert!(first.is_some());
        assert!(Turn::take(&up).is_none(), "one is up");
        // Refusing the second doesn't end the first's turn.
        assert!(Turn::take(&up).is_none());
        drop(first);
        assert!(Turn::take(&up).is_some(), "closed");
    }

    /// Every dialog goes through here: one opened by rfd alone would open
    /// over another.
    #[test]
    fn no_file_opens_a_dialog_of_its_own() {
        fn walk(folder: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && !path.ends_with("file_dialog.rs")
                    && std::fs::read_to_string(&path).is_ok_and(|text| text.contains("rfd::"))
                {
                    found.push(path.display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert!(found.is_empty(), "{found:?}");
    }
}
