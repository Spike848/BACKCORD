// Matrix sync's encrypted-event futures exceed rustc's default trait depth.
#![recursion_limit = "256"]
// Opened from Explorer, BACKCORD opens no console window beside its own; see
// `has_console`.
#![cfg_attr(all(windows, feature = "desktop"), windows_subsystem = "windows")]

#[cfg(feature = "desktop")]
mod autostart;
mod build_info;
mod command_line_actions;
#[cfg(feature = "desktop")]
mod copy;
#[cfg(feature = "desktop")]
mod crash;
#[cfg(feature = "desktop")]
mod desktop;
#[cfg(all(feature = "desktop", target_os = "linux"))]
mod desktop_entry;
#[cfg(feature = "desktop")]
mod drop;
#[cfg(feature = "desktop")]
mod icon;
#[cfg(feature = "desktop")]
mod instance;
#[cfg(feature = "desktop")]
mod keybinds;
#[cfg(feature = "desktop")]
mod notify;
#[cfg(feature = "desktop")]
mod other_program;
#[cfg(feature = "desktop")]
mod paste;
#[cfg(all(windows, feature = "desktop"))]
mod power;
#[cfg(feature = "desktop")]
mod protocol;

/// The window's app ID on Linux, and the name of its desktop entry and
/// icon; keybinds' portal session goes by it too.
#[cfg(feature = "desktop")]
pub const APP_ID: &str = "io.github.spike848.BACKCORD";
#[cfg(all(windows, feature = "desktop"))]
mod activity_window;
#[cfg(all(windows, feature = "desktop"))]
mod captcha_window;
#[cfg(all(test, feature = "desktop"))]
mod flicker;
#[cfg(all(windows, feature = "desktop"))]
mod full_screen;
#[cfg(all(windows, feature = "desktop"))]
mod jump_list;
#[cfg(all(windows, feature = "desktop"))]
mod overlay_window;
#[cfg(all(windows, feature = "desktop"))]
mod screen_reader;
#[cfg(all(windows, feature = "desktop"))]
mod session_end;
#[cfg(feature = "desktop")]
mod sysplus_awake;
#[cfg(all(windows, feature = "desktop"))]
mod system_settings;
#[cfg(feature = "desktop")]
mod taskbar_badge;
#[cfg(feature = "desktop")]
mod taskbar_call_buttons;
#[cfg(feature = "desktop")]
mod tray;
#[cfg(all(windows, feature = "desktop"))]
mod uninstall;
#[cfg(feature = "desktop")]
mod update;
#[cfg(all(windows, feature = "desktop"))]
mod web_video;
#[cfg(all(windows, feature = "desktop"))]
mod window_corners;
#[cfg(all(windows, feature = "desktop"))]
mod window_material;
#[cfg(all(windows, feature = "desktop"))]
mod window_minimize;
#[cfg(all(windows, feature = "desktop"))]
mod window_place;
#[cfg(all(windows, feature = "desktop"))]
mod window_unseen;

use anyhow::{Context, Result, bail};
use backcord_core::{cli, logging, runtime::BackgroundRuntime};
#[cfg(feature = "matrix")]
use backcord_core::{experiment, voice_demo};

/// glibc maps a block of 128 KiB or more on its own and unmaps it when freed,
/// but each such free raises that threshold to the block's size, up to 32 MiB:
/// after the first decoded picture, every later one stayed in the heap. With a
/// fixed threshold and glibc's own count of arenas, BACKCORD held 9.3 MiB less in
/// a call than with two arenas, and 5.1 MiB less after it; see
/// docs/measurements/README.md. The environment's own setting wins.
fn fix_mmap_threshold() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if std::env::var_os("MALLOC_MMAP_THRESHOLD_").is_none()
        && !std::env::var("GLIBC_TUNABLES")
            .is_ok_and(|tunables| tunables.contains("glibc.malloc.mmap_threshold"))
    {
        const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
        unsafe extern "C" {
            fn mallopt(parameter: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
        }
        // SAFETY: this runs first in main, before BACKCORD starts any other thread.
        unsafe { mallopt(M_MMAP_THRESHOLD, 128 * 1024) };
    }
}

/// The system's heap, with the window's thread's small blocks kept for its
/// next ones.
#[cfg(windows)]
#[global_allocator]
static ALLOCATOR: backcord_core::drawer::Drawer = backcord_core::drawer::Drawer;

