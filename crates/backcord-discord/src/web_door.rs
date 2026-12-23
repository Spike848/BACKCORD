//! Who is at the web views' door ([`crate::net::web_way`]): a SOCKS5 server
//! on this computer without a login, as Chromium signs in to none. On
//! Windows a connection's program is known by its port, so only BACKCORD's own
//! web views are let through; before, any program here could go out by the
//! person's proxy while a web view was open. A program that starts WebView2's
//! under BACKCORD's name as its parent, or gets inside one, still could.

use std::net::SocketAddr;

/// Whether the connection from `from` to the door at `door` is one of this
/// program's web views'. One whose program can't be told isn't.
#[cfg(windows)]
pub fn is_our_web_view(from: SocketAddr, door: u16) -> bool {
    windows::owner(from, door).is_some_and(|who| {
        windows::programs().is_some_and(|programs| ours(who, std::process::id(), &programs))
    })
}

/// Web views open only on Windows.
#[cfg(not(windows))]
pub fn is_our_web_view(_from: SocketAddr, _door: u16) -> bool {
    true
}

/// The programs running, by process id: each one's parent, and whether it's
/// WebView2's.
#[cfg(any(windows, test))]
type Programs = std::collections::HashMap<u32, (u32, bool)>;

/// Whether `who` is WebView2's, started by `me` or by another of WebView2's
/// that `me` started: its browser is this program's child, and what connects
/// is a child of the browser.
#[cfg(any(windows, test))]
fn ours(who: u32, me: u32, programs: &Programs) -> bool {
    let mut at = who;
    // Process ids are used again, so parents can go round.
    for _ in 0..8 {
        match programs.get(&at) {
            Some((parent, true)) if *parent == me => return true,
            Some((parent, true)) => at = *parent,
            _ => return false,
        }
    }
    false
}

#[cfg(windows)]
mod windows {
    use std::net::SocketAddr;

    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE},
        NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_CONNECTIONS},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };

    /// Windows' number for IPv4 (`AF_INET`).
    const IPV4: u32 = 2;
    /// The numbers in a row of the table (`MIB_TCPROW_OWNER_PID`): the state,
    /// the address and port here, those there, and the process's id.
    const ROW: usize = 6;

    /// The process whose connection goes from `from` to this computer's
    /// `door`.
    pub fn owner(from: SocketAddr, door: u16) -> Option<u32> {
        let SocketAddr::V4(from) = from else {
            return None;
        };
        let address = u32::from_ne_bytes(from.ip().octets());
        // A port is in the first two bytes, the high one first.
        let port = |number: u32| u16::from_be(number as u16);
        let mut table: Vec<u32> = Vec::new();
        // It can grow between being measured and being read.
        for _ in 0..5 {
            let mut size = u32::try_from(table.len() * 4).ok()?;
            let into = if table.is_empty() {
                std::ptr::null_mut()
            } else {
                table.as_mut_ptr().cast()
            };
            // SAFETY: `into` has room for `size` bytes, or is null with none.
            let code = unsafe {
                GetExtendedTcpTable(into, &mut size, 0, IPV4, TCP_TABLE_OWNER_PID_CONNECTIONS, 0)
            };
            if code == ERROR_INSUFFICIENT_BUFFER {
                table.resize(size as usize / 4 + 32 * ROW, 0);
                continue;
            }
            if code != 0 {
                return None;
            }
            let rows = *table.first()? as usize;
            return table
                .get(1..)?
                .chunks_exact(ROW)
                .take(rows)
                .find(|row| {
                    row[1] == address && port(row[2]) == from.port() && port(row[4]) == door
                })
                .map(|row| row[5]);
        }
        None
    }

    /// The programs running now.
    pub fn programs() -> Option<super::Programs> {
        // SAFETY: it takes no pointers.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut programs = super::Programs::new();
        // SAFETY: the snapshot is open, and `entry` says its size.
        let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
        while more {
            let name = entry.szExeFile.split(|unit| *unit == 0).next();
            let name = String::from_utf16_lossy(name.unwrap_or_default());
            programs.insert(
                entry.th32ProcessID,
                (
                    entry.th32ParentProcessID,
                    name.eq_ignore_ascii_case("msedgewebview2.exe"),
                ),
            );
            // SAFETY: as above.
            more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
        }
        // SAFETY: it was opened above, and isn't used again.
        unsafe { CloseHandle(snapshot) };
        Some(programs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_web_views_are_let_through_the_door() {
        let me = 10;
        let programs = Programs::from([
            (me, (1, false)),
            // The browser, and its network service.
            (20, (me, true)),
            (21, (20, true)),
            // Another program, its web view, and a program of ours that
            // isn't a web view.
            (30, (1, false)),
            (31, (30, true)),
            (40, (me, false)),
            (41, (40, true)),
            // Parents that go round.
            (50, (51, true)),
            (51, (50, true)),
        ]);
        for (who, let_through) in [
            (20, true),
            (21, true),
            (me, false),
            (30, false),
            (31, false),
            (40, false),
            (41, false),
            (50, false),
            (99, false),
        ] {
            assert_eq!(ours(who, me, &programs), let_through, "{who}");
        }
    }

    /// Any program could go out by the person's proxy through the door.
    #[cfg(windows)]
    #[test]
    fn a_program_that_isnt_a_web_view_is_told_by_its_connection() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        let held = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_taken, from) = door.accept().unwrap();
        assert_eq!(from, held.local_addr().unwrap());
        assert_eq!(windows::owner(from, port), Some(std::process::id()));
        let programs = windows::programs().unwrap();
        assert!(programs.contains_key(&std::process::id()));
        assert!(!is_our_web_view(from, port));
    }
}
