//! Command-Line Actions' flags (Settings → Plugins), `--minimized`,
//! `--demo`, `--repair` and `--peak-mb`, read off the arguments before
//! the rest of them are.

use anyhow::{Result, bail};

/// What a command is handed to the running BACKCORD as, its action after it.
#[cfg(feature = "desktop")]
const ACTION_LINK: &str = backcord_iced::MQ11_ACTION_LINK;
#[cfg(not(feature = "desktop"))]
const ACTION_LINK: &str = "backcord:action/";

/// The flags that name a keybind's action, and the action.
const FLAGS: [(&str, &str); 7] = [
    ("--toggle-mic", "toggle_mute"),
    ("--toggle-mute", "toggle_mute"),
    ("--toggle-deafen", "toggle_deafen"),
    ("--toggle-vad", "toggle_voice_mode"),
    ("--disconnect", "disconnect_voice"),
    ("--toggle-camera", "toggle_camera"),
    ("--show", "show_window"),
];

/// What was asked of this start besides the usual.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// A command for the running BACKCORD, as the link it's handed as.
    pub action: Option<String>,
    /// `--minimized`: start in the tray, as `--background`.
    pub minimized: bool,
    /// `--repair`: the settings file's checked copy put back first.
    #[cfg_attr(
        not(feature = "desktop"),
        allow(dead_code, reason = "only the window's start repairs")
    )]
    pub repair: bool,
    /// `--peak-mb N`: a memory ceiling for this run, checked on closing.
    pub peak_mb: Option<u64>,
}

fn take_flag(arguments: &mut Vec<String>, flag: &str) -> bool {
    let before = arguments.len();
    arguments.retain(|argument| argument != flag);
    arguments.len() != before
}

/// `--jump WORD`, taken out: what the taskbar's menu asked for, as the link
/// it's handed as.
#[cfg(feature = "desktop")]
fn take_jump(arguments: &mut Vec<String>) -> Result<Option<String>> {
    let Some(index) = arguments.iter().position(|argument| argument == "--jump") else {
        return Ok(None);
    };
    let Some(word) = arguments
        .get(index + 1)
        .filter(|word| backcord_iced::jump_choice(word).is_some())
        .cloned()
    else {
        bail!("--jump requires mute, deafen, online, idle, dnd or invisible");
    };
    arguments.drain(index..index + 2);
    Ok(Some(format!("{}{word}", backcord_iced::JUMP_LINK)))
}

/// Takes the flags out of `arguments`; `--demo` becomes `--preview`.
pub fn take(arguments: &mut Vec<String>) -> Result<Asked> {
    let mut asked = Asked {
        minimized: take_flag(arguments, "--minimized"),
        repair: take_flag(arguments, "--repair"),
        ..Asked::default()
    };
    for argument in arguments.iter_mut() {
        if argument == "--demo" {
            "--preview".clone_into(argument);
        }
    }
    let mut actions: Vec<String> = FLAGS
        .iter()
        .filter(|(flag, _)| take_flag(arguments, flag))
        .map(|(_, action)| (*action).to_owned())
        .collect();
    while let Some(index) = arguments
        .iter()
        .position(|argument| argument == "--run-shortcut")
    {
        let Some(name) = arguments.get(index + 1).map(|name| name.replace('-', "_")) else {
            bail!("--run-shortcut requires an action's name, such as toggle_mute");
        };
        let action: backcord_core::keybinds::Action =
            serde_json::from_value(serde_json::Value::String(name.to_ascii_lowercase()))
                .unwrap_or_default();
        if action == backcord_core::keybinds::Action::Unassigned || action.holds() {
            bail!("--run-shortcut: {name} isn't an action BACKCORD can run once");
        }
        arguments.drain(index..index + 2);
        actions.push(name.to_ascii_lowercase());
    }
    actions.dedup();
    // The taskbar's menu, its words BACKCORD's own (`jump_list.rs`).
    #[cfg(feature = "desktop")]
    let jump = take_jump(arguments)?;
    #[cfg(not(feature = "desktop"))]
    let jump = None;
    asked.action = match actions.as_slice() {
        [] if jump.is_some() => jump,
        [] => None,
        [action] => Some(format!("{ACTION_LINK}{action}")),
        _ => bail!("specify one action"),
    };
    while let Some(index) = arguments
        .iter()
        .position(|argument| argument == "--peak-mb")
    {
        let Some(mb) = arguments
            .get(index + 1)
            .and_then(|mb| mb.parse::<u64>().ok())
            .filter(|mb| *mb > 0)
        else {
            bail!("--peak-mb requires a number of megabytes, such as 400");
        };
        arguments.drain(index..index + 2);
        asked.peak_mb = Some(mb);
    }
    Ok(asked)
}

/// What `--help` says of them.
pub const HELP: &str = "--toggle-mic, --toggle-deafen, --toggle-vad, --disconnect, --toggle-camera, --show and --run-shortcut ACTION act on the running BACKCORD while Settings → Plugins → Command-Line Actions is on.\n\
     --minimized starts in the tray, as --background does; --demo opens the preview, as --preview does.\n\
     --repair puts back the checked copy of the settings Startup Integrity Check keeps, then starts.\n\
     --peak-mb N holds BACKCORD under N MB for this run and ends with an error if its peak went past it.\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn flags_become_a_command_and_leave_the_rest() {
        let mut arguments = strings(&["--data-dir", "folder", "--toggle-mic", "--minimized"]);
        let asked = take(&mut arguments).unwrap();
        assert_eq!(asked.action.as_deref(), Some("backcord:action/toggle_mute"));
        assert!(asked.minimized);
        assert_eq!(arguments, ["--data-dir", "folder"]);

        let mut arguments = strings(&["--run-shortcut", "toggle-stream-proof", "--demo"]);
        let asked = take(&mut arguments).unwrap();
        assert_eq!(
            asked.action.as_deref(),
            Some("backcord:action/toggle_stream_proof")
        );
        assert_eq!(arguments, ["--preview"]);

        let mut arguments = strings(&["--peak-mb", "96", "--repair"]);
        let asked = take(&mut arguments).unwrap();
        assert_eq!(asked.peak_mb, Some(96));
        assert!(asked.repair);
        assert!(arguments.is_empty());
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn the_taskbars_menu_is_a_command_of_its_own() {
        let mut arguments = strings(&["--data-dir", "folder", "--jump", "dnd"]);
        let asked = take(&mut arguments).unwrap();
        assert_eq!(asked.action.as_deref(), Some("backcord:jump/dnd"));
        assert_eq!(arguments, ["--data-dir", "folder"]);
        assert!(take(&mut strings(&["--jump", "quit"])).is_err());
        assert!(take(&mut strings(&["--jump"])).is_err());
    }

    #[test]
    fn bad_flags_are_refused() {
        assert!(take(&mut strings(&["--run-shortcut"])).is_err());
        assert!(take(&mut strings(&["--run-shortcut", "fly"])).is_err());
        assert!(take(&mut strings(&["--run-shortcut", "push_to_talk"])).is_err());
        assert!(take(&mut strings(&["--toggle-mic", "--toggle-deafen"])).is_err());
        assert!(take(&mut strings(&["--peak-mb", "lots"])).is_err());
        assert_eq!(take(&mut strings(&[])).unwrap(), Asked::default());
    }
}