fn main() -> Result<()> {
    #[cfg(feature = "discord")]
    backcord_core::backcord_discord::startup::begin();
    fix_mmap_threshold();
    // A stream worker starts nothing else: no UI, runtime or TLS.
    #[cfg(feature = "discord")]
    if std::env::args().nth(1).as_deref() == Some(backcord_core::stream_worker::ARGUMENT) {
        logging::init_to_stderr();
        // Its frames show in BACKCORD's window, but it has none of its own:
        // Windows 11 may take it for a background process, and run its
        // decoding on efficient cores at a low clock.
        backcord_core::quiet_call::window_shown(true);
        return backcord_core::stream_worker::run();
    }
    // Nor does a preview worker, which reads one file someone sent.
    #[cfg(feature = "discord")]
    if std::env::args().nth(1).as_deref() == Some(backcord_core::preview_worker::ARGUMENT) {
        logging::init_to_stderr();
        return backcord_core::preview_worker::run();
    }
    // The window is this thread's.
    #[cfg(windows)]
    backcord_core::drawer::here();
    let mut arguments: Vec<_> = std::env::args().skip(1).collect();
    #[cfg(feature = "desktop")]
    let updated_from;
    #[cfg(feature = "desktop")]
    {
        let restarted = std::env::var_os(instance::RESTARTED).is_some();
        instance::set_restarted(restarted);
        updated_from = std::env::var(update::install::UPDATED_FROM).ok();
        for name in not_for_others(restarted, &arguments) {
            // SAFETY: BACKCORD has started no other thread yet.
            unsafe { std::env::remove_var(name) };
        }
    }
    // First, so nothing a desktop handed over with the link is read as an option.
    let handed = handed_link(&mut arguments);
    let renderer = renderer_argument(&mut arguments)?;
    let background = flag_argument(&mut arguments, "--background");
    let safe_mode = flag_argument(&mut arguments, "--safe-mode");
    // Without the proxy or VLESS Tunnel that is on, for this run.
    backcord_core::discord::set_direct(flag_argument(&mut arguments, CONNECT_DIRECTLY));
    // Command-Line Actions, --minimized, --demo, --repair and --peak-mb.
    let asked = command_line_actions::take(&mut arguments)?;
    let background = background || asked.minimized;
    if let Some(mb) = asked.peak_mb {
        backcord_core::memory_ceiling::set_cli_ceiling(mb);
    }
    // Headless Mode: --headless, --panel PORT and --insecure-panel (`outside_window`).
    #[cfg(feature = "discord")]
    let headless =
        backcord_core::headless_mode::take(&mut arguments).map_err(anyhow::Error::msg)?;
    let account = account_argument(&mut arguments)?;
    let mut links: Vec<String> = handed.clone().ok().flatten().into_iter().collect();
    // A session or Scriptable Mode command's words are never links.
    if !arguments
        .first()
        .is_some_and(|argument| argument == "session" || argument == MR4_CLI)
    {
        links.extend(link_arguments(&mut arguments));
    }
    if links.len() > 1 {
        bail!("specify one Discord link");
    }

    // "Can't log in? Reset everything": the data folder empties before
    // anything opens a file in it, the log included.
    #[cfg(feature = "desktop")]
    let reset =
        data_directory(&arguments).and_then(|directory| backcord_core::reset_if_asked(&directory));
    #[cfg(all(windows, feature = "desktop"))]
    let console = has_console();
    #[cfg(all(windows, feature = "desktop"))]
    match data_directory(&arguments) {
        // Always to the file: a start from Explorer or a shortcut can
        // still be handed a standard output nobody reads.
        // A console started from still gets what BACKCORD prints.
        Some(directory) => logging::init_to_file(&directory.join("backcord.log")),
        _ => logging::init(),
    }
    // Scriptable Mode's standard output is its JSON alone (`outside_window`).
    #[cfg(not(all(windows, feature = "desktop")))]
    if arguments
        .first()
        .is_some_and(|argument| argument == MR4_CLI)
    {
        logging::init_to_stderr();
    } else {
        logging::init();
    }
    // Next, so a panic from here on says what and where, in the log and,
    // when it ends BACKCORD, in a report in the data folder.
    #[cfg(feature = "desktop")]
    if let Some(directory) = data_directory(&arguments) {
        crash::install(&directory, build_info::current().summary());
    }
    #[cfg(feature = "desktop")]
    if let Some(reset) = reset {
        tracing::info!(
            removed = reset.removed,
            kept = ?reset.kept,
            "reset everything, as the sign-in screen asked: the data folder is empty and the login forgotten on this computer"
        );
    }
    if let Err(refused) = handed {
        tracing::warn!(
            refused,
            "a handed link came as several arguments; starting without it"
        );
    }
    let open_link = links.pop().and_then(|link| {
        let written = written_link(&link);
        if written.is_none() {
            tracing::info!("BACKCORD has no place for the link it was handed; starting without it");
        }
        written
    });
    if asked.action.is_some() && open_link.is_some() {
        bail!("specify a Discord link or an action, not both");
    }
    let open_link = asked.action.or(open_link);
    #[cfg(feature = "desktop")]
    if asked.repair
        && let Some(directory) = data_directory(&arguments)
    {
        match backcord_iced::system_tools_repair(&directory) {
            Ok(()) => println!("--repair: the settings' checked copy is back."),
            Err(error) => eprintln!("--repair: {error}"),
        }
    }
    backcord_core::init_tls()?;
    // What a portable update put aside, once the BACKCORD it replaced ends.
    #[cfg(feature = "desktop")]
    update::install::remove_old_program();

    let runtime = BackgroundRuntime::new().context("could not start background workers")?;
    #[cfg(feature = "matrix")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "session")
    {
        return runtime.block_on(cli::session(&arguments[1..]));
    }
    // Scriptable Mode: one command, JSON out, an exit code (`outside_window`).
    #[cfg(feature = "discord")]
    if arguments
        .first()
        .is_some_and(|argument| argument == MR4_CLI)
    {
        let code = backcord_core::scriptable_mode::run(&runtime, &arguments[1..]);
        std::process::exit(code);
    }
    // Headless Mode: no window, until Ctrl+C (`outside_window`).
    #[cfg(feature = "discord")]
    if let Some(asked) = headless {
        let root = match arguments.as_slice() {
            [] => backcord_core::default_directory()?,
            [argument, path] if argument == "--data-dir" => path.into(),
            _ => bail!("--headless takes --panel PORT, --insecure-panel and --data-dir PATH alone"),
        };
        let ran = backcord_core::headless_mode::run(std::sync::Arc::new(runtime), root, &asked);
        backcord_core::vless_tunnel::stop();
        return ran;
    }
    let start = Start {
        renderer,
        background,
        safe_mode,
        account,
        arguments: &arguments,
        open_link,
        #[cfg(feature = "desktop")]
        updated_from,
    };
    let outcome = match arguments.as_slice() {
        [] => launch(runtime, backcord_core::default_directory()?, false, start),
        [argument] if argument == "--preview" => {
            launch(runtime, backcord_core::default_directory()?, true, start)
        }
        [argument, path] if argument == "--data-dir" => launch(runtime, path.into(), false, start),
        [preview, argument, path] if preview == "--preview" && argument == "--data-dir" => {
            launch(runtime, path.into(), true, start)
        }
        #[cfg(feature = "desktop")]
        [argument] if argument == RELEASE_DISCORD_LINKS => {
            protocol::set_discord_enabled(&backcord_core::default_directory()?, false)
                .context("could not give Discord links back")
        }
        #[cfg(all(windows, feature = "desktop"))]
        [argument] if argument == uninstall::CLOSE => uninstall::close_installed(),
        [argument] if argument == "--smoke-test" => {
            runtime.block_on(runtime.spawn(backcord_core::check_build()))?;
            println!(
                "BACKCORD {}: Tokio, LiveKit{}{} build check passed.",
                env!("CARGO_PKG_VERSION"),
                if cfg!(feature = "matrix") {
                    ", Matrix SDK, MatrixRTC"
                } else {
                    ""
                },
                if cfg!(feature = "discord") {
                    ", Discord voice"
                } else {
                    ""
                },
            );
            Ok(())
        }
        #[cfg(feature = "matrix")]
        [argument] if argument == "--voice-demo" => {
            runtime.block_on(voice_demo::provision()).map(|_| ())
        }
        [argument] if argument == "--audio-devices" => cli::audio_devices(),
        #[cfg(feature = "matrix")]
        [argument] if argument == "--call-experiment" => runtime.block_on(experiment::run()),
        #[cfg(feature = "matrix")]
        [argument, resume, path] if argument == "--call-experiment" && resume == "--resume" => {
            runtime.block_on(experiment::resume(path.into()))
        }
        [argument] if argument == "--version" || argument == "-V" => {
            println!("{}", build_info::current().summary());
            Ok(())
        }
        [argument] if argument == "--help" || argument == "-h" => {
            println!("{}", help());
            Ok(())
        }
        _ => bail!("unknown argument; run backcord --help"),
    };
    // VLESS Tunnel's Xray stops with BACKCORD; --peak-mb is checked.
    backcord_core::vless_tunnel::stop();
    // Bot Manager's bots stop with BACKCORD.
    backcord_core::bot_manager::stop_all();
    // Opened from Explorer there's nowhere to print why no window opened.
    #[cfg(all(windows, feature = "desktop"))]
    if let Err(error) = &outcome
        && opens_a_window(&arguments)
    {
        tracing::error!(error = format!("{error:#}"), "BACKCORD couldn't start");
        if !console {
            tell_failed_start(error, data_directory(&arguments).as_deref());
        }
    }
    outcome?;
    backcord_core::memory_ceiling::verify_cli_peak().map_err(anyhow::Error::msg)
}

