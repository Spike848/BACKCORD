//! The timeline's selection, as the app keeps it: by message rather than
//! by place, so it stays put as messages come and go, and what Ctrl+C
//! copies of it. A profile's bio selects the same way, as one more lane
//! of text, so one thing is selected at a time. The pieces that draw it and report presses and drags are
//! the kit's ([`crate::piece`]).

use std::{cell::Cell, ops::Range, sync::Arc};

use backcord_core::chat::ChatMessage;

use crate::piece::{Mark, Part, PartNo, Select, copied};
use crate::{
    markdown::{Body, FIRST_PART},
    timeline::RowLook,
};

// ---------------------------------------------------------------------------
// The timeline's selection, as the app keeps it

/// Which text a selection is in: the channel's timeline, the thread's
/// beside it, or a profile's bio, by the row its pieces are in
/// ([`crate::profile::body::bio_row`]).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lane {
    Channel,
    Aside,
    Bio(usize),
}

impl Lane {
    fn of(row: usize) -> Self {
        if crate::profile::body::is_bio_row(row) {
            Lane::Bio(row)
        } else if row >= crate::timeline::ASIDE {
            Lane::Aside
        } else {
            Lane::Channel
        }
    }
}

/// A place in the timeline's text by message rather than by its place, so
/// it stays put as messages come and go around it; in a bio, by its row,
/// its item the profile's person.
#[derive(Clone, Debug, PartialEq)]
pub struct Sel {
    lane: Lane,
    item: String,
    part: PartNo,
    line: usize,
    index: usize,
    found: Found,
}

/// Where among the messages a [`Sel`]'s was last found, looked at first:
/// each piece of text drawn asks where both ends are. It says nothing of
/// the place itself, so any two are the same.
#[derive(Clone, Debug, Default)]
struct Found(Cell<usize>);

