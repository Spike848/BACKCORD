//! Delete all DMs, a part of Bulk Actions' dialog: what it does, the word
//! to type and its button, then how it goes and Stop. See "Delete all DMs"
//! in docs/discord/messages.md.

use backcord_core::application::{WIPE_ELSEWHERE, WipeDms, WipeInput};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{column, row},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    settings::{Event, Page},
};

/// The most chats not reached that are named.
const NAMED: usize = 30;

/// Whether `typed` is the word it asks for.
pub fn confirmed(typed: &str) -> bool {
    typed.trim().to_uppercase() == tr("DELETE")
}

impl<'a> Page<'a> {
    /// `idle` is whether Bulk Actions is on, with nothing else going on.
    pub(super) fn wipe_dms(&self, idle: bool, options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        options.push(form::heading(theme, tr("DELETE ALL DMS")));
        let state = self.cx.state;
        if let Some(wipe) = &state.wipe_dms {
            let WipeDms {
                total,
                done,
                deleted,
                looking,
                ..
            } = wipe;
            let how = if wipe.running() {
                format!("{done} of {total} chats done, {deleted} messages deleted")
            } else {
                format!("Last run: {done} of {total} chats done, {deleted} messages deleted")
            };
            options.push(form::note_in(t(how), theme.text));
            if wipe.running() && *looking > 0 {
                options.push(form::note(
                    theme,
                    t(format!("Looking for closed DMs: {looking} chats to check")),
                ));
            }
            if wipe.kept > 0 {
                let kept = wipe.kept;
                options.push(form::note(
                    theme,
                    t(format!("{kept} messages Discord wouldn't delete")),
                ));
            }
            if !wipe.missed.is_empty() {
                let mut names = wipe.missed[..wipe.missed.len().min(NAMED)].join(", ");
                if wipe.missed.len() > NAMED {
                    names.push('…');
                }
                options.push(form::note(theme, t(format!("Chats not reached: {names}"))));
            }
            if let Some(error) = &wipe.error {
                options.push(form::note(
                    theme,
                    if error == WIPE_ELSEWHERE {
                        tr(WIPE_ELSEWHERE).to_owned()
                    } else {
                        t(format!(
                            "Paused: {error} It goes on when BACKCORD starts again."
                        ))
                    },
                ));
                let ask = |input| Some(Message::Settings(Event::WipeDms(input)));
                options.push(
                    row![
                        action(
                            theme,
                            tr("Go on now"),
                            Kind::Plain,
                            ask(WipeInput::Resume).filter(|_| idle && state.discord_online),
                        ),
                        action(theme, tr("Cancel it"), Kind::Plain, ask(WipeInput::Stop)),
                    ]
                    .spacing(8)
                    .into(),
                );
            }
            if wipe.running() {
                options.push(
                    action(
                        theme,
                        if wipe.stopping {
                            tr("Stopping…")
                        } else {
                            tr("Stop")
                        },
                        Kind::Plain,
                        (!wipe.stopping)
                            .then_some(Message::Settings(Event::WipeDms(WipeInput::Stop))),
                    )
                    .into(),
                );
                return;
            }
        }
        options.push(form::note(
            theme,
            tr("Deletes every message you ever sent in DMs and groups, open or closed, with people you blocked too. It looks for closed DMs by itself; a data package, read below first, also finds those Discord no longer lists. There's no undo."),
        ));
        options.push(form::note(
            theme,
            tr("It goes through many chats at once, as fast as Discord's limits allow, and can still take hours or days. At most 8 DMs are opened every 10 minutes, and meanwhile you may not be able to start new ones. It goes on at the next start if you close BACKCORD. Discord forbids automating an account and may act against yours."),
        ));
        let chats = state.wipe_targets().len();
        let ready = idle && state.discord_online;
        let word = tr("DELETE");
        // One over the other: beside the button the word had no room.
        options.push(
            column![
                iced::widget::text_input(&t(format!("Type {word} to confirm")), &self.s.wipe_word)
                    .on_input(|typed| Message::Settings(Event::WipeWord(typed)))
                    .padding(8)
                    .size(14),
                action(
                    theme,
                    t(format!(
                        "Delete my messages in {chats} chats and closed DMs"
                    )),
                    Kind::Danger,
                    (ready && confirmed(&self.s.wipe_word))
                        .then_some(Message::Settings(Event::WipeDms(WipeInput::Start))),
                ),
            ]
            .spacing(8)
            .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_word_itself_confirms() {
        assert!(super::confirmed("DELETE"));
        assert!(super::confirmed(" delete "));
        assert!(!super::confirmed(""));
        assert!(!super::confirmed("DELET"));
    }
}