/// Whether BACKCORD's output reaches someone: a file or pipe it was given, or
/// the console it was started from, which it joins. A Windows program
/// without a console of its own gets neither when opened from Explorer.
#[cfg(all(windows, feature = "desktop"))]
fn has_console() -> bool {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE},
    };
    // SAFETY: neither call takes a pointer; BACKCORD's other threads haven't started.
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        (!output.is_null() && output != INVALID_HANDLE_VALUE)
            || AttachConsole(ATTACH_PARENT_PROCESS) != 0
    }
}

/// Whether `arguments` start the window rather than print or do one thing.
#[cfg(all(windows, feature = "desktop"))]
fn opens_a_window(arguments: &[String]) -> bool {
    arguments.iter().all(|argument| {
        !argument.starts_with('-') || argument == "--preview" || argument == "--data-dir"
    })
}

/// Why a start opened no window when it's that another BACKCORD has the
/// data folder and doesn't answer: words for the person as they are.
#[cfg(feature = "desktop")]
#[derive(Debug)]
struct Unanswered;

#[cfg(feature = "desktop")]
impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "BACKCORD is already running but doesn't answer. End it in Task Manager, then \
             start BACKCORD again.",
        )
    }
}

#[cfg(feature = "desktop")]
impl std::error::Error for Unanswered {}

/// Says in a message box that BACKCORD couldn't start and what to do, and
/// opens the log's folder if asked. Not on a test display, where nobody
/// would close it.
#[cfg(all(windows, feature = "desktop"))]
fn tell_failed_start(error: &anyhow::Error, folder: Option<&std::path::Path>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_YESNO, MessageBoxW,
    };
    if std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        return;
    }
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let unanswered = error.downcast_ref::<Unanswered>().map(ToString::to_string);
    let folder = folder.filter(|_| unanswered.is_none());
    let words = match unanswered {
        Some(words) => backcord_iced::t(words),
        None => backcord_iced::tr(
            "BACKCORD couldn't start. Restart the computer, then try again. If it happens again, backcord.log says why. Open its folder?",
        )
        .into(),
    };
    let buttons = if folder.is_some() { MB_YESNO } else { MB_OK };
    let (words, title) = (wide(&words), wide("BACKCORD"));
    // SAFETY: both strings end in a zero and outlive the call; no window owns it.
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            words.as_ptr(),
            title.as_ptr(),
            buttons | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES
        && let Some(folder) = folder
        && let Err(error) = std::process::Command::new(backcord_core::system_program::explorer())
            .arg(folder)
            .spawn()
    {
        tracing::warn!(%error, "could not open the log's folder");
    }
}

/// The folder BACKCORD keeps its files in, which holds the log without a
/// console, and the crash reports.
#[cfg(feature = "desktop")]
fn data_directory(arguments: &[String]) -> Option<std::path::PathBuf> {
    match arguments
        .iter()
        .position(|argument| argument == "--data-dir")
    {
        Some(index) => arguments.get(index + 1).map(Into::into),
        None => backcord_core::default_directory().ok(),
    }
}

