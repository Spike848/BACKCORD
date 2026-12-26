//! Quitting the BACKCORD that's being uninstalled: the uninstaller runs
//! `backcord.exe --close-installed` before the files go. BACKCORD stays in
//! the tray with its window closed, and Windows deletes no program that
//! runs, so without this its file and process stayed behind.
//!
//! Only what runs from this very file is asked, so a portable copy goes on.
//! It quits as from the tray, saving and leaving its call, and is ended by
//! force only if it still runs after [`GRACE`].

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetCurrentProcess, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        },
    },
};

/// What the uninstaller starts BACKCORD with.
pub const CLOSE: &str = "--close-installed";

/// How long BACKCORD has to save, leave its call and send what's on its way,
/// which quitting itself waits 30 s for.
const GRACE: Duration = Duration::from_secs(35);

/// How long Windows has to be done with a process ended by force.
const ENDED: Duration = Duration::from_secs(3);

/// A running process, open to be waited for and ended.
struct Running {
    id: u32,
    handle: HANDLE,
}

impl Running {
    fn open(id: u32) -> Option<Self> {
        // SAFETY: it takes no pointers; the handle is closed on drop.
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                0,
                id,
            )
        };
        (!handle.is_null()).then_some(Self { id, handle })
    }

    /// Whether it ended, waiting until `deadline` for it.
    fn ended_by(&self, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(Instant::now());
        let left = u32::try_from(left.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is open, with the right to wait for it.
        unsafe { WaitForSingleObject(self.handle, left) == WAIT_OBJECT_0 }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, and closed once.
        unsafe { CloseHandle(self.handle) };
    }
}

/// Quits every other BACKCORD that runs from this program's file.
pub fn close_installed() -> Result<()> {
    // SAFETY: it takes nothing, and its handle needs no closing.
    let mine = program(unsafe { GetCurrentProcess() }).context("could not tell this program")?;
    let running = running_from(&mine);
    if running.is_empty() {
        return Ok(());
    }
    tracing::info!(count = running.len(), "uninstalling: quitting BACKCORD");
    let ids: Vec<u32> = running.iter().map(|process| process.id).collect();
    crate::session_end::ask_to_quit(&ids);
    end(&running, GRACE)
}

/// Waits `grace` for all of `running` to end, then ends those left.
fn end(running: &[Running], grace: Duration) -> Result<()> {
    let deadline = Instant::now() + grace;
    let late: Vec<&Running> = running
        .iter()
        .filter(|process| !process.ended_by(deadline))
        .collect();
    for process in &late {
        tracing::warn!(id = process.id, "BACKCORD didn't quit in time: ending it");
        // SAFETY: the handle is open, with the right to end it.
        unsafe { TerminateProcess(process.handle, 1) };
    }
    let deadline = Instant::now() + ENDED;
    if late.iter().any(|process| !process.ended_by(deadline)) {
        bail!("BACKCORD still runs");
    }
    Ok(())
}

/// The full path of the file `process` runs, as Windows writes it.
fn program(process: HANDLE) -> Option<String> {
    let mut path = vec![0u16; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: `path` holds `length` units.
    let read = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length)
    } != 0;
    read.then(|| String::from_utf16_lossy(&path[..length as usize]))
}

/// The processes that run the file at `path`, this one left out. One that
/// can't be opened, as another person's, is left alone.
fn running_from(path: &str) -> Vec<Running> {
    let path = path.to_lowercase();
    // SAFETY: only reads this process's id.
    let me = unsafe { GetCurrentProcessId() };
    process_ids()
        .into_iter()
        .filter(|id| *id != me)
        .filter_map(Running::open)
        .filter(|process| program(process.handle).is_some_and(|run| run.to_lowercase() == path))
        .collect()
}

fn process_ids() -> Vec<u32> {
    // SAFETY: it takes no pointers.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ids = Vec::new();
    // SAFETY: the snapshot is open, and `entry` says its size.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        ids.push(entry.th32ProcessID);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: it was opened above, and isn't used again.
    unsafe { CloseHandle(snapshot) };
    ids
}

