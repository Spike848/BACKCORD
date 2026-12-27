//! A theme for one server ("Theme here" in its menu): entering it, the
//! window turns to that theme under the veil Auto Theme Switcher uses, and
//! leaving it, back to the one chosen in Themes, which is never written
//! over (`Themes::here`). It brings its colours and icons alone: the
//! background, the glow, the shapes, the face, the emoji and Terminal's
//! layout stay the chosen theme's. The choices are `server_themes` in
//! `layout.json`; with none, a sync looks at one empty map. See
//! docs/themes.md.

use backcord_core::{application::Navigation, theme as palette};
use backcord_iced_kit::i18n::tr;
use iced::{Element, Task, widget::text};

use crate::{
    app::{App, Message},
    controls::{Check, Kind, action},
    ctx::{Ctx, Cx},
    form,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::{ThemeEvent, appearance_event},
};

/// The theme the server open has of its own, by id; none in the DMs and in
/// Safe Mode, or once it was deleted.
pub fn wanted(app: &App) -> Option<String> {
    let kept = &app.layout.server_themes;
    if kept.is_empty() || app.sysplus.safe {
        return None;
    }
    let Navigation::Server(server) = &app.client.state().navigation else {
        return None;
    };
    kept.get(server).filter(|id| app.themes.has(id)).cloned()
}

/// Turns the window to the theme of the server open, as it's another than
/// the one shown for it.
pub fn follow(app: &mut App) -> Task<Message> {
    let wanted = wanted(app);
    if app.themes.here == wanted {
        return app.lift_needless_veil();
    }
    app.turn_here(wanted)
}

/// Says that the theme just chosen shows everywhere but here, as nothing
/// changes to the eye.
pub fn say_usual(app: &mut App) {
    if app.themes.here().is_some() {
        app.client.app.state.notice = Some(
            tr("This server has its own theme: the one you chose shows everywhere else.")
                .to_owned(),
        );
    }
}

/// "Theme here" in the menu of the server `id`: the usual theme, then each
/// there is. A row's key is the theme and the server, a bar between.
pub fn row(app: &App, id: &str) -> MenuRow {
    let kept = app.layout.server_themes.get(id);
    let own = kept
        .filter(|theme| app.themes.has(theme))
        .map(String::as_str);
    let choice = |theme: &str, name: String| MenuRow {
        check: if own.unwrap_or_default() == theme {
            Check::Current
        } else {
            Check::None
        },
        ..MenuRow::plain(MenuAct::ServerTheme, name).key(format!("{theme}|{id}"))
    };
    let mut submenu = vec![choice("", tr("Same as everywhere").to_owned())];
    submenu.extend(
        palette::BUILT_IN
            .iter()
            .map(|built_in| choice(built_in.id, built_in.name.to_owned())),
    );
    submenu.extend(
        app.themes
            .custom
            .iter()
            .map(|custom| choice(&custom.id, custom.name.clone())),
    );
    if let Some(first) = submenu.get_mut(1) {
        first.separated = true;
    }
    MenuRow {
        submenu,
        ..MenuRow::new(MenuAct::ServerTheme, tr("Theme here"), Icon::Palette)
    }
}

/// A theme of [`row`]'s was chosen.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((theme, server)) = key.split_once('|') else {
        return focus;
    };
    let kept = &mut app.layout.server_themes;
    if theme.is_empty() {
        kept.remove(server);
    } else {
        kept.insert(server.to_owned(), theme.to_owned());
    }
    crate::layout::store(
        app.client.root(),
        "server_themes",
        &app.layout.server_themes,
    );
    Task::batch([focus, app.sync()])
}

/// Themes' Remove, for `server`, or its Reset, for them all: the usual
/// theme comes back as the window syncs.
pub fn remove(cx: &mut Cx<'_>, server: Option<&str>) {
    match server {
        Some(server) => {
            cx.layout.server_themes.remove(server);
        }
        None => {
            crate::settings::backup::copies::before_reset(cx.client.root());
            cx.layout.server_themes.clear();
        }
    }
    cx.keep("server_themes", &cx.layout.server_themes);
    cx.touch();
}

/// Takes the theme `id`, just deleted, from the servers that had it: its
/// id may be another's one day.
pub fn forget(cx: &mut Cx<'_>, id: &str) {
    let kept = &mut cx.layout.server_themes;
    let had = kept.len();
    kept.retain(|_, theme| theme != id);
    if kept.len() < had {
        cx.keep("server_themes", &cx.layout.server_themes);
        cx.touch();
    }
}

/// Over Themes' tiles while the server open shows its own theme: that it
/// does, and Remove.
pub fn note<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.themes.here()?;
    let Navigation::Server(server) = &ctx.state.navigation else {
        return None;
    };
    let words = form::note(
        ctx.look.theme,
        tr("This server has its own theme. The one you choose here shows everywhere else."),
    );
    Some(form::beside(words, remove_button(ctx, server)))
}

fn remove_button<'a>(ctx: Ctx<'a>, server: &str) -> Element<'a, Message> {
    action(
        ctx.look.theme,
        tr("Remove"),
        Kind::Plain,
        Some(appearance_event(ThemeEvent::ServerTheme(Some(
            server.to_owned(),
        )))),
    )
    .small()
    .into()
}

/// Themes' list of the servers with a theme of their own, each with its
/// Remove.
pub fn list<'a>(ctx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    ctx.layout
        .server_themes
        .iter()
        .map(|(id, chosen)| {
            let server = ctx.state.servers.iter().find(|server| &server.id == id);
            let server = server.map_or_else(
                || tr("A server not in this account").to_owned(),
                |server| server.name.clone(),
            );
            let custom = ctx.themes.custom.iter().find(|one| &one.id == chosen);
            let name = palette::find(chosen).map_or_else(
                || custom.map_or_else(String::new, |custom| custom.name.clone()),
                |built_in| built_in.name.to_owned(),
            );
            form::beside(
                iced::widget::column![
                    crate::elide::elide(server).size(16).color(theme.text),
                    text(name).size(14).color(theme.muted),
                ]
                .spacing(2),
                remove_button(ctx, id),
            )
        })
        .collect()
}