/// What `--help` prints: the commands, and what a start without them opens
/// in this build's window.
fn help() -> String {
    let window = if cfg!(feature = "desktop") {
        "Without arguments, opens BACKCORD's window and restores a saved session.\n\
         --renderer selects tiny-skia (software) or wgpu (gpu) for this start, over the setting.\n\
         If wgpu fails to start, BACKCORD restarts with tiny-skia.\n\
         --background starts in the system tray with a saved session, as starting at sign-in does.\n\
         --safe-mode starts with every plugin and custom theme off, the settings left as they are.\n\
         --connect-directly leaves out the proxy or VLESS Tunnel that is on, for this run.\n\
         --account (or --open-account) USER_ID starts with that Discord account, one Switch Accounts keeps.\n\
         LINK opens a Discord server, channel, message, profile or invite link in BACKCORD.\n\
         --release-discord-links gives discord:// links back to the app that had them, as uninstalling does.\n"
    } else {
        "This build has no window; only the commands below that need none run.\n"
    };
    let system_tools = if cfg!(feature = "desktop") {
        command_line_actions::HELP
    } else {
        ""
    };
    // Scriptable Mode and Headless Mode (`outside_window`).
    let outside_window = if cfg!(feature = "discord") {
        "backcord cli COMMAND runs one command with the saved session and prints JSON (Scriptable Mode, in Plugins); backcord cli help lists them.\n\
         --headless runs without a window (Headless Mode, in Plugins): the saved session, custom plug-ins, IRC Bridge and Folder Mirror. --panel PORT adds a web panel on 127.0.0.1:PORT; --insecure-panel lets it listen on the address its settings name, without encryption.\n"
    } else {
        ""
    };
    let links = if cfg!(feature = "desktop") {
        " | --release-discord-links"
    } else {
        ""
    };
    format!(
        "Usage: backcord [--preview] [--data-dir PATH] [--renderer gpu|software] [--background] [--safe-mode] [--connect-directly] [--account USER_ID] [LINK]\n\
         \x20      backcord [--smoke-test | --version | --help{links}]\n\
         \x20      backcord --call-experiment [--resume PATH]\n\
         \x20      backcord [--voice-demo | --audio-devices]\n\
         \x20      backcord session login --homeserver URL --user USER --password-stdin [--data-dir PATH]\n\
         \x20      backcord session status [--data-dir PATH]\n\
         \x20      backcord session recover --key-stdin [--data-dir PATH]\n\
         \x20      backcord session logout [--data-dir PATH]\n\
         \n\
         {window}{system_tools}{outside_window}\
         --preview opens local sample conversations without connecting to Matrix.\n\
         --smoke-test checks the linked stack without signing in or opening audio devices.\n\
         --version prints which build this is: its version, whether it is a stable release, a nightly or a development build, and its commit.\n\
         --call-experiment creates disposable local accounts and checks encrypted synthetic audio. Start scripts/test-stack up first.\n\
         --voice-demo creates two local accounts and a server with encrypted text and voice channels.\n\
         --audio-devices lists native audio devices and cameras without recording.\n\
         Session commands support password sign-in. Secrets are read from stdin."
    )
}

/// Set only for a process that replaces a failed GPU start.
#[cfg(feature = "desktop")]
const GPU_FALLBACK_REASON: &str = "BACKCORD_GPU_FALLBACK_REASON";

/// The variables to take out of this start's environment, so what it opens,
/// such as a browser, doesn't hand them on. That it's a restart is noted by
/// then. The rest say what a chat window, an account's own window or a
/// software restart is: a start for a link that isn't a restart has them
/// only from a browser one of those opened. It used to wait 10 seconds for a
/// BACKCORD that wasn't ending, or to run as that chat window and lose the
/// link.
#[cfg(feature = "desktop")]
fn not_for_others(restarted: bool, arguments: &[String]) -> Vec<&'static str> {
    let mut names = vec![instance::RESTARTED, update::install::UPDATED_FROM];
    if !restarted && arguments.iter().any(|argument| argument == OPEN_LINK) {
        names.extend([
            backcord_iced::CHAT_WINDOW,
            "BACKCORD_CHAT_WINDOW_PARENT",
            "BACKCORD_WINDOW_ACCOUNT",
            "BACKCORD_WORKER_NETWORK",
            GPU_FALLBACK_REASON,
        ]);
    }
    names
}

/// How BACKCORD starts its window, besides its folder and the preview.
#[cfg_attr(
    not(feature = "desktop"),
    allow(dead_code, reason = "only the window uses it")
)]
struct Start<'a> {
    renderer: Option<&'static str>,
    background: bool,
    /// `--safe-mode`: every plugin and custom theme off for this start.
    safe_mode: bool,
    /// `--account`: the saved Discord account to start with.
    account: Option<String>,
    /// What a restart starts with: the arguments without `--renderer`,
    /// `--background`, `--account` or a link.
    arguments: &'a [String],
    /// A link handed to this start, as one word.
    open_link: Option<String>,
    /// The version whose update started this one, as it said.
    #[cfg(feature = "desktop")]
    updated_from: Option<String>,
}

/// Starts the program an update put in place. An AppImage is replaced already,
/// so its new file starts; an installer runs once this process is gone, and
/// starts the program again itself. If it can't run, the old program starts
/// again, which is what the update promised on failure. The new one is told
/// it came from `left`, this version, unless it's gone back from.
#[cfg(feature = "desktop")]
fn finish_update(
    (prepared, left): (update::install::Prepared, Option<String>),
    arguments: &[String],
    root: &std::path::Path,
) -> Result<()> {
    use update::install::{NotInPlace, Prepared, UPDATED_FROM};
    let updated = |program: &std::path::Path| {
        let mut command = start_again(program, arguments, None, None);
        if let Some(left) = &left {
            command.env(UPDATED_FROM, left);
        }
        command
    };
    let wanted = update::trial::wanted(root) && !other_program::on_trial(root);
    update::trial::prepare(root, &prepared, left.as_deref(), wanted);
    match prepared {
        Prepared::Replaced(program) => go_on(updated(&program)),
        Prepared::Portable {
            new,
            program,
            named,
        } => {
            let placed = update::install::put_in_place(&new, &program, &named, |named| {
                moving(root, &program, named, || updated(named).spawn().map(drop))
            });
            match placed {
                Ok(()) => std::process::exit(0),
                Err(NotInPlace { why, old }) => {
                    tracing::error!(%why, old = %old.display(), "could not put the update in place; starting the old version");
                    relaunch_program(&old, arguments, None, None)
                }
            }
        }
        Prepared::Installer {
            installer,
            sum,
            program,
        } => {
            let left = left.as_deref();
            match update::install::run_installer(&installer, &sum, Some(&program), arguments, left)
            {
                Ok(()) => Ok(()),
                Err(error) => {
                    tracing::error!(%error, "could not run the installer; starting the old version");
                    relaunch(arguments, None, None)
                }
            }
        }
    }
}

/// Starts, with `start`, this program under its new name `to`: whoever tried
/// another BACKCORD has it listed under that before it reads `root`, or under
/// `from` again if it doesn't start.
#[cfg(feature = "desktop")]
fn moving(
    root: &std::path::Path,
    from: &std::path::Path,
    to: &std::path::Path,
    start: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    backcord_iced::program_moved(root, from, to);
    start().inspect_err(|_| backcord_iced::program_moved(root, to, from))
}

