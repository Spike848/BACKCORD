//! Streamer Mode, as Discord's settings have it: BACKCORD's Stream Proof
//! (`stream_proof.rs`) with a switch that turns it on now and what it hides
//! while it's on. Plugins' Stream Proof card has the same options in its
//! dialog, with the place of its button.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    form::{self, switch},
};

impl<'a> Page<'a> {
    pub(in crate::settings) fn streamer_mode_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![
            form::title(theme, tr("Streamer Mode")),
            form::note(
                theme,
                tr(
                    "BACKCORD's Stream Proof: it hides messages and personal information while others see your screen.",
                ),
            ),
        ];
        // Turned off in Plugins, it can't come on: that switch comes first.
        if !self.cx.layout.prefs.stream_proof.unwrap_or(true) {
            parts.push(
                switch(
                    tr("Stream Proof"),
                    false,
                    Some(pref(Pref::StreamProof(true))),
                )
                .description(tr(
                    "Turned off in Plugins. Turn it on to use Streamer Mode.",
                ))
                .view(self.cx.look),
            );
            return form::page(parts);
        }
        parts.push(
            switch(
                tr("Enable Streamer Mode"),
                self.cx.stream_proof,
                Some(Message::StreamProof(crate::stream_proof::Event::Toggle)),
            )
            .description(tr("Turns it on now, as its button does."))
            .view(self.cx.look),
        );
        parts.extend(self.stream_proof_options());
        form::page(parts)
    }

    /// What Stream Proof does while it's on, and when it comes on.
    pub(super) fn stream_proof_options(self) -> Vec<Element<'a, Message>> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let blackout = prefs.stream_proof_blackout.unwrap_or(false);
        let blur = prefs.stream_proof_blur.unwrap_or(true);
        let auto = prefs.stream_proof_auto.unwrap_or(true);
        let programs = prefs.stream_proof_programs.unwrap_or(false);
        let private = prefs.stream_proof_private.unwrap_or(true);
        let quiet = prefs.stream_proof_quiet.unwrap_or(true);
        [
            (
                "Auto Stream Proof",
                "Turns it on when you start streaming, and off when you stop.",
                auto,
                Pref::StreamProofAuto(!auto),
            ),
            (
                "Turn On with OBS or XSplit",
                "Turns it on while OBS or XSplit runs on this computer, and off when it closes.",
                programs,
                Pref::StreamProofPrograms(!programs),
            ),
            (
                "Hide Personal Information",
                "While it's on, your email and phone number can't be revealed, and your sessions, linked accounts and invite links show as dots.",
                private,
                Pref::StreamProofPrivate(!private),
            ),
            (
                "Hold Back Notifications",
                "While it's on, messages don't pop up or play their sound; calls still ring.",
                quiet,
                Pref::StreamProofQuiet(!quiet),
            ),
            (
                "Local Blur",
                "While it's on, messages hide on your own screen until you show one.",
                blur,
                Pref::StreamProofBlur(!blur),
            ),
            (
                "Blackout Stream",
                "While it's on, screen shares and captures show BACKCORD's window black, on Windows.",
                blackout,
                Pref::StreamProofBlackout(!blackout),
            ),
        ]
        .into_iter()
        .map(|(label, description, on, flipped)| {
            switch(tr(label), on, Some(pref(flipped)))
                .description(tr(description))
                .view(look)
        })
        .collect()
    }
}
