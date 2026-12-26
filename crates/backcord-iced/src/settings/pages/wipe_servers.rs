//! Delete my messages in servers, a part of Bulk Actions' dialog: the
//! servers and which messages, the count, the word to type and its button,
//! then how it goes and Stop. See "Delete my messages in servers" in
//! docs/discord/messages.md.

use backcord_core::application::{
    MissedWhy, ServerMiss, ServerWipeInput, ServersRun, WIPE_ELSEWHERE,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::wipe_dms::confirmed;
use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    settings::{Event, Page},
    widgets::{
        press::{Role, press},
        scroll_view,
    },
};

/// The most places not reached that are listed.
const NAMED: usize = 30;
/// How tall the list of servers grows before it scrolls.
const LIST: f32 = 260.0;
/// With more servers than this, a field finds them by name.
const MANY: usize = 10;

fn ask(input: ServerWipeInput) -> Message {
    Message::Settings(Event::WipeServers(input))
}

fn field<'a>(
    hint: &str,
    typed: &str,
    on: bool,
    input: fn(String) -> ServerWipeInput,
) -> Element<'a, Message> {
    let field = iced::widget::text_input(hint, typed).padding(8).size(14);
    if on {
        field.on_input(move |typed| ask(input(typed))).into()
    } else {
        field.into()
    }
}

/// What to say of a place not reached, or not whole.
fn missed(miss: &ServerMiss) -> String {
    let server = miss.server.clone();
    match miss.why {
        MissedWhy::Refused => tf("{}: Discord said no", &[server]),
        MissedWhy::Failing => tf("{}: Discord kept failing", &[server]),
        MissedWhy::Incomplete => tf("{}: Discord's search may miss some", &[server]),
        MissedWhy::Indexing => tf("{}: Discord's search isn't ready", &[server]),
        MissedWhy::Busy => tf("{}: another deletion is going on there", &[server]),
        MissedWhy::Messages => {
            let channels: Vec<String> = miss
                .channels
                .iter()
                .take(NAMED)
                .map(|channel| format!("#{channel}"))
                .collect();
            tf(
                "{}: {} messages Discord wouldn't delete, in {}",
                &[server, miss.messages.to_string(), channels.join(", ")],
            )
        }
    }
}

impl<'a> Page<'a> {
    /// `idle` is whether Bulk Actions is on, with nothing else going on.
    pub(super) fn wipe_servers(&self, idle: bool, options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        options.push(form::heading(theme, tr("DELETE MY MESSAGES IN SERVERS")));
        if let Some(run) = &self.cx.state.wipe_servers.run {
            self.servers_run(run, idle, options);
        }
        if !self.cx.state.wipe_servers.busy() {
            self.servers_form(idle, options);
        }
    }

    fn not_reached(&self, places: &[ServerMiss], options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        for miss in places.iter().take(NAMED) {
            options.push(form::note(theme, missed(miss)));
        }
        if places.len() > NAMED {
            options.push(form::note(theme, "…"));
        }
    }

    /// How the run goes, or went.
    fn servers_run(&self, run: &ServersRun, idle: bool, options: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let counts = [
            run.done.to_string(),
            run.total.to_string(),
            run.deleted.to_string(),
        ];
        options.push(form::note_in(
            if run.running() {
                tf("{} of {} servers done, {} messages deleted", &counts)
            } else {
                tf(
                    "Last run: {} of {} servers done, {} messages deleted",
                    &counts,
                )
            },
            theme.text,
        ));
        self.not_reached(&run.missed, options);
        if let Some(error) = &run.error {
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
            options.push(
                row![
                    action(
                        theme,
                        tr("Go on now"),
                        Kind::Plain,
                        (idle && self.cx.state.discord_online)
                            .then(|| ask(ServerWipeInput::Resume)),
                    ),
                    action(
                        theme,
                        tr("Cancel it"),
                        Kind::Plain,
                        Some(ask(ServerWipeInput::Stop)),
                    ),
                ]
                .spacing(8)
                .into(),
            );
        }
        if run.running() {
            options.push(
                action(
                    theme,
                    if run.stopping {
                        tr("Stopping…")
                    } else {
                        tr("Stop")
                    },
                    Kind::Plain,
                    (!run.stopping).then(|| ask(ServerWipeInput::Stop)),
                )
                .into(),
            );
        }
    }