/// Puts an update in place as BACKCORD quits, starting nothing after it. One
/// that fails leaves the old version, which offers it again; the log says
/// where it lies if it couldn't get its name back. With nothing
/// started to note that it came from `left`, this version, that's noted in
/// `root` here, once it's in place or its installer runs.
#[cfg(feature = "desktop")]
fn install_quietly(
    (prepared, left): (update::install::Prepared, Option<String>),
    root: &std::path::Path,
) {
    use update::install::Prepared;
    // One being tried leaves starting at sign-in to the one the person had.
    let trial = other_program::on_trial(root);
    let wanted = update::trial::wanted(root) && !trial;
    update::trial::prepare(root, &prepared, left.as_deref(), wanted);
    let done = match prepared {
        // Its file is the new version already.
        Prepared::Replaced(_) => Ok(()),
        Prepared::Portable {
            new,
            program,
            named,
        } => update::install::swap_in(&new, &program, &named)
            .map(|_old| {
                backcord_iced::program_moved(root, &program, &named);
                if !trial {
                    autostart::follow(&named);
                }
            })
            .map_err(|failed| format!("{} (the old one: {})", failed.why, failed.old.display())),
        Prepared::Installer { installer, sum, .. } => {
            update::install::run_installer(&installer, &sum, None, &[], None)
        }
    };
    match done {
        Ok(()) => {
            tracing::info!("the update that waited goes in as BACKCORD quits");
            if let Some(left) = left {
                backcord_iced::ran_before(root, &left);
            }
        }
        Err(error) => tracing::error!(%error, "could not put the update in place"),
    }
}

/// The window system allows one renderer per process, so a failed GPU start,
/// or a changed renderer setting, continues in a new process after this one
/// released its session and runtime. `arguments` no longer hold `--renderer`,
/// so a restart follows the setting, nor `--background`: the window shows.
#[cfg(feature = "desktop")]
fn relaunch(arguments: &[String], gpu_failure: Option<&str>, link: Option<&str>) -> Result<()> {
    let program = backcord_core::program_path().context("could not find BACKCORD to restart it")?;
    relaunch_program(&program, arguments, gpu_failure, link)
}

/// [`relaunch`] with another file, such as the AppImage an update replaced the
/// running one with, whose old path inside its mount is gone.
#[cfg(feature = "desktop")]
fn relaunch_program(
    program: &std::path::Path,
    arguments: &[String],
    gpu_failure: Option<&str>,
    link: Option<&str>,
) -> Result<()> {
    go_on(start_again(program, arguments, gpu_failure, link))
}

/// What starts `program` in this one's place, with what ran beside this one
/// stopped.
#[cfg(feature = "desktop")]
fn start_again(
    program: &std::path::Path,
    arguments: &[String],
    gpu_failure: Option<&str>,
    link: Option<&str>,
) -> std::process::Command {
    // Bot Manager's bots stop here; the new BACKCORD starts its own.
    backcord_core::bot_manager::stop_all();
    // VLESS Tunnel's Xray too: on Unix this process becomes the next one.
    backcord_core::vless_tunnel::stop();
    let mut command = std::process::Command::new(program);
    command.args(arguments);
    // Connect directly: for the next run alone, and again when that one only
    // changes its renderer.
    if backcord_core::discord::next_start_direct()
        || (gpu_failure.is_some() && backcord_core::discord::direct())
    {
        command.arg(CONNECT_DIRECTLY);
    }
    command.env(instance::RESTARTED, "1");
    match gpu_failure {
        Some(reason) => command
            .args(["--renderer", "software"])
            .env(GPU_FALLBACK_REASON, reason),
        None => command.env_remove(GPU_FALLBACK_REASON),
    };
    // Last, as nothing after it is read.
    if let Some(link) = link {
        command.args([OPEN_LINK, link]);
    }
    command
}

/// Ends this process with `command` going on in its place.
#[cfg(feature = "desktop")]
fn go_on(mut command: std::process::Command) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec()).context("could not restart BACKCORD")
    }
    #[cfg(not(unix))]
    {
        // Waiting for the replacement would keep this process and its stopped
        // window alive until the new client closes.
        command.spawn().context("could not restart BACKCORD")?;
        std::process::exit(0);
    }
}

