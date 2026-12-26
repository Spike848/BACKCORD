//! Ending a program with what it started, as Bot Manager stops a bot on
//! Windows: found by who started whom and ended by Windows itself, as
//! `taskkill /T /F` does, without starting it.

/// A program running: its id, its parent's, and when it started.
#[derive(Clone, Copy, Debug)]
struct Running {
    id: u32,
    parent: u32,
    started: u64,
}

/// `root` and every program under it, parents first. Windows uses ids
/// again: a program older than its parent was started by another that had
/// the id before, and isn't of the family.
fn family(root: u32, running: &[Running]) -> Vec<u32> {
    let Some(first) = running.iter().find(|program| program.id == root) else {
        return Vec::new();
    };
    let mut found = vec![*first];
    let mut at = 0;
    while let Some(parent) = found.get(at).copied() {
        at += 1;
        for program in running {
            if program.parent == parent.id
                && program.started >= parent.started
                && found.iter().all(|known| known.id != program.id)
            {
                found.push(*program);
            }
        }
    }
    found.into_iter().map(|program| program.id).collect()
}

/// Ends `root` and what it started, at once.
#[cfg(windows)]
pub fn end(root: u32) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
    };
    for id in family(root, &running()) {
        // SAFETY: the handle is this function's, closed once.
        unsafe {
            if let Ok(program) = OpenProcess(PROCESS_TERMINATE, false, id) {
                if let Err(error) = TerminateProcess(program, 1) {
                    tracing::debug!(%error, id, "could not end a program");
                }
                let _ = CloseHandle(program);
            }
        }
    }
}

/// The programs running now whose start this account may ask.
#[cfg(windows)]
fn running() -> Vec<Running> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut programs = Vec::new();
    // SAFETY: a snapshot this function owns, and entries sized as asked.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return programs;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
        while found {
            if let Some(started) = started(entry.th32ProcessID) {
                programs.push(Running {
                    id: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    started,
                });
            }
            found = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    programs
}

/// When the program `id` started, in Windows' own count.
#[cfg(windows)]
fn started(id: u32) -> Option<u64> {
    use windows::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let mut made = FILETIME::default();
    let (mut ended, mut kernel, mut user) = (made, made, made);
    // SAFETY: the handle is this function's, closed once, and the times are
    // written to its own.
    unsafe {
        let program = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let read = GetProcessTimes(program, &mut made, &mut ended, &mut kernel, &mut user);
        let _ = CloseHandle(program);
        read.ok()?;
    }
    Some((u64::from(made.dwHighDateTime) << 32) | u64::from(made.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_is_what_a_program_started_and_no_more() {
        let program = |id, parent, started| Running {
            id,
            parent,
            started,
        };
        let running = [
            program(1, 0, 1),
            program(10, 1, 5),
            program(11, 10, 6),
            program(12, 11, 7),
            // Another's child.
            program(20, 1, 8),
            // Started before 11 was: by a program that had its id before.
            program(30, 11, 2),
            // Ids that go round.
            program(40, 41, 9),
            program(41, 40, 9),
        ];
        assert_eq!(family(10, &running), [10, 11, 12]);
        assert_eq!(family(40, &running), [40, 41]);
        assert!(family(99, &running).is_empty(), "it has ended already");
    }

    #[cfg(windows)]
    #[test]
    fn ends_a_program_with_what_it_started() {
        use std::process::{Command, Stdio};
        let ping = crate::system_program::system("ping.exe");
        let mut shell = Command::new(crate::system_program::system("cmd.exe"))
            .args(["/D", "/C"])
            .arg(format!("{} -n 60 127.0.0.1", ping.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("it starts");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let ids = loop {
            let ids = family(shell.id(), &running());
            if ids.len() > 1 {
                break ids;
            }
            if std::time::Instant::now() >= deadline {
                end(shell.id());
                panic!("it doesn't start ping");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        end(shell.id());
        assert_eq!(shell.wait().expect("it ended").code(), Some(1));
        // Windows may list an ended program while a handle to it is open.
        drop(shell);
        while running().iter().any(|program| ids.contains(&program.id)) {
            assert!(std::time::Instant::now() < deadline, "what it started ends");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
