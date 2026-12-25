//! Plugins' part of Safe Mode and the culprit finder (`sysplus_safe.rs`),
//! and Keep Awake in Calls' settings (`sysplus_awake.rs`).

use iced::Element;

use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::{Kind, action},
    form::{self, switch},
    sysplus_safe::Event,
};

/// Keep Awake in Calls' card and dialog text.
pub(super) const KEEP_AWAKE_ABOUT: &str = "Keeps the computer from going to sleep, and the display from turning off, while you're in a voice call or watching or sending a stream. It lets go as the call ends.";

/// What Plugins says of Safe Mode and the culprit finder.
const SAFE_ABOUT: &str = "Safe Mode starts BACKCORD with every plugin and custom theme off, your settings left as they are; it starts by itself after three starts that didn't last. Find the culprit turns half of your plugins off at a time and asks whether the problem is still there, until one is left.";

impl<'a> Page<'a> {
    /// Restart in Safe Mode and Find the culprit, with what they do.
    pub(super) fn sysplus_safe_row(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let state = self.cx.sysplus;
        let send = |event| Some(Message::SysplusSafe(event));
        let safe = if state.safe {
            action(
                theme,
                tr(crate::sysplus_safe::exit_label(self.cx.state)),
                Kind::Primary,
                send(Event::ExitSafe),
            )
        } else {
            action(
                theme,
                tr(crate::updates::restart_label(
                    self.cx.state,
                    "Restart in Safe Mode",
                    "Leave the call and restart in Safe Mode",
                )),
                Kind::Plain,
                send(Event::RestartSafe),
            )
        };
        let find = action(
            theme,
            tr(crate::sysplus_safe::find_label(self.cx.state, state.safe)),
            Kind::Plain,
            // One search at a time: the banner has its buttons.
            state
                .culprit
                .is_none()
                .then(|| Message::SysplusSafe(Event::FindCulprit)),
        );
        let mut parts = vec![
            form::note(theme, tr(SAFE_ABOUT)),
            form::buttons([safe.into(), find.into()]),
        ];
        if state.safe {
            parts.push(form::note(
                theme,
                tr(
                    "Safe Mode turned your plugins off for this run only: they're on again at the next usual start, whatever their switches say now.",
                ),
            ));
        }
        if let Some(note) = state.note {
            parts.push(form::note(theme, tr(note)));
        }
        parts
    }

    /// Keep Awake in Calls' settings.
    pub(super) fn sysplus_awake_extra(
        self,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let display = self.cx.layout.prefs.sysplus_awake_display.unwrap_or(true);
        (
            tr("Keep Awake in Calls"),
            tr(KEEP_AWAKE_ABOUT),
            vec![
                switch(
                    tr("Also keep the display on"),
                    display,
                    Some(pref(Pref::SysplusAwakeDisplay(!display))),
                )
                .view(self.cx.look),
                form::note(
                    theme,
                    tr("Off, only the system is kept awake: the display may still turn off."),
                ),
            ],
        )
    }
}