/// Opens the window (docs/client/window.md) with the desktop around it
/// (`desktop`): one BACKCORD for each data folder, the desktop entry,
/// starting at sign-in and Discord's links kept up to date.
#[cfg(feature = "desktop")]
fn launch(
    runtime: BackgroundRuntime,
    root: std::path::PathBuf,
    preview: bool,
    start: Start<'_>,
) -> Result<()> {
    let kept = without_usual_folder(start.arguments, &root);
    let start = Start {
        arguments: &kept,
        ..start
    };
    // A chat window (Pop Out Chat) runs beside the BACKCORD that opened it,
    // whatever the folder allows, and takes nothing meant for it.
    let chat_window =
        std::env::var_os(backcord_iced::CHAT_WINDOW).is_some_and(|room| !room.is_empty());
    let instance = if preview || chat_window {
        instance::Instance::default()
    } else {
        match instance::claim(
            &root,
            || !multiple_windows(&root),
            start.background,
            start.open_link.clone(),
        ) {
            instance::Start::Run(instance) => instance,
            instance::Start::Handed => return Ok(()),
            instance::Start::Unreachable => {
                return Err(anyhow::Error::new(Unanswered)
                    .context(format!("BACKCORD already runs on {}", root.display())));
            }
        }
    };
    // An update that's in place notes which version it took the place of.
    if !preview
        && !chat_window
        && let Some(current) = update::Version::parse(build_info::current().version())
        && let Some(tag) = update::go_back::came_from(start.updated_from.clone(), &current)
    {
        backcord_iced::ran_before(&root, &tag);
    }
    // A program named for another version goes on from its own name, with
    // all this start was given; the new one waits for this one's hold.
    if !preview
        && !chat_window
        && update::install::name_for_version(|named| {
            let old = std::env::current_exe()?;
            moving(&root, &old, named, || {
                std::process::Command::new(named)
                    .args(std::env::args_os().skip(1))
                    .env(instance::RESTARTED, "1")
                    .spawn()
                    .map(drop)
            })
        })
    {
        std::process::exit(0);
    }
    // A version on trial that keeps failing ends here, for the one before.
    // Only the folder's own BACKCORD counts: one beside it, or an account's
    // window, says nothing of how the version starts.
    let went_back = if !preview
        && !chat_window
        && instance.holds()
        && update::trial::noted(&root)
        && std::env::var_os("BACKCORD_WINDOW_ACCOUNT").is_none_or(|id| id.is_empty())
        && !other_program::on_trial(&root)
    {
        let began = update::trial::begin(&root, start.background, |from, to| {
            moving(&root, from, to, || {
                std::process::Command::new(to)
                    .args(std::env::args_os().skip(1))
                    .env(instance::RESTARTED, "1")
                    .spawn()
                    .map(drop)
            })
        });
        match began {
            update::trial::Began::GoneBack => std::process::exit(0),
            update::trial::Began::Here(words) => words,
        }
    } else {
        None
    };
    // Only once this start is the folder's BACKCORD, so a running one
    // never has its login swapped under it.
    // A window of its own for a saved account: pinned to it, the linked
    // account left as it is.
    #[cfg(feature = "discord")]
    let window_account = std::env::var(backcord_core::backcord_discord::token::WINDOW_ACCOUNT)
        .ok()
        .filter(|id| !id.is_empty());
    #[cfg(feature = "discord")]
    if let Some(id) = window_account.as_deref()
        && let Err(error) = backcord_core::backcord_discord::token::pin(id)
    {
        // It used to warn and run unpinned, on the main window's login, where
        // Log Out signed the main account out.
        bail!("could not start with the account of this window: {error}");
    }
    #[cfg(feature = "discord")]
    if let Some(account) = start
        .account
        .as_deref()
        .filter(|_| !preview && window_account.is_none())
    {
        match backcord_core::backcord_discord::token::link_at_start(account) {
            Ok(switched) => {
                tracing::info!(switched, "starting with the account --account names");
            }
            Err(error) => {
                tracing::warn!(%error, "could not start with the account --account names");
            }
        }
    }
    // Before the window maps, as the desktop looks up its icon then.
    #[cfg(target_os = "linux")]
    if !preview {
        desktop_entry::install();
    }
    if !preview {
        autostart::runs_on(&root);
        // Beside the window, which needs neither: they read and write the
        // system's registrations, which an antivirus may hold up.
        let root = root.clone();
        let refresh = move || {
            // An account's own window leaves both naming the main BACKCORD.
            if std::env::var_os("BACKCORD_WINDOW_ACCOUNT").is_some_and(|id| !id.is_empty()) {
                return;
            }
            // Nor does one being tried in its place.
            if other_program::on_trial(&root) {
                return;
            }
            other_program::stays(&root);
        };
        if let Err(error) = std::thread::Builder::new()
            .name("backcord-registrations".into())
            .spawn(refresh)
        {
            tracing::warn!(%error, "could not refresh the system's registrations");
        }
    }
    backcord_core::keep_discord_files(&root);
    // Counts this start, and says whether it's in Safe Mode: asked for, or
    // after three in a row that didn't last.
    // A chat window's start isn't one: it only follows the flag, which the
    // BACKCORD that opened it gives it in Safe Mode.
    backcord_core::sysplus_safe::begin(&root, start.safe_mode, !preview && !chat_window);
    #[cfg(windows)]
    session_end::watch();
    let runtime = std::sync::Arc::new(runtime);
    let shell = desktop::Shell::new(runtime.clone(), preview, instance);
    // The last start's crash report, unless a start has told of it.
    let crash_report = if preview || chat_window {
        None
    } else {
        crash::unseen(&root)
    };
    let ran = backcord_iced::run(
        runtime,
        root.clone(),
        backcord_iced::Options {
            preview,
            renderer: start.renderer.map(|renderer| renderer == "gpu"),
            gpu_failure: std::env::var(GPU_FALLBACK_REASON).ok(),
            crash_report,
            went_back,
            background: start.background,
            open_link: start.open_link.clone(),
            desktop: shell.clone(),
            build: {
                let build = build_info::current();
                backcord_iced::Build {
                    headline: format!("BACKCORD {}", build.version()),
                    channel: String::new(),
                    details: String::new(),
                    tone: build.channel().tone(),
                    summary: format!("BACKCORD {}", build.version()),
                    version: build.version().to_owned(),
                }
            },
        },
    );
    // The window ended as it should (closed, quit, restarting): this start
    // didn't fail, however short it was. A crash or a kill never gets here.
    if ran.is_ok() && !preview && !chat_window {
        backcord_core::sysplus_safe::ended(&root);
        update::trial::ended(matches!(ran, Ok(backcord_iced::Exit::UseSoftware(_))));
    }
    shell.closed();
    // Whatever starts next mustn't hand itself to this ending BACKCORD.
    shell.release_instance();
    match ran? {
        // An update that waited for a call to end is put in place all the
        // same: the next start is the new version.
        backcord_iced::Exit::Closed => {
            // Unless it quit to be uninstalled: that would put it back.
            #[cfg(windows)]
            if session_end::uninstalling() {
                return Ok(());
            }
            if let Some(prepared) = shell.take_prepared() {
                install_quietly(prepared, &root);
            }
            Ok(())
        }
        backcord_iced::Exit::Update => match shell.take_prepared() {
            Some(prepared) => finish_update(prepared, start.arguments, &root),
            None => Ok(()),
        },
        // The GPU failed before anything opened the link: the next start
        // does. Lost later, the link was opened long ago.
        backcord_iced::Exit::UseSoftware(reason) => {
            let link = start.open_link.as_deref();
            let link = link.filter(|_| !backcord_iced::gpu_lost());
            let safe = backcord_core::sysplus_safe::active();
            relaunch(&again(start.arguments, safe), Some(&reason), link)
        }
        // It has the settings already copied; should it not start, this one
        // goes on.
        backcord_iced::Exit::Other(program) => {
            let started = if other_program::as_looked(&program) {
                on_folder(start.arguments, &root).and_then(|arguments| {
                    let program = std::path::Path::new(&program.path);
                    relaunch_program(program, &arguments, None, None)
                })
            } else {
                Err(anyhow::anyhow!("its file isn't what was looked at"))
            };
            started.or_else(|error| {
                tracing::error!(%error, "the other BACKCORD didn't start; starting this one again");
                relaunch(start.arguments, None, None)
            })
        }
        backcord_iced::Exit::Restart => {
            // Plugins' Restart in Safe Mode; any other restart is a usual one.
            let safe = backcord_core::sysplus_safe::next_start_safe();
            let arguments = again(start.arguments, safe);
            // A restart puts an update that waited in place too.
            match shell.take_prepared() {
                Some(prepared) => finish_update(prepared, &arguments, &root),
                None => relaunch(&arguments, None, None),
            }
        }
    }
}

