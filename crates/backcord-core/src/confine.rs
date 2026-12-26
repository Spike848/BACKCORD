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

/// Lowers this process to low integrity, as a browser's page runs: Windows
/// keeps it from writing to the person's files, the registry and other
/// programs. What it has open already stays open.
#[cfg(windows)]
fn low_integrity() -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            CreateWellKnownSid, GetLengthSid, PSID, SID_AND_ATTRIBUTES, SetTokenInformation,
            TOKEN_ADJUST_DEFAULT, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
            WinLowLabelSid,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    /// `SE_GROUP_INTEGRITY`.
    const INTEGRITY: u32 = 0x20;
    // As large as an identifier gets (`SECURITY_MAX_SID_SIZE`, 68 bytes),
    // aligned as one is.
    let mut identifier = [0u32; 17];
    let mut size = size_of_val(&identifier) as u32;
    let sid = PSID(identifier.as_mut_ptr().cast());
    // SAFETY: the identifier's memory outlives its uses, at the size given;
    // the token is this function's, closed once.
    unsafe {
        CreateWellKnownSid(WinLowLabelSid, None, Some(sid), &mut size)?;
        let label = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: sid,
                Attributes: INTEGRITY,
            },
        };
        let mut token = HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_DEFAULT | TOKEN_QUERY,
            &mut token,
        )?;
        let lowered = SetTokenInformation(
            token,
            TokenIntegrityLevel,
            std::ptr::from_ref(&label).cast(),
            size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid),
        );
        let _ = CloseHandle(token);
        lowered
    }
}
