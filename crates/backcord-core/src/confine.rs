//! The limits a worker process puts on itself before it reads what others
//! sent. A decoder's fault, or a file made to take gigabytes, then ends the
//! worker alone, and what took it over starts no other program. A share's
//! worker, which decodes nobody's stream, has a limit against a leak alone.
//!
//! BACKCORD's own process never calls these: they last as long as the process.

/// The most memory a worker decoding a stream or a video file takes: an 8K
/// video at 10 bits, its decoder's pictures and the shared frames fit.
#[cfg(windows)]
const VIDEO_MEMORY: usize = 4 << 30;
/// The most a worker sharing a screen, camera or video file takes, far past
/// what one needs, so that a leak ends the share rather than fill the
/// computer's memory. The largest need is about 8.5 GB: a shared file
/// decoding, as much as [`VIDEO_MEMORY`]; the clip's 768 MB, as much again of
/// one being saved and as much of it encoded again; two 8K captures while one
/// takes the other's place, 133 MB a picture and three each, 0.8 GB; the 4K
/// pictures on their way, blurred and encoded, 33 MB at most each, under
/// 0.3 GB; and 1 GB for the graphics driver and the encoder. A 4K screen
/// shared from the graphics card with blur and no clip takes under 2 GB of it.
#[cfg(windows)]
const SHARE_MEMORY: usize = 12 << 30;
/// The most a file's preview takes to read: a page's scan or two fit.
const PREVIEW_MEMORY: usize = 2 << 30;

/// Limits this process, a stream worker about to decode someone's stream or
/// a video file. On Windows; elsewhere it runs as BACKCORD does.
pub(crate) fn video() {
    #[cfg(windows)]
    if let Err(error) = job(VIDEO_MEMORY, true) {
        tracing::warn!(%error, "decoding without a memory limit");
    }
}

/// Limits this process, a stream worker about to share: its memory alone.
/// What it starts, if anything, is outside the limit. On Windows; elsewhere
/// it runs as BACKCORD does.
pub(crate) fn share() {
    #[cfg(windows)]
    if let Err(error) = job(SHARE_MEMORY, false) {
        tracing::warn!(%error, "sharing without a memory limit");
    }
}

/// Limits this process, a preview worker about to read a file: its memory,
/// and what it may change on this computer. It fails rather than read the
/// file without its limits.
pub(crate) fn preview() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        job(PREVIEW_MEMORY, true)?;
        // Not every setup lets a process lower itself; the limits above
        // stand without it.
        if let Err(error) = low_integrity() {
            tracing::warn!(%error, "reading a preview at BACKCORD's own integrity");
        }
    }
    #[cfg(target_os = "linux")]
    {
        let limits = libc::rlimit {
            rlim_cur: PREVIEW_MEMORY as libc::rlim_t,
            rlim_max: PREVIEW_MEMORY as libc::rlim_t,
        };
        // SAFETY: the limits outlive the call, which only reads them.
        if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limits) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = PREVIEW_MEMORY;
    Ok(())
}

/// Takes from this process, a stream worker about to play a video someone
/// sent, the right to change anything on this computer, as [`preview`] does:
/// FFmpeg reads the file from then on. The frames file it writes must be open
/// already; the lanes of a shared screen's sound, which it may open later, are
/// marked for it ([`let_low_write`]). On Windows; elsewhere, and where Windows
/// doesn't let it, it plays with BACKCORD's own rights.
pub(crate) fn play() {
    #[cfg(windows)]
    if let Err(error) = low_integrity() {
        tracing::warn!(%error, "playing a video at BACKCORD's own integrity");
    }
}

/// Lets a worker that lowered itself ([`play`]) open the file at `path`, one
/// this process just made to share with it, to write.
#[cfg(windows)]
pub(crate) fn let_low_write(path: &std::path::Path) -> windows::core::Result<()> {
    use windows::{
        Win32::Security::{
            ACE_FLAGS, ACL, ACL_REVISION, AddMandatoryAce, InitializeAcl,
            InitializeSecurityDescriptor, LABEL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
            SECURITY_DESCRIPTOR, SetFileSecurityW, SetSecurityDescriptorSacl,
        },
        core::HSTRING,
    };
    /// `SECURITY_DESCRIPTOR_REVISION` and `SYSTEM_MANDATORY_LABEL_NO_WRITE_UP`.
    const REVISION: u32 = 1;
    const NO_WRITE_UP: u32 = 1;
    let mut identifier = low()?;
    // The list's head, its one entry's and the longest identifier: 84 bytes,
    // aligned as a list is.
    let mut list = [0u32; 32];
    let acl = list.as_mut_ptr().cast::<ACL>();
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let described = PSECURITY_DESCRIPTOR(std::ptr::from_mut(&mut descriptor).cast());
    // SAFETY: the identifier, the list and the descriptor that points at it
    // outlive every call, and the list's size is given.
    unsafe {
        InitializeAcl(acl, size_of_val(&list) as u32, ACL_REVISION)?;
        AddMandatoryAce(
            acl,
            ACL_REVISION,
            ACE_FLAGS(0),
            NO_WRITE_UP,
            PSID(identifier.as_mut_ptr().cast()),
        )?;
        InitializeSecurityDescriptor(described, REVISION)?;
        SetSecurityDescriptorSacl(described, true, Some(acl.cast_const()), false)?;
        SetFileSecurityW(
            &HSTRING::from(path.as_os_str()),
            LABEL_SECURITY_INFORMATION,
            described,
        )
        .ok()
    }
}

