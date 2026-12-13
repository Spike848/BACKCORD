//! Game Overlay, as Discord's overlay settings: Enable Overlay (off unless
//! turned on), its keybinds, the voice widget's Avatar Size, Display Names
//! and Display Users, where it sits, how see-through it is, and text chat
//! notifications. What the overlay is and can't do is in `overlay.rs`.

use backcord_core::keybinds;
use iced::{Element, Task};

use crate::overlay::{Corner, Display};
use crate::settings::{Event, Page, Section, Settings};
use crate::{
    app::Message,
    controls::{Kind, action, choices},
    ctx::{Cx, Request},
    form::{self, switch},
};

/// Opacity's choices.
const OPACITIES: [f32; 4] = [0.25, 0.5, 0.8, 1.0];

#[derive(Clone, Debug)]
pub enum OverlayEvent {
    Enabled(bool),
    LargeAvatars(bool),
    /// Display Names and Display Users, by their place in their choices.
    Names(usize),
    Users(usize),
    Corner(usize),
    Opacity(usize),
    Notifications(bool),
    /// Set up its keybinds on the Keybinds page.
    EditKeybinds,
}

fn overlay_message(event: OverlayEvent) -> Message {
    Message::Settings(Event::Overlay(event))
}

const NAMES: [Display; 3] = [Display::Always, Display::OnlyWhileSpeaking, Display::Never];
const USERS: [Display; 2] = [Display::Always, Display::OnlyWhileSpeaking];

impl Settings {
    pub(in crate::settings) fn overlay_event(
        &mut self,
        event: OverlayEvent,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        let prefs = &mut cx.layout.overlay;
        let mut reopen = false;
        match event {
            OverlayEvent::Enabled(on) => {
                prefs.enabled = on;
                reopen = true;
            }
            OverlayEvent::LargeAvatars(large) => prefs.large_avatars = large,
            OverlayEvent::Names(index) => {
                if let Some(&names) = NAMES.get(index) {
                    prefs.names = names;
                }
            }
            OverlayEvent::Users(index) => {
                if let Some(&users) = USERS.get(index) {
                    prefs.users = users;
                }
            }
            OverlayEvent::Corner(index) => {
                if let Some(&corner) = Corner::ALL.get(index) {
                    prefs.corner = corner;
                    reopen = true;
                }
            }
            OverlayEvent::Opacity(index) => {
                if let Some(&opacity) = OPACITIES.get(index) {
                    prefs.opacity = opacity;
                }
            }
            OverlayEvent::Notifications(on) => prefs.notifications = on,
            OverlayEvent::EditKeybinds => {
                let bindings = &mut cx.layout.keybinds;
                for action in [
                    keybinds::Action::ToggleOverlay,
                    keybinds::Action::ToggleOverlayLock,
                ] {
                    if !bindings.iter().any(|binding| binding.action == action) {
                        let id = bindings.iter().map(|binding| binding.id).max().unwrap_or(0) + 1;
                        bindings.push(keybinds::Binding {
                            id,
                            action,
                            keys: None,
                            disabled: false,
                        });
                    }
                }
                cx.keep("keybinds", &cx.layout.keybinds);
                cx.request(Request::Changed(crate::ctx::Pref::Keybinds));
                return self.show(Section::Keybinds, cx);
            }
        }
        cx.keep("overlay", &cx.layout.overlay);
        if reopen {
            cx.request(Request::Overlay);
        }
        Task::none()
    }
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn overlay_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let prefs = &self.cx.layout.overlay;
        let keys = |wanted: keybinds::Action| {
            self.cx
                .layout
                .keybinds
                .iter()
                .find(|binding| binding.action == wanted && !binding.disabled)
                .and_then(|binding| binding.keys.as_ref())
                .map(|keys| crate::settings::keybinds::shown_keys(&keys.name()))
                .unwrap_or_else(|| tr("No keybind set").to_owned())
        };
        let mut parts = vec![
            form::title(theme, tr("Game Overlay")),
            switch(
                tr("Enable Overlay"),
                prefs.enabled,
                Some(overlay_message(OverlayEvent::Enabled(!prefs.enabled))),
            )
            .description(tr("Shows who's in your call and who's speaking, and your notifications, over your games while you're in a call. It's a window over the others, so it shows over games in windowed or borderless mode, not in exclusive full screen; the pointer goes through it until you unlock it."))
            .view(self.cx.look),
        ];
        // As Discord says when a game in exclusive full screen hides its
        // overlay, which is a window too.
        if crate::desktop::desktop().overlay_hidden_by_full_screen() {
            parts.push(
                form::error(
                    theme,
                    tr("You must run this game in borderless windowed mode to use the Overlay."),
                )
                .into(),
            );
        }
        if !prefs.enabled {
            return form::page(parts);
        }
        let names = NAMES
            .iter()
            .position(|&shown| shown == prefs.names)
            .unwrap_or(0);
        let users = USERS
            .iter()
            .position(|&shown| shown == prefs.users)
            .unwrap_or(0);
        let corner = Corner::ALL
            .iter()
            .position(|&corner| corner == prefs.corner)
            .unwrap_or(0);
        let opacity = OPACITIES
            .iter()
            .position(|&opacity| (opacity - prefs.opacity).abs() < 0.01)
            .unwrap_or(2);
        parts.extend([
            form::group([
                form::heading(theme, tr("Keybinds")),
                form::note(
                    theme,
                    format!(
                        "{}: {}\n{}: {}",
                        tr("Toggle Overlay"),
                        keys(keybinds::Action::ToggleOverlay),
                        tr("Toggle Overlay Lock"),
                        keys(keybinds::Action::ToggleOverlayLock),
                    ),
                ),
                action(
                    theme,
                    tr("Edit keybind"),
                    Kind::Plain,
                    Some(overlay_message(OverlayEvent::EditKeybinds)),
                )
                .into(),
            ]),
            form::group([
                form::heading(theme, tr("Voice Widget")),
                form::heading(theme, tr("Avatar Size")),
                choices(
                    theme,
                    &[tr("Large"), tr("Small")],
                    usize::from(!prefs.large_avatars),
                    |index| overlay_message(OverlayEvent::LargeAvatars(index == 0)),
                ),
                form::heading(theme, tr("Display Names")),
                choices(
                    theme,
                    &NAMES.map(|shown| tr(shown.label())),
                    names,
                    |index| overlay_message(OverlayEvent::Names(index)),
                ),
                form::heading(theme, tr("Display Users")),
                choices(
                    theme,
                    &USERS.map(|shown| tr(shown.label())),
                    users,
                    |index| overlay_message(OverlayEvent::Users(index)),
                ),
            ]),
            form::group([
                form::heading(theme, tr("Position")),
                choices(
                    theme,
                    &Corner::ALL.map(|corner| tr(corner.label())),
                    corner,
                    |index| overlay_message(OverlayEvent::Corner(index)),
                ),
                form::heading(theme, tr("Opacity")),
                choices(theme, &["25%", "50%", "80%", "100%"], opacity, |index| {
                    overlay_message(OverlayEvent::Opacity(index))
                }),
            ]),
            switch(
                tr("Show text chat notifications"),
                prefs.notifications,
                Some(overlay_message(OverlayEvent::Notifications(
                    !prefs.notifications,
                ))),
            )
            .view(self.cx.look),
        ]);
        form::page(parts)
    }
}