impl PartialEq for Found {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Sel {
    /// Where its message is in `messages` now.
    fn place(&self, messages: &[Arc<ChatMessage>]) -> Option<usize> {
        let holds = |message: &Arc<ChatMessage>| message.item == self.item;
        let last = self.found.0.get();
        if !self.item.is_empty() && messages.get(last).is_some_and(holds) {
            return Some(last);
        }
        let at = messages.iter().position(holds)?;
        self.found.0.set(at);
        Some(at)
    }
}

/// A piece's report: a press starts a selection, a drag moves its end.
pub fn select(app: &mut crate::app::App, select: Select) {
    let (Select::Start(mark, item) | Select::To(mark, item)) = &select;
    // A selection stays in the timeline, or the bio, it started in.
    let lane = Lane::of(mark.row);
    if let (Select::To(..), Some((from, _))) = (&select, &app.timeline.selection)
        && from.lane != lane
    {
        return;
    }
    // By its item: the row may have moved since the view was built.
    if !matches!(lane, Lane::Bio(_)) && crate::timeline::row_of(app, item).is_none() {
        return;
    }
    let at = Sel {
        lane,
        item: item.to_string(),
        part: mark.part,
        line: mark.line,
        index: mark.index,
        found: Found::default(),
    };
    match select {
        Select::Start(..) => {
            app.timeline.selection = Some((at.clone(), at));
            app.timeline.selecting = true;
        }
        Select::To(..) => {
            if app.timeline.selecting
                && let Some((_, to)) = &mut app.timeline.selection
            {
                *to = at;
            }
        }
    }
}

/// The button let go: a press that selected nothing selects nothing.
pub fn select_end(app: &mut crate::app::App) {
    app.timeline.selecting = false;
    if app
        .timeline
        .selection
        .as_ref()
        .is_some_and(|(from, to)| from == to)
    {
        app.timeline.selection = None;
    }
}

/// What Ctrl+C copies of the selection: the timeline's, or a bio's.
pub fn copied_selection(app: &crate::app::App) -> Option<String> {
    crate::timeline::lanes(app)
        .copied(|message| unseen(app, message))
        .or_else(|| copied_bio(app))
}

/// Whether the timeline shows a line in place of the whole `message`: a
/// blocked person's, or one Stream Proof, Content Warning or Mass Mention
/// Shield covers, not shown yet. A selection that runs over one copies
/// nothing of it.
pub(crate) fn unseen(app: &crate::app::App, message: &ChatMessage) -> bool {
    use crate::message::{blocked_key, cover_key};
    let shown = |key: String| app.timeline.revealed.contains(&key);
    let item = &message.item;
    if message.blocked && !shown(blocked_key(item)) {
        return true;
    }
    if message.notice.is_some() {
        return false;
    }
    app.stream_hidden() && !shown(crate::stream_proof::reveal_key(item))
        || !message.own
            && backcord_core::extras::content_warned(&message.body)
            && !shown(cover_key(item, "cw"))
        || crate::mention_shield::covers(&app.layout.prefs, message)
            && !shown(cover_key(item, "shield"))
}

/// What's selected of a bio, as text: none when the selection is the
/// timeline's.
pub fn copied_bio(app: &crate::app::App) -> Option<String> {
    let (sel, _) = app.timeline.selection.as_ref()?;
    let Lane::Bio(row) = sel.lane else {
        return None;
    };
    let bio = crate::profile::body::bio_at(&app.profiles, row, &sel.item)?;
    let (from, to) = crate::timeline::lanes(app).marks()?;
    let out = copied_body(bio, from, to, row, FIRST_PART);
    (!out.is_empty()).then_some(out)
}

/// The text of the bio selected in `row`, when it's `user`'s: none when
/// nothing of it is.
pub fn bio_selection(app: &crate::app::App, row: usize, user: &str) -> Option<String> {
    let (sel, _) = app.timeline.selection.as_ref()?;
    (sel.lane == Lane::Bio(row) && sel.item == user)
        .then(|| copied_bio(app))
        .flatten()
}

/// A bio's selection goes with the profile it's in, or when the profile
/// there is someone else's: what it showed isn't there to copy.
pub fn forget_gone_bio(app: &mut crate::app::App) {
    if let Some((sel, _)) = &app.timeline.selection
        && let Lane::Bio(row) = sel.lane
        && crate::profile::body::bio_at(&app.profiles, row, &sel.item).is_none()
    {
        app.timeline.selection = None;
        app.timeline.selecting = false;
    }
}

/// A whole body, its custom emoji by name, as a selection over all of it
/// in `row` copies it: a bio's Copy Text.
pub fn copied_whole(body: &Body, row: usize) -> String {
    let at = |part, end| Mark {
        row,
        part,
        line: end,
        index: end,
    };
    copied_body(body, at(0, 0), at(PartNo::MAX, usize::MAX), row, FIRST_PART)
}

impl crate::timeline::Lanes<'_> {
    /// The selection's two ends in timeline order, by the messages' places
    /// now.
    pub fn marks(self) -> Option<(Mark, Mark)> {
        let (a, b) = self.timeline.selection.as_ref()?;
        let place = |sel: &Sel| {
            let row = match sel.lane {
                Lane::Aside => crate::timeline::ASIDE + sel.place(&self.aside?.messages)?,
                Lane::Channel => sel.place(&self.timeline.messages)?,
                Lane::Bio(row) => row,
            };
            Some(Mark {
                row,
                part: sel.part,
                line: sel.line,
                index: sel.index,
            })
        };
        let (a, b) = (place(a)?, place(b)?);
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// The messages the selection runs through, in the timeline's order:
    /// none unless it runs through more than one.
    pub fn selected_items(self) -> Vec<String> {
        let Some((from, to)) = self.marks() else {
            return Vec::new();
        };
        if from.row == to.row {
            return Vec::new();
        }
        (from.row..=to.row)
            .filter_map(|row| self.row_message(row))
            .map(|message| message.item.clone())
            .collect()
    }

    /// The part of the selection in a message's piece.
    pub fn selected(self, row: usize, part: PartNo) -> Part {
        self.marks()
            .map_or(Part::None, |(from, to)| Part::of(from, to, row, part))
    }

    /// The timeline's selection as text: each message's author and time on
    /// a line, then its text, as far as the selection reaches, and
    /// `[Picture]` on a line for each picture it runs through; nothing of
    /// those `unseen`.
    pub fn copied(self, unseen: impl Fn(&ChatMessage) -> bool) -> Option<String> {
        let (from, to) = self.marks()?;
        let mut out = String::new();
        for row in from.row..=to.row {
            let (Some(message), Some(look)) = (self.row_message(row), self.row_look(row)) else {
                continue;
            };
            if unseen(message) {
                continue;
            }
            let line = copied_message(message, look, from, to, row);
            if !line.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&line);
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

/// What of one message the selection from `from` to `to` copies: its
/// author and time, then each part of its text, then its pictures when
/// the selection goes on into a later message.
fn copied_message(
    message: &ChatMessage,
    look: &RowLook,
    from: Mark,
    to: Mark,
    row: usize,
) -> String {
    let mut line = String::new();
    let parts = PartNo::try_from(look.body.parts.len()).unwrap_or(PartNo::MAX - FIRST_PART);
    for part in 0..FIRST_PART + parts {
        let shown = Part::of(from, to, row, part);
        if shown == Part::None {
            continue;
        }
        let (text, names): (String, Vec<(Range<usize>, &str)>) = match part {
            0 => (message.author.clone(), Vec::new()),
            // The time as drawn ("Yesterday at 9:41 PM"), which the
            // selection's byte range is in.
            1 if !look.time.is_empty() => (look.time.to_string(), Vec::new()),
            1 => (message.time.clone(), Vec::new()),
            _ => {
                let part = &look.body.parts[usize::from(part - FIRST_PART)];
                (part.plain(), part.stand_ins())
            }
        };
        let piece = copied_names(&text, &names, shown);
        if piece.is_empty() {
            continue;
        }
        if !line.is_empty() {
            line.push(if part >= FIRST_PART { '\n' } else { ' ' });
        }
        line.push_str(&piece);
    }
    // A selection running on past the message runs through the pictures
    // under its text.
    if to.row > row {
        let pictures = message.attachments.iter().filter(|attachment| {
            attachment.placement == backcord_core::chat::Placement::Message
                && crate::media::pictured(attachment)
        });
        for _ in pictures {
            if !line.is_empty() {
                line.push('\n');
            }
            line.push_str("[Picture]");
        }
    }
    line
}

/// What of a body's parts the selection from `from` to `to` copies, its
/// parts in `row` from `first`, each on its line.
fn copied_body(body: &Body, from: Mark, to: Mark, row: usize, first: PartNo) -> String {
    let mut out = String::new();
    for (index, part) in body.parts.iter().enumerate() {
        let number = first.saturating_add(PartNo::try_from(index).unwrap_or(PartNo::MAX));
        let shown = Part::of(from, to, row, number);
        if shown == Part::None {
            continue;
        }
        let piece = copied_names(&part.plain(), &part.stand_ins(), shown);
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&piece);
    }
    out
}

/// The part `shown` of a piece's `text` with each of `names` in the place
/// it stands for ([`crate::markdown::Part::stand_ins`]), in order: whole,
/// however little of that is selected, so a covered spoiler's words never
/// come without its `||`.
fn copied_names(text: &str, names: &[(Range<usize>, &str)], shown: Part) -> String {
    // Where a line's byte is in the text.
    let offset = |(line, index): (usize, usize)| {
        let mut lines = text.split('\n');
        let above: usize = lines.by_ref().take(line).map(|line| line.len() + 1).sum();
        let within = index.min(lines.next().map_or(0, str::len));
        text.floor_char_boundary(above + within)
    };
    let (start, end) = match shown {
        Part::Range(from, to) if !names.is_empty() => (offset(from), offset(to)),
        Part::All if !names.is_empty() => (0, text.len()),
        _ => return copied(text, shown),
    };
    let mut out = String::new();
    let mut at = start;
    let first = names.partition_point(|(place, _)| place.end <= start);
    for (place, name) in &names[first..] {
        if place.start >= end {
            break;
        }
        if at < place.start {
            out.push_str(&text[at..place.start]);
        }
        out.push_str(name);
        at = place.end;
    }
    if at < end {
        out.push_str(&text[at..end]);
    }
    out
}

/// Reply with Quote, in Plugins: what's selected of the message `item`'s
/// text, when the selection is all in that one message.
pub fn selected_in(app: &crate::app::App, item: &str) -> Option<String> {
    let (sel, _) = app.timeline.selection.as_ref()?;
    if matches!(sel.lane, Lane::Bio(_)) {
        return None;
    }
    let lanes = crate::timeline::lanes(app);
    let (from, to) = lanes.marks()?;
    if from.row != to.row || *lanes.row_message(from.row)?.item != *item {
        return None;
    }
    let look = lanes.row_look(from.row)?;
    let out = copied_body(&look.body, from, to, from.row, FIRST_PART);
    (!out.trim().is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use backcord_core::chat::ChatMessage;

    use super::{Found, Lane, Mark, Part, PartNo, Sel, copied_message, copied_names};
    use crate::timeline::{RowLook, body_of};

    /// An end is where its message is, as messages come before it, go and
    /// come back, wherever it was last found.
    #[test]
    fn an_ends_place_follows_its_message() {
        let sel = |item: &str| Sel {
            lane: Lane::Channel,
            item: item.into(),
            part: 0,
            line: 0,
            index: 0,
            found: Found::default(),
        };
        let end = sel("d");
        for items in [
            &["a", "b", "c", "d", "e"][..],
            &["a", "b", "c", "d", "e"],
            &["y", "z", "a", "b", "c", "d", "e"],
            &["c", "d"],
            &["a", "b"],
            &[],
            &["d"],
        ] {
            let messages: Vec<Arc<ChatMessage>> = items
                .iter()
                .map(|item| {
                    Arc::new(ChatMessage {
                        item: (*item).into(),
                        ..Default::default()
                    })
                })
                .collect();
            let there = items.iter().position(|item| *item == "d");
            assert_eq!(end.place(&messages), there, "{items:?}");
        }
        // A press that selected nothing has two ends alike, wherever each
        // was last found.
        assert_eq!(end, sel("d"));
        end.found.0.set(7);
        assert_eq!(end, sel("d"));
        assert_ne!(end, sel("e"));
    }

    /// An emoji's mark is a space people type too: one before the emoji
    /// took its name.
    #[test]
    fn a_typed_wide_space_copies_as_itself_beside_an_emoji() {
        let text = "a\u{2003}b\n\u{2003}\u{2003}c";
        let names = [(6..9, ":one:")];
        assert_eq!(
            copied_names(text, &names, Part::All),
            "a\u{2003}b\n:one:\u{2003}c"
        );
        let from = |line, index| Part::Range((line, index), (1, usize::MAX));
        assert_eq!(copied_names(text, &names, from(0, 4)), "b\n:one:\u{2003}c");
        assert_eq!(copied_names(text, &names, from(1, 0)), ":one:\u{2003}c");
        assert_eq!(copied_names(text, &names, from(1, 3)), "\u{2003}c");
    }

    /// It copied the words alone, a square for each emoji, and nothing said
    /// they were a spoiler's.
    #[test]
    fn a_covered_spoiler_copies_as_written() {
        let typed = "a ||won 🎉 **1st**|| b ||x||";
        let copy = |typed: &str, shown: Part, revealed: &dyn Fn(usize) -> bool| {
            let body = crate::markdown::parse(typed, &[], 0, "m", revealed);
            let part = &body.parts[0];
            copied_names(&part.plain(), &part.stand_ins(), shown)
        };
        let covered = |_: usize| false;
        assert_eq!(copy(typed, Part::All, &covered), typed);
        // The text drawn is "a won ■ 1st b x": any of a spoiler takes all.
        for (from, to, copied) in [
            (0, 3, "a ||won 🎉 **1st**||"),
            (3, 5, "||won 🎉 **1st**||"),
            (11, 15, "||won 🎉 **1st**|| b"),
            (13, 16, " b "),
            (14, usize::MAX, "b ||x||"),
        ] {
            let shown = Part::Range((0, from), (0, to));
            assert_eq!(copy(typed, shown, &covered), copied, "{from} to {to}");
        }
        // One that shows copies as it shows.
        let first = |index: usize| index == 0;
        assert_eq!(copy(typed, Part::All, &first), "a won 🎉 1st b ||x||");
        // From its second line.
        let second = Part::Range((1, 0), (1, usize::MAX));
        let lines = "||one\ntwo|| three ||four||";
        assert_eq!(copy(lines, second, &covered), lines);
    }

    #[test]
    fn a_message_of_hundreds_of_parts_copies_whole() {
        // Alternating quoted and plain lines, each a part of its own.
        let body: Vec<String> = (0..600)
            .map(|line| {
                if line % 2 == 0 {
                    format!("> quoted {line}")
                } else {
                    format!("plain {line}")
                }
            })
            .collect();
        let message = ChatMessage {
            author: "Sam".into(),
            body: body.join("\n"),
            formatted: true,
            ..Default::default()
        };
        let look = RowLook {
            item: Arc::from(""),
            first: true,
            day: None,
            unread_start: false,
            highlighted: false,
            last: true,
            body: Arc::new(body_of(&message, 0, 0, 0, |_| false)),
            date: None,
            time: Arc::default(),
            author: None,
        };
        assert!(look.body.parts.len() > 300, "{}", look.body.parts.len());
        let start = Mark {
            row: 0,
            part: 0,
            line: 0,
            index: 0,
        };
        let end = Mark {
            row: 0,
            part: PartNo::MAX,
            line: usize::MAX,
            index: usize::MAX,
        };
        let copied = copied_message(&message, &look, start, end, 0);
        assert!(copied.contains("plain 599"), "{} bytes", copied.len());
    }

    #[test]
    fn a_selection_copies_the_pictures_it_runs_through() {
        let message = ChatMessage {
            author: "Sam".into(),
            time: "19:20".into(),
            body: "Look at this.".into(),
            attachments: vec![backcord_core::chat::Attachment {
                name: "cat.png".into(),
                size: None,
                image: true,
                dimensions: Some((400, 300)),
                preview: None,
                preview_failed: false,
                placeholder: None,
                shown_size: None,
                placement: backcord_core::chat::Placement::Message,
                gif: None,
                spoiler: false,
                video: false,
                url: None,
                description: None,
                ..Default::default()
            }],
            ..Default::default()
        };
        let look = RowLook {
            item: Arc::from(""),
            first: true,
            day: None,
            unread_start: false,
            highlighted: false,
            last: true,
            body: Arc::new(body_of(&message, 0, 0, 0, |_| false)),
            date: None,
            time: Arc::default(),
            author: None,
        };
        let mark = |row, part| Mark {
            row,
            part,
            line: if part == 0 { 0 } else { usize::MAX },
            index: if part == 0 { 0 } else { usize::MAX },
        };
        // From its author into the next message: the picture too.
        assert_eq!(
            copied_message(&message, &look, mark(0, 0), mark(1, 0), 0),
            "Sam 19:20\nLook at this.\n[Picture]"
        );
        // To the end of its text and no further: the text alone.
        assert_eq!(
            copied_message(&message, &look, mark(0, 0), mark(0, PartNo::MAX), 0),
            "Sam 19:20\nLook at this."
        );
        // The time is copied as it's drawn.
        let drawn = RowLook {
            time: Arc::from("Yesterday at 7:20 PM"),
            ..look
        };
        assert_eq!(
            copied_message(&message, &drawn, mark(0, 0), mark(0, PartNo::MAX), 0),
            "Sam Yesterday at 7:20 PM\nLook at this."
        );
    }
}