/// `arguments` without a `--data-dir` that only names the folder this program
/// takes by itself, as one that comes back from another is given
/// ([`on_folder`]): kept, a restart would stay on it once BACKCORD is made
/// portable.
#[cfg(feature = "desktop")]
fn without_usual_folder(arguments: &[String], root: &std::path::Path) -> Vec<String> {
    let mut kept = arguments.to_vec();
    if backcord_core::default_directory().is_ok_and(|usual| usual == root)
        && let Some(at) = kept.iter().position(|argument| argument == "--data-dir")
    {
        kept.drain(at..(at + 2).min(kept.len()));
    }
    kept
}

/// `arguments` for another program to run on `root`: without `--data-dir` it
/// would open the portable folder beside itself, or the usual one.
#[cfg(feature = "desktop")]
fn on_folder(arguments: &[String], root: &std::path::Path) -> Result<Vec<String>> {
    if arguments.iter().any(|argument| argument == "--data-dir") {
        return Ok(arguments.to_vec());
    }
    let root = autostart::path_text(std::path::absolute(root)?)?;
    let mut all = vec!["--data-dir".to_owned(), root];
    all.extend_from_slice(arguments);
    Ok(all)
}

/// The arguments BACKCORD starts again with: this start's, in Safe Mode if
/// `safe`.
#[cfg(feature = "desktop")]
fn again(arguments: &[String], safe: bool) -> Vec<String> {
    let mut arguments = arguments.to_vec();
    if safe {
        arguments.push("--safe-mode".into());
    }
    arguments
}

/// Whether Settings → Advanced allows more than one BACKCORD on a folder, as
/// `layout.json` keeps it. Asked only while another runs there: any other
/// start reads the file once, for its window.
#[cfg(feature = "desktop")]
fn multiple_windows(root: &std::path::Path) -> bool {
    std::fs::read(root.join("layout.json")).is_ok_and(|bytes| allows_more(&bytes))
}

/// Whether `layout` allows more than one. Only that key is taken from it, as
/// the window reads the whole again: it has themes, notes and lists.
#[cfg(feature = "desktop")]
fn allows_more(layout: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Windows {
        multiple_windows: Option<bool>,
    }
    serde_json::from_slice::<Windows>(layout)
        .is_ok_and(|windows| windows.multiple_windows == Some(true))
}

#[cfg(not(feature = "desktop"))]
fn launch(_: BackgroundRuntime, _: std::path::PathBuf, _: bool, _: Start<'_>) -> Result<()> {
    bail!(
        "this build has no desktop UI; run --help for headless commands or rebuild with default features"
    )
}

/// Whether `flag` was given, taking it out of `arguments`.
fn flag_argument(arguments: &mut Vec<String>, flag: &str) -> bool {
    let before = arguments.len();
    arguments.retain(|argument| argument != flag);
    arguments.len() != before
}

/// Leaves out the proxy or VLESS Tunnel that is on, for this run: what the
/// window's Connect directly restarts with.
const CONNECT_DIRECTLY: &str = "--connect-directly";

/// The first word of a Scriptable Mode command: `backcord cli ...`.
const MR4_CLI: &str = "cli";

/// Comes before the link a desktop hands BACKCORD, as its registrations
/// write it: `backcord --open-link LINK`.
const OPEN_LINK: &str = "--open-link";

/// Gives `discord:` back to the app that had it; the uninstaller runs it.
#[cfg(feature = "desktop")]
const RELEASE_DISCORD_LINKS: &str = "--release-discord-links";

/// The link after `--open-link`, taking both, and anything after them, out
/// of `arguments`. Windows writes a link into the registered command line
/// as it comes, so one holding a quote splits into more arguments there:
/// none of them is ever read as an option, and with more than one the link
/// goes too, `Err` holding how many were refused. Without a link, as a
/// desktop entry's `%u` is when the menu starts it, there's none.
fn handed_link(arguments: &mut Vec<String>) -> Result<Option<String>, usize> {
    let Some(index) = arguments.iter().position(|argument| argument == OPEN_LINK) else {
        return Ok(None);
    };
    let mut handed = arguments.split_off(index);
    match handed.len() {
        1 => Ok(None),
        2 => Ok(handed.pop()),
        count => Err(count - 1),
    }
}

/// Links given as arguments, taking them out of `arguments`: anything
/// under `discord:` or `backcord:`, whether or not BACKCORD has a place for
/// it, and Discord's web links that it has.
fn link_arguments(arguments: &mut Vec<String>) -> Vec<String> {
    arguments
        .extract_if(.., |argument| {
            argument.split_once(':').is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("discord") || scheme.eq_ignore_ascii_case("backcord")
            }) || written_link(argument).is_some()
        })
        .collect()
}

/// A link as one word, when it names a place this BACKCORD can open.
fn written_link(link: &str) -> Option<String> {
    #[cfg(feature = "desktop")]
    return backcord_core::discord::discord_link(link);
    #[cfg(not(feature = "desktop"))]
    {
        let _ = link;
        None
    }
}

/// The Discord account `--account` names, by its user id, as Discord's own
/// desktop client takes it; `--open-account`, which opens another account's
/// window there, starts with it too, as a BACKCORD shows one account at a
/// time. Both are taken out of `arguments`.
fn account_argument(arguments: &mut Vec<String>) -> Result<Option<String>> {
    let mut account: Option<String> = None;
    while let Some(index) = arguments
        .iter()
        .position(|argument| argument == "--account" || argument == "--open-account")
    {
        let id = match arguments.get(index + 1) {
            Some(id) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => {
                id.clone()
            }
            _ => bail!("--account requires a Discord user id"),
        };
        arguments.drain(index..index + 2);
        if account.as_ref().is_some_and(|named| *named != id) {
            bail!("specify one account; BACKCORD shows one at a time");
        }
        account = Some(id);
    }
    Ok(account)
}

