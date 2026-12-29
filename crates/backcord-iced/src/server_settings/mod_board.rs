//! Moderator Board: a server's joins, departures, bans, kicks, timeouts and
//! what AutoMod did, on one page, newest first, with a choice to see only
//! one kind. The core gathers them (`mod_board.rs` there); this shows them,
//! in Audit Log's own words. Nobody is acted on from here: a row of someone
//! who joined or left opens their profile.

use backcord_core::{
    application::{AuditRow, BoardInput, BoardKind, BoardPerson, BoardRow, ModBoardPage},
    clock,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use super::{Event, View, message, people};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    form,
    pictures::Icon,
    widgets::press::ByKeys,
};

/// The widest its choice of kinds is, and the icon before a row.
const CHOICES_WIDTH: f32 = 640.0;
const MARK: u32 = 20;
/// The most lines a row says under its sentence.
const LINES: usize = 8;

fn board(input: BoardInput) -> Message {
    message(Event::Board(input))
}

fn kind_name(kind: BoardKind) -> &'static str {
    tr(match kind {
        BoardKind::Join => "Joins",
        BoardKind::Leave => "Departures",
        BoardKind::Ban => "Bans",
        BoardKind::Kick => "Kicks",
        BoardKind::Timeout => "Timeouts",
        BoardKind::AutoMod => "AutoMod",
    })
}

fn kind_icon(kind: BoardKind) -> Icon {
    match kind {
        BoardKind::Join => Icon::UserPlus,
        BoardKind::Leave => Icon::User,
        BoardKind::Ban => Icon::Ban,
        BoardKind::Kick => Icon::X,
        BoardKind::Timeout => Icon::Clock,
        BoardKind::AutoMod => Icon::Robot,
    }
}

impl<'a> View<'a> {
    pub(super) fn board_page(self, page: &'a ModBoardPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut head = column![
            form::headline(theme, tr("Moderator Board")),
            form::note(
                theme,
                tr("Who joined and left, and what moderators and AutoMod did, newest first. Discord keeps no list of who left: those here left while BACKCORD was open."),
            ),
        ]
        .spacing(form::TIGHT);
        if !page.audits() {
            head = head.push(form::note(
                theme,
                tr("Bans, kicks, timeouts and AutoMod show with the View Audit Log permission."),
            ));
        }
        let kinds: Vec<Option<BoardKind>> = std::iter::once(None)
            .chain(
                BoardKind::ALL
                    .into_iter()
                    .filter(|kind| {
                        page.audits() || matches!(kind, BoardKind::Join | BoardKind::Leave)
                    })
                    .map(Some),
            )
            .collect();
        let names: Vec<&str> = kinds
            .iter()
            .map(|kind| kind.map_or_else(|| tr("All"), kind_name))
            .collect();
        let chosen = kinds.iter().position(|kind| *kind == page.only);
        let choice = controls::choices_within(
            theme,
            &names,
            chosen.unwrap_or_default(),
            CHOICES_WIDTH,
            |at| board(BoardInput::Only(kinds.get(at).copied().flatten())),
        );

        let now = clock::now_ms() / 1000;
        let mut rows = column![].spacing(2).width(Length::Fill);
        let mut none = true;
        for shown in page.rows() {
            none = false;
            rows = rows.push(match shown {
                BoardRow::Person(kind, person) => self.board_person(kind, person, now),
                BoardRow::Logged(kind, entry) => self.board_entry(kind, entry, now),
            });
        }
        if let Some(why) = &page.error {
            rows = rows.push(self.unsent_line(why, board(BoardInput::Retry)));
        } else if page.loading() {
            rows = rows.push(if none {
                form::coming(theme, tr("Loading..."))
            } else {
                form::note(theme, tr("Loading..."))
            });
        } else if page.older() {
            rows = rows.push(
                container(action(
                    theme,
                    tr("Load More"),
                    Kind::Plain,
                    Some(board(BoardInput::More)),
                ))
                .center_x(Length::Fill),
            );
        } else if none {
            rows = rows.push(form::note(theme, tr("Nothing to show yet.")));
        }
        form::page([head.into(), choice, form::rule(theme), rows.into()])
    }

    /// When something happened, as Audit Log says it.
    fn board_time(self, at: u64, now: u64) -> Element<'a, Message> {
        let twelve_hour = self.cx.layout.prefs.twelve_hour_clock;
        text(t(clock::calendar(at, now, twelve_hour)))
            .size(12)
            .color(self.cx.look.theme.muted)
            .into()
    }

    /// Someone who joined or left, whose profile it opens.
    fn board_person(
        self,
        kind: BoardKind,
        person: &'a BoardPerson,
        now: u64,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let name = std::slice::from_ref(&person.name);
        let words = if kind == BoardKind::Leave {
            tf("{} left the server.", name)
        } else {
            tf("{} joined the server.", name)
        };
        button(
            row![
                look.glyph(kind_icon(kind), MARK, theme.secondary),
                column![
                    text(words.clone())
                        .size(14)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    self.board_time(person.at, now),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(8)
        .width(Length::Fill)
        .on_press(people::local(people::Event::Open(person.id.clone())))
        .style(controls::lit_style(None, theme.wash(0.06), 8.0))
        .by_keys(words, theme.text)
    }

    /// An entry of the audit log's, with its lines under it.
    fn board_entry(self, kind: BoardKind, entry: &'a AuditRow, now: u64) -> Element<'a, Message> {
        use super::moderation::audit_sentence;
        let look = self.cx.look;
        let theme = look.theme;
        let mut words = column![audit_sentence(
            self.cx,
            &entry.title,
            14,
            theme.secondary,
            now
        )]
        .spacing(2)
        .width(Length::Fill);
        for line in entry.lines.iter().take(LINES) {
            words = words.push(audit_sentence(self.cx, &line.words, 12, theme.muted, now));
        }
        row![
            look.glyph(kind_icon(kind), MARK, theme.secondary),
            words.push(self.board_time(entry.end, now)),
        ]
        .spacing(12)
        .padding(8)
        .align_y(Alignment::Center)
        .into()
    }
}