    /// What to delete, its count, and the word that starts it.
    fn servers_form(&self, idle: bool, options: &mut Vec<Element<'a, Message>>) {
        let look = self.cx.look;
        let theme = look.theme;
        let state = self.cx.state;
        let wipe = &state.wipe_servers;
        options.push(form::note(
            theme,
            tr("Deletes what you wrote in the servers you tick, and nobody else's messages. Count them first. There's no undo."),
        ));
        options.push(form::note(
            theme,
            tr("Discord's search finds them and can miss some. It can take hours, and goes on at the next start if you close BACKCORD. Discord forbids automating an account and may act against yours."),
        ));

        let servers = state.servers_to_wipe().count();
        let all = servers > 0 && wipe.picked.len() >= servers;
        let wanted = if servers > MANY {
            options.push(
                iced::widget::text_input(tr("Find a server by name"), &self.s.servers_find)
                    .on_input(|typed| Message::Settings(Event::ServersFind(typed)))
                    .padding(8)
                    .size(14)
                    .into(),
            );
            self.s.servers_find.trim().to_lowercase()
        } else {
            String::new()
        };
        // It would tick servers the search hides.
        if wanted.is_empty() {
            options.push(
                action(
                    theme,
                    if all {
                        tr("Unselect All")
                    } else {
                        tr("Select All")
                    },
                    Kind::Plain,
                    (idle && servers > 0).then(|| ask(ServerWipeInput::All(!all))),
                )
                .into(),
            );
        }
        let mut rows = column![].spacing(8);
        for server in state
            .servers_to_wipe()
            .filter(|server| server.name.to_lowercase().contains(&wanted))
        {
            let ticked = wipe.picked.contains(&server.id);
            let pick = idle.then(|| ask(ServerWipeInput::Pick(server.id.clone())));
            rows = rows.push(
                press(
                    server.name.as_str(),
                    Role::Switch(ticked),
                    theme.text,
                    pick.clone(),
                )
                .round(4.0, -1.0)
                .wrap(
                    button(
                        row![
                            look.checkbox(ticked, false),
                            text(server.name.as_str())
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding(0)
                    .width(Length::Fill)
                    .on_press_maybe(pick)
                    .style(|_, _| iced::widget::button::Style::default()),
                ),
            );
        }
        options.push(container(scroll_view(rows)).max_height(LIST).into());
        options.push(form::note(
            theme,
            tf("Servers ticked: {}", &[wipe.picked.len().to_string()]),
        ));

        options.push(
            row![
                field(
                    tr("From day: 2026-12-31"),
                    &wipe.from,
                    idle,
                    ServerWipeInput::From
                ),
                field(
                    tr("To day: 2026-12-31"),
                    &wipe.to,
                    idle,
                    ServerWipeInput::To
                ),
            ]
            .spacing(8)
            .into(),
        );
        let problem = wipe.problem();
        if let Some(problem) = problem {
            options.push(form::note_in(tr(problem), theme.text));
        }
        options.push(field(
            tr("With all these words"),
            &wipe.words,
            idle,
            ServerWipeInput::Words,
        ));
        options.push(
            form::switch(
                tr("Only messages with files"),
                wipe.files,
                idle.then(|| ask(ServerWipeInput::Files(!wipe.files))),
            )
            .view(look),
        );
        options.push(
            form::switch(
                tr("Only messages with links"),
                wipe.links,
                idle.then(|| ask(ServerWipeInput::Links(!wipe.links))),
            )
            .description(tr("With both on, a file or a link is enough."))
            .view(look),
        );
        options.push(
            form::switch(
                tr("Pinned messages too"),
                wipe.pinned_too,
                idle.then(|| ask(ServerWipeInput::PinnedToo(!wipe.pinned_too))),
            )
            .view(look),
        );

        if wipe.counting() {
            let done = wipe.count.as_ref().map_or(0, |count| count.done);
            options.push(form::note_in(
                tf(
                    "Counting: {} of {} servers",
                    &[done.to_string(), wipe.to_count().to_string()],
                ),
                theme.text,
            ));
            options.push(
                action(
                    theme,
                    tr("Stop"),
                    Kind::Plain,
                    Some(ask(ServerWipeInput::Stop)),
                )
                .into(),
            );
            return;
        }
        let may_count =
            idle && state.discord_online && problem.is_none() && !wipe.picked.is_empty();
        options.push(
            action(
                theme,
                tr("Count my messages"),
                Kind::Plain,
                may_count.then(|| ask(ServerWipeInput::Count)),
            )
            .into(),
        );
        let Some(count) = &wipe.count else {
            return;
        };
        self.not_reached(&count.missed, options);
        if !count.missed.is_empty() {
            options.push(form::note(theme, tr("Those servers are left out.")));
        }
        if let Some(error) = &count.error {
            options.push(form::note_in(
                t(format!("Couldn't count them: {error}")),
                theme.text,
            ));
            return;
        }
        options.push(form::note_in(
            tf("About {} messages to delete", &[count.messages.to_string()]),
            theme.text,
        ));
        if count.incomplete {
            options.push(form::note(
                theme,
                tr("There may be more: Discord's search isn't ready everywhere."),
            ));
        }
        if !wipe.ready() {
            return;
        }
        let word = tr("DELETE");
        // One over the other, as Delete all DMs': beside the button the word
        // had no room.
        options.push(
            column![
                iced::widget::text_input(
                    &t(format!("Type {word} to confirm")),
                    &self.s.servers_word
                )
                .on_input(|typed| Message::Settings(Event::ServersWord(typed)))
                .padding(8)
                .size(14),
                action(
                    theme,
                    tr("Delete these messages"),
                    Kind::Danger,
                    (idle && state.discord_online && confirmed(&self.s.servers_word))
                        .then(|| ask(ServerWipeInput::Start)),
                ),
            ]
            .spacing(8)
            .into(),
        );
    }
}