/// The renderer `--renderer` asks for; without it, the setting decides.
fn renderer_argument(arguments: &mut Vec<String>) -> Result<Option<&'static str>> {
    let Some(index) = arguments
        .iter()
        .position(|argument| argument == "--renderer")
    else {
        return Ok(None);
    };
    let renderer = match arguments.get(index + 1).map(String::as_str) {
        Some("gpu") => "gpu",
        Some("software") => "software",
        _ => bail!("--renderer requires gpu or software"),
    };
    arguments.drain(index..index + 2);
    if arguments.iter().any(|argument| argument == "--renderer") {
        bail!("specify --renderer once");
    }
    Ok(Some(renderer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(arguments: &[&str]) -> Vec<String> {
        arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect()
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn more_windows_only_where_the_settings_say_so() {
        assert!(allows_more(
            br#"{"theme": {"a": [1]}, "multiple_windows": true, "z": null}"#
        ));
        for layout in [
            r#"{"multiple_windows": false}"#,
            r#"{"multiple_windows": null}"#,
            r#"{"multiple_windows": "yes"}"#,
            r#"{"theme": "sakura"}"#,
            "[]",
            "",
        ] {
            assert!(!allows_more(layout.as_bytes()), "{layout}");
        }
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn safe_mode_goes_on_in_the_next_start() {
        let mut arguments = again(&strings(&["--data-dir", "folder"]), true);
        assert!(flag_argument(&mut arguments, "--safe-mode"));
        assert_eq!(arguments, ["--data-dir", "folder"]);
        assert_eq!(again(&arguments, false), arguments);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn another_program_is_told_the_folder_this_one_runs_on() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_str().unwrap();
        let told = on_folder(&strings(&["--safe-mode"]), folder.path()).unwrap();
        assert_eq!(told, ["--data-dir", root, "--safe-mode"]);
        // Given one already, it keeps that.
        assert_eq!(on_folder(&told, std::path::Path::new("x")).unwrap(), told);
        assert_eq!(without_usual_folder(&told, folder.path()), told);
        // The one this program takes by itself needn't be said.
        let usual = backcord_core::default_directory().unwrap();
        let told = on_folder(&strings(&["--safe-mode"]), &usual).unwrap();
        assert_eq!(without_usual_folder(&told, &usual), ["--safe-mode"]);
    }

    #[test]
    fn the_account_to_start_with_is_taken_out() {
        let mut arguments = strings(&["--account", "42", "--data-dir", "folder"]);
        assert_eq!(account_argument(&mut arguments).unwrap(), Some("42".into()));
        assert_eq!(arguments, ["--data-dir", "folder"]);
        let mut arguments = strings(&["--open-account", "42", "--account", "42"]);
        assert_eq!(account_argument(&mut arguments).unwrap(), Some("42".into()));
        assert!(arguments.is_empty());
        assert!(
            account_argument(&mut strings(&["--account", "7", "--open-account", "8"])).is_err()
        );
        assert!(account_argument(&mut strings(&["--account", "--preview"])).is_err());
        assert!(account_argument(&mut strings(&["--account"])).is_err());
        assert_eq!(
            account_argument(&mut strings(&["--preview"])).unwrap(),
            None
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn a_link_from_a_browser_backcord_opened_starts_as_any_other() {
        let link = strings(&[OPEN_LINK, "backcord://channels/@me/20"]);
        let taken = not_for_others(false, &link);
        for name in [
            instance::RESTARTED,
            update::install::UPDATED_FROM,
            backcord_iced::CHAT_WINDOW,
            "BACKCORD_CHAT_WINDOW_PARENT",
            "BACKCORD_WINDOW_ACCOUNT",
        ] {
            assert!(taken.contains(&name), "{name}");
        }
        // A restart, with the link nothing opened yet, and a window started
        // for a chat or an account keep what they are.
        let always = [instance::RESTARTED, update::install::UPDATED_FROM];
        assert_eq!(not_for_others(true, &link), always);
        let window = strings(&["--data-dir", "folder"]);
        assert_eq!(not_for_others(false, &window), always);
    }

    #[test]
    fn a_handed_link_is_never_read_as_an_option() {
        let mut arguments = strings(&["--data-dir", "folder", OPEN_LINK, "--preview"]);
        assert_eq!(handed_link(&mut arguments), Ok(Some("--preview".into())));
        assert_eq!(arguments, ["--data-dir", "folder"]);
        // `discord://-/channels/1/2" --data-dir "\\host\share`, put
        // into `"backcord.exe" --open-link "%1"` as Windows does.
        let mut arguments = strings(&[
            OPEN_LINK,
            "discord://-/channels/1/2",
            "--data-dir",
            r"\\host\share",
        ]);
        assert_eq!(handed_link(&mut arguments), Err(3));
        assert!(arguments.is_empty());
        let mut arguments = strings(&["--background", OPEN_LINK]);
        assert_eq!(handed_link(&mut arguments), Ok(None));
        assert_eq!(arguments, ["--background"]);
    }

    #[test]
    fn every_link_argument_is_taken_out() {
        let mut arguments = strings(&[
            "--data-dir",
            "folder",
            "discord://-/library",
            "BACKCORD://channels/@me",
            "https://example.com/channels/10/11",
        ]);
        assert_eq!(
            link_arguments(&mut arguments),
            ["discord://-/library", "BACKCORD://channels/@me"]
        );
        assert_eq!(
            arguments,
            ["--data-dir", "folder", "https://example.com/channels/10/11"]
        );
        let mut arguments = strings(&["session", "status"]);
        assert!(link_arguments(&mut arguments).is_empty());
        assert_eq!(arguments, ["session", "status"]);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn a_discord_web_link_is_taken_out_and_written_as_one_word() {
        let mut arguments = strings(&["https://discord.com/channels/10/11?a b"]);
        let links = link_arguments(&mut arguments);
        assert!(arguments.is_empty());
        assert_eq!(
            written_link(&links[0]).as_deref(),
            Some("https://discord.com/channels/10/11?a%20b")
        );
        assert_eq!(written_link("discord://-/settings/account"), None);
    }
}