#[cfg(test)]
mod tests {
    use std::{
        os::windows::process::CommandExt,
        path::Path,
        process::{Child, Command, Stdio},
    };

    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    use super::*;

    #[test]
    fn the_uninstaller_quits_backcord_before_the_files_go() {
        let script = include_str!("../packaging/windows/backcord.iss");
        let (_, runs) = script
            .split_once("\n[UninstallRun]")
            .expect("what uninstalling runs");
        assert!(
            runs.lines().any(|line| {
                line.starts_with(r#"Filename: "{app}\backcord.exe""#)
                    && line.contains(&format!("Parameters: \"{CLOSE}\""))
                    && line.contains("waituntilterminated")
            }),
            "{runs}"
        );
    }

    /// The installer's script names these by hand, so they must not drift.
    #[test]
    fn the_uninstaller_knows_where_the_data_is_and_how_a_reset_is_asked() {
        let script = include_str!("../packaging/windows/backcord.iss");
        let (_, runs) = script
            .split_once("\n[UninstallRun]")
            .expect("what uninstalling runs");
        let (runs, code) = runs.split_once("\n[Code]").expect("its code");
        // A damaged install has no program to run.
        for line in runs.lines().filter(|line| line.starts_with("Filename:")) {
            assert!(line.contains("skipifdoesntexist"), "{line}");
        }
        let folder = tempfile::tempdir().expect("a folder");
        backcord_core::ask_reset(folder.path()).expect("asked");
        let asked = std::fs::read_dir(folder.path())
            .expect("listed")
            .flatten()
            .next()
            .expect("the request")
            .file_name();
        assert!(code.contains(&format!("'\\{}'", asked.to_string_lossy())));
        assert!(code.contains(&format!("{{app}}\\{}'", backcord_core::PORTABLE_FOLDER)));
        let usual = backcord_core::default_directory().expect("the data folder");
        assert!(usual.ends_with(r"Spike848\BACKCORD\data"), "{usual:?}");
        assert!(code.contains(r"{localappdata}\Spike848\BACKCORD'"));
        assert!(code.contains(r"UsualData + '\data'"));
        // Kept unless the person says otherwise.
        assert!(code.contains("MB_YESNO or MB_DEFBUTTON2, IDNO"));
        // Without the program the logins stay, which the question says.
        assert!(code.contains("CustomMessage('LoginsStay')"));
        for language in ["english", "italian"] {
            let said = format!("\n{language}.LoginsStay=");
            assert!(script.contains(&said), "{said}");
        }
    }

    /// Windows' own command prompt, copied into `folder`: it waits for its
    /// input, and hears nothing of being asked to quit.
    fn copy_running(folder: &Path) -> Child {
        let prompt = std::env::var_os("ComSpec").expect("the command prompt");
        let copy = folder.join("backcord.exe");
        std::fs::copy(prompt, &copy).expect("copied");
        Command::new(copy)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // The test program has no console to lend it.
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("started")
    }

    #[test]
    fn only_the_copy_in_the_same_folder_is_ended() {
        let installed = tempfile::tempdir().expect("a folder");
        let portable = tempfile::tempdir().expect("a folder");
        let mut first = copy_running(installed.path());
        let mut other = copy_running(portable.path());
        // As Windows writes it, which may not be as the folder was given.
        let path = Running::open(first.id())
            .and_then(|process| program(process.handle))
            .expect("its path");
        let running = running_from(&path);
        let ids: Vec<u32> = running.iter().map(|process| process.id).collect();
        let ended = end(&running, Duration::from_millis(50));
        let other_runs = other.try_wait().expect("its state").is_none();
        let first_ended = first.try_wait().expect("its state").is_some();
        // Neither outlives the test, whatever it found.
        for child in [&mut first, &mut other] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!(ids, [first.id()]);
        assert!(ended.is_ok());
        assert!(first_ended);
        assert!(other_runs);
    }
}
