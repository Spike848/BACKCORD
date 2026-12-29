//! A wallpaper for one server ("Wallpaper here" in its menu): entering it,
//! its picture takes the background's place, and leaving it the usual one
//! comes back. The picture is made while the one before still shows, then
//! they change under the veil the themes turn under, once for both. The
//! file is copied into the data folder; `server_wallpapers` in
//! `layout.json` has its name by server, and stays on this computer. The
//! background's blur and opacity are the same everywhere. See
//! docs/themes.md.

use std::path::{Path, PathBuf};

use backcord_core::application::Navigation;
use backcord_iced_kit::i18n::tr;
use iced::{Element, Task};

use crate::{
    app::{App, Message},
    backdrop::{self, Event},
    controls::{Kind, action},
    ctx::{Ctx, Cx},
    form,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
};

/// What the files' names begin with.
const FILE: &str = "server-wallpaper-";

/// The name, before its extension, of `server`'s file in the data folder.
pub fn file_name(server: &str) -> String {
    let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    format!("{FILE}{}", server.chars().map(plain).collect::<String>())
}

/// Where `kept`, a name of `layout.json`'s, is in the data folder; none for
/// one BACKCORD didn't write, which may be anywhere.
fn path(root: &Path, kept: &str) -> Option<PathBuf> {
    let plain = Path::new(kept).file_name().and_then(|name| name.to_str()) == Some(kept);
    (plain && kept.starts_with(FILE)).then(|| root.join(kept))
}

/// The wallpaper the server open has of its own; none in the DMs and in Safe
/// Mode, while a color theme is in the background's place, or for one that
/// couldn't be read.
fn wanted(app: &App) -> Option<String> {
    let kept = &app.layout.server_wallpapers;
    if kept.is_empty() || app.sysplus.safe || crate::colour_theme::on(&app.layout.prefs) {
        return None;
    }
    let Navigation::Server(server) = &app.client.state().navigation else {
        return None;
    };
    let file = path(app.client.root(), kept.get(server)?)?;
    let file = file.to_string_lossy().into_owned();
    (!backdrop::unreadable_here(app, &file)).then_some(file)
}

/// Has the background of the server open made, as it's another than the
/// one shown for it.
pub fn follow(app: &mut App) -> Task<Message> {
    let wanted = wanted(app);
    if backdrop::going_to(app, wanted.as_deref()) {
        return Task::none();
    }
    if crate::colour_theme::on(&app.layout.prefs) {
        backdrop::leave_here(app);
        return Task::none();
    }
    if app.layout.prefs.backdrop_here == wanted {
        backdrop::stay_here(app);
        return Task::none();
    }
    backdrop::go_here(app, wanted)
}

fn store(app: &App) {
    crate::layout::store(
        app.client.root(),
        "server_wallpapers",
        &app.layout.server_wallpapers,
    );
}

/// Keeps `file`, just copied in, as `server`'s.
pub fn keep(app: &mut App, server: &str, file: &str) {
    let Some(name) = Path::new(file).file_name().and_then(|name| name.to_str()) else {
        return;
    };
    app.layout
        .server_wallpapers
        .insert(server.to_owned(), name.to_owned());
    store(app);
}

/// Takes `server`'s away, and its file.
pub fn remove(app: &mut App, server: &str) {
    if let Some(name) = app.layout.server_wallpapers.remove(server) {
        erase(app.client.root(), &name);
        store(app);
    }
}

/// Themes' Reset of the server themes: every server's wallpaper too. The
/// usual background comes back as the window syncs.
pub fn clear(cx: &mut Cx<'_>) {
    for name in std::mem::take(&mut cx.layout.server_wallpapers).values() {
        erase(cx.client.root(), name);
    }
    cx.keep("server_wallpapers", &cx.layout.server_wallpapers);
    cx.touch();
}

fn erase(root: &Path, name: &str) {
    if let Some(file) = path(root, name)
        && let Err(error) = std::fs::remove_file(file)
    {
        tracing::debug!(%error, "could not remove a server's wallpaper");
    }
}

/// "Wallpaper here" in the menu of the server `id`: Choose image, and Remove
/// with one there.
pub fn row(app: &App, id: &str) -> MenuRow {
    let choice = |act: &str, label: &'static str| {
        MenuRow::plain(MenuAct::ServerWallpaper, tr(label)).key(format!("{act}|{id}"))
    };
    let mut submenu = vec![choice("pick", "Choose image")];
    if app.layout.server_wallpapers.contains_key(id) {
        submenu.push(choice("remove", "Remove"));
    }
    MenuRow {
        submenu,
        ..MenuRow::new(MenuAct::ServerWallpaper, tr("Wallpaper here"), Icon::Image)
    }
}

/// A row of [`row`]'s was chosen.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let event = match key.split_once('|') {
        Some(("pick", server)) => Event::PickHere(server.to_owned()),
        Some(("remove", server)) => Event::RemoveHere(server.to_owned()),
        _ => return focus,
    };
    Task::batch([focus, backdrop::update(app, event)])
}

/// Themes' list of the servers with a wallpaper of their own, each with its
/// Remove.
pub fn list<'a>(ctx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    ctx.layout
        .server_wallpapers
        .keys()
        .map(|id| {
            let server = ctx.state.servers.iter().find(|server| &server.id == id);
            let server = server.map_or_else(
                || tr("A server not in this account").to_owned(),
                |server| server.name.clone(),
            );
            let remove = action(
                theme,
                tr("Remove"),
                Kind::Plain,
                Some(Message::Backdrop(Event::RemoveHere(id.clone()))),
            );
            form::beside(
                iced::widget::column![
                    crate::elide::elide(server).size(16).color(theme.text),
                    iced::widget::text(tr("Its own wallpaper"))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(2),
                remove.small(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_file_has_a_plain_name_and_no_other_is_read() {
        assert_eq!(file_name("discord:10"), "server-wallpaper-discord-10");
        assert_eq!(file_name("../a\\b"), "server-wallpaper----a-b");
        let root = Path::new("data");
        let kept = "server-wallpaper-coop.png";
        assert_eq!(path(root, kept), Some(root.join(kept)));
        for other in [
            "layout.json",
            "../server-wallpaper-a.png",
            "server-wallpaper-/x.png",
            "",
        ] {
            assert_eq!(path(root, other), None, "{other}");
        }
    }
}
