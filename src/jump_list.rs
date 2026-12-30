//! The menu of BACKCORD's taskbar button on Windows, its jump list: the
//! places opened last, then Mute, Deafen and the statuses
//! (`ICustomDestinationList`). Each row starts BACKCORD again with a link or
//! `--jump`, which that start hands to the one running (`instance.rs`).
//! Windows keeps the list in a file, so it's written on a thread of its own,
//! once in five seconds at most, and only when it changed.

use std::sync::{Mutex, PoisonError};

use ::windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, StructuredStorage::PROPVARIANT,
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, Result},
};
use backcord_iced::{JumpList, JumpRow};

/// PKEY_Title: a row's words.
const TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};
/// PKEY_AppUserModel_IsDestListSeparator: a row that's a line.
const SEPARATOR: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 6,
};

/// The list to write next, and whether a thread is at it.
static NEXT: Mutex<(Option<JumpList>, bool)> = Mutex::new((None, false));

/// The links of the conversations taken off the list by hand this run, as
/// [`command`] writes them: Windows tells of each only once.
static REMOVED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Shows `list` from now on.
pub fn show(list: JumpList) {
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    next.0 = Some(list);
    if next.1 {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("backcord-jump-list".into())
        .spawn(work);
    match spawned {
        Ok(_) => next.1 = true,
        Err(error) => tracing::warn!(%error, "could not write the taskbar's menu"),
    }
}

fn work() {
    // SAFETY: COM for this thread, let go of below as it ends.
    let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    loop {
        // Going through several places writes the last alone.
        std::thread::sleep(std::time::Duration::from_secs(5));
        let list = {
            let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
            let list = next.0.take();
            next.1 = list.is_some();
            list
        };
        let Some(list) = list else {
            break;
        };
        if ready && let Err(error) = write(&list) {
            tracing::debug!(%error, "Windows did not take the taskbar's menu");
        }
    }
    if ready {
        // SAFETY: pairs with the call above, everything made here gone.
        unsafe { CoUninitialize() };
    }
}

fn write(list: &JumpList) -> Result<()> {
    let folder = match crate::autostart::folder_arguments() {
        Ok(folder) => folder,
        Err(error) => {
            tracing::warn!(%error, "no taskbar menu: its rows couldn't name the data folder");
            return Ok(());
        }
    };
    // SAFETY: COM calls on this thread's own objects; the strings and the
    // keys live through each call that reads them.
    unsafe {
        let menu: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut room = 0u32;
        let removed: IObjectArray = menu.BeginList(&raw mut room)?;
        // Those taken off the list by hand stay off: Windows refuses a
        // category with one of them.
        let newest = list
            .places
            .first()
            .filter(|_| list.opened)
            .map(|row| command(&folder, &row.arguments));
        let taken = left_off(
            &mut REMOVED.lock().unwrap_or_else(PoisonError::into_inner),
            arguments_in(&removed),
            newest.as_deref(),
        );
        let places: Vec<&JumpRow> = list
            .places
            .iter()
            .filter(|row| !taken.contains(&command(&folder, &row.arguments)))
            .take(room as usize)
            .collect();
        // Refused where recent items are turned off in Windows' settings;
        // the tasks still show.
        if !places.is_empty()
            && let Err(error) = menu.AppendCategory(
                &HSTRING::from(list.heading.as_str()),
                &rows(&folder, &places)?,
            )
        {
            tracing::debug!(%error, "Windows shows no recent places");
        }
        menu.AddUserTasks(&rows(&folder, &list.tasks.iter().collect::<Vec<_>>())?)?;
        menu.CommitList()
    }
}

/// The links to leave off this list: those `now` told of as taken off, and
/// those `before`, which keeps them for the next lists. `newest`, the
/// conversation opened last, comes back, from the next list on if it was
/// only now taken off.
fn left_off(before: &mut Vec<String>, now: Vec<String>, newest: Option<&str>) -> Vec<String> {
    before.retain(|link| Some(link.as_str()) != newest);
    let mut off = before.clone();
    for link in now {
        if Some(link.as_str()) != newest && !before.contains(&link) {
            before.push(link.clone());
        }
        off.push(link);
    }
    off
}

/// The arguments of each link in `links`.
unsafe fn arguments_in(links: &IObjectArray) -> Vec<String> {
    // SAFETY: reads the array's own links, into a buffer of its size.
    unsafe {
        let count = links.GetCount().unwrap_or(0);
        (0..count)
            .filter_map(|index| {
                let link: IShellLinkW = links.GetAt(index).ok()?;
                let mut written = [0u16; 1024];
                link.GetArguments(&mut written).ok()?;
                let end = written.iter().position(|unit| *unit == 0)?;
                Some(String::from_utf16_lossy(&written[..end]))
            })
            .collect()
    }
}

unsafe fn rows(folder: &[String], rows: &[&JumpRow]) -> Result<IObjectArray> {
    let program = std::env::current_exe().unwrap_or_default();
    let program = HSTRING::from(program.as_path());
    // SAFETY: as in `write`.
    unsafe {
        let made: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for row in rows {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let store: IPropertyStore = link.cast()?;
            if row.arguments.is_empty() {
                store.SetValue(&SEPARATOR, &PROPVARIANT::from(true))?;
            } else {
                link.SetPath(&program)?;
                link.SetIconLocation(&program, 0)?;
                link.SetArguments(&HSTRING::from(command(folder, &row.arguments)))?;
                store.SetValue(&TITLE, &PROPVARIANT::from(row.label.as_str()))?;
            }
            store.Commit()?;
            made.AddObject(&link)?;
        }
        made.cast()
    }
}

/// A row's arguments as one command line, on the `folder` this BACKCORD runs
/// on, so they reach it and not another.
fn command(folder: &[String], arguments: &[String]) -> String {
    folder
        .iter()
        .chain(arguments)
        .map(|word| crate::autostart::windows_argument(word))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{command, left_off};

    #[test]
    fn a_row_starts_backcord_on_its_folder() {
        let words = |words: &[&str]| {
            words
                .iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(command(&[], &words(&["--jump", "mute"])), "--jump mute");
        assert_eq!(
            command(
                &words(&["--data-dir", r"C:\My data"]),
                &words(&["--jump", "mute"])
            ),
            r#"--data-dir "C:\My data" --jump mute"#
        );
    }

    #[test]
    fn a_conversation_taken_off_stays_off_until_it_is_opened_again() {
        let mut before = Vec::new();
        assert_eq!(left_off(&mut before, vec!["a".into()], Some("b")), ["a"]);
        assert_eq!(left_off(&mut before, Vec::new(), Some("b")), ["a"]);
        assert!(left_off(&mut before, Vec::new(), Some("a")).is_empty());
        assert!(before.is_empty());
        assert_eq!(
            left_off(&mut before, vec!["a".into()], Some("a")),
            ["a"],
            "Windows refuses it in the list that tells of it"
        );
        assert!(left_off(&mut before, Vec::new(), None).is_empty());
    }
}