/// Puts this process in a job of its own, with at most `memory` bytes; it
/// starts no other process if `alone`, and else those it starts are outside
/// the job. The job lasts as long as the process, with no handle left open to
/// change it by.
#[cfg(windows)]
fn job(memory: usize, alone: bool) -> windows::core::Result<()> {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::{
                JobObjects::{
                    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
                    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
                    JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                    JobObjectExtendedLimitInformation, SetInformationJobObject,
                },
                Threading::GetCurrentProcess,
            },
        },
        core::PCWSTR,
    };
    let others = if alone {
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS
    } else {
        JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK
    };
    // `ActiveProcessLimit` counts only with its flag.
    let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_PROCESS_MEMORY | others,
            ActiveProcessLimit: 1,
            ..Default::default()
        },
        ProcessMemoryLimit: memory,
        ..Default::default()
    };
    // SAFETY: the limits outlive the call that reads them, whose size is
    // given; the job is this function's, closed once.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        let limited = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .and_then(|()| AssignProcessToJobObject(job, GetCurrentProcess()));
        let _ = CloseHandle(job);
        limited
    }
}

/// Low integrity's identifier, in as much room as one takes at most
/// (`SECURITY_MAX_SID_SIZE`, 68 bytes), aligned as one is.
#[cfg(windows)]
fn low() -> windows::core::Result<[u32; 17]> {
    use windows::Win32::Security::{CreateWellKnownSid, PSID, WinLowLabelSid};
    let mut identifier = [0u32; 17];
    let mut size = size_of_val(&identifier) as u32;
    let sid = PSID(identifier.as_mut_ptr().cast());
    // SAFETY: the identifier's memory outlives the call, at the size given.
    unsafe { CreateWellKnownSid(WinLowLabelSid, None, Some(sid), &mut size) }?;
    Ok(identifier)
}

/// Lowers `token` to low integrity.
///
/// # Safety
///
/// `token` must be a live token, open to adjust its defaults.
#[cfg(windows)]
unsafe fn lower(token: windows::Win32::Foundation::HANDLE) -> windows::core::Result<()> {
    use windows::Win32::Security::{
        GetLengthSid, PSID, SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_MANDATORY_LABEL,
        TokenIntegrityLevel,
    };
    /// `SE_GROUP_INTEGRITY`.
    const INTEGRITY: u32 = 0x20;
    let mut identifier = low()?;
    let sid = PSID(identifier.as_mut_ptr().cast());
    let label = TOKEN_MANDATORY_LABEL {
        Label: SID_AND_ATTRIBUTES {
            Sid: sid,
            Attributes: INTEGRITY,
        },
    };
    // SAFETY: the label and its identifier outlive the call, at the size
    // given; the token is live, as the caller promises.
    unsafe {
        SetTokenInformation(
            token,
            TokenIntegrityLevel,
            std::ptr::from_ref(&label).cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
        )
    }
}

/// Lowers this process to low integrity, as a browser's page runs: Windows
/// keeps it from writing to the person's files, the registry and other
/// programs. What it has open already stays open.
#[cfg(windows)]
fn low_integrity() -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{TOKEN_ADJUST_DEFAULT, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = HANDLE::default();
    // SAFETY: the token is this function's, closed once.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_DEFAULT | TOKEN_QUERY,
            &mut token,
        )?;
        let lowered = lower(token);
        let _ = CloseHandle(token);
        lowered
    }
}

/// What `work` gives when this thread alone does it at low integrity, as a
/// lowered worker would, the test's process keeping its own.
#[cfg(all(test, windows))]
pub(crate) fn at_low<T>(work: impl FnOnce() -> T) -> T {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            DuplicateTokenEx, ImpersonateLoggedOnUser, RevertToSelf, SecurityImpersonation,
            TOKEN_ADJUST_DEFAULT, TOKEN_DUPLICATE, TOKEN_IMPERSONATE, TOKEN_QUERY,
            TokenImpersonation,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let (mut own, mut lowered) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both tokens are this function's, each closed once, after the
    // thread has let go of the one it took on.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut own)
            .expect("this process's token");
        DuplicateTokenEx(
            own,
            TOKEN_ADJUST_DEFAULT | TOKEN_IMPERSONATE | TOKEN_QUERY,
            None,
            SecurityImpersonation,
            TokenImpersonation,
            &mut lowered,
        )
        .expect("a copy of it");
        lower(lowered).expect("lowered");
        ImpersonateLoggedOnUser(lowered).expect("taken on");
        let done = work();
        RevertToSelf().expect("given back");
        let _ = CloseHandle(lowered);
        let _ = CloseHandle(own);
        done
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs::{File, OpenOptions};

    /// What a video's worker may still do once lowered, and no longer.
    #[test]
    fn a_lowered_worker_reads_files_and_changes_none_but_those_left_to_it() {
        let folder = tempfile::tempdir().unwrap();
        let (kept, shared) = (folder.path().join("kept"), folder.path().join("shared"));
        std::fs::write(&kept, "a").unwrap();
        std::fs::write(&shared, "a").unwrap();
        let_low_write(&shared).unwrap();
        let write = |path: &std::path::Path| OpenOptions::new().read(true).write(true).open(path);
        let mut before = write(&kept).unwrap();
        let (reads, writes, makes, left, held) = at_low(|| {
            (
                File::open(&kept).is_ok(),
                write(&kept).is_ok(),
                File::create(folder.path().join("made")).is_ok(),
                write(&shared).is_ok(),
                std::io::Write::write_all(&mut before, b"b").is_ok(),
            )
        });
        assert!(reads, "it reads the video");
        assert!(!writes && !makes, "it changes nothing of the person's");
        assert!(left, "it opens what's left to it");
        assert!(held, "what it had open stays open");
    }
}
