//! The timeline's selection, as the app keeps it: by message rather than
//! by place, so it stays put as messages come and go, and what Ctrl+C
//! copies of it. A profile's bio selects the same way, as one more lane
//! of text, so one thing is selected at a time. The pieces that draw it and report presses and drags are
//! the kit's ([`crate::piece`]).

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
        .copied()
        .or_else(|| copied_bio(app))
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
                Lane::Aside => {
                    crate::timeline::ASIDE
                        + self
                            .aside?
                            .messages
                            .iter()
                            .position(|message| message.item == sel.item)?
                }
                Lane::Channel => self
                    .timeline
                    .messages
                    .iter()
                    .position(|message| message.item == sel.item)?,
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
    /// `[Picture]` on a line for each picture it runs through.
    pub fn copied(self) -> Option<String> {
        let (from, to) = self.marks()?;
        let mut out = String::new();
        for row in from.row..=to.row {
            let (Some(message), Some(look)) = (self.row_message(row), self.row_look(row)) else {
                continue;
            };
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
        let (text, names): (String, Vec<&str>) = match part {
            0 => (message.author.clone(), Vec::new()),
            // The time as drawn ("Yesterday at 9:41 PM"), which the
            // selection's byte range is in.
            1 if !look.time.is_empty() => (look.time.to_string(), Vec::new()),
            1 => (message.time.clone(), Vec::new()),
            _ => {
                let part = &look.body.parts[usize::from(part - FIRST_PART)];
                (part.plain(), part.emoji_names().collect())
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
        let names: Vec<&str> = part.emoji_names().collect();
        let piece = copied_names(&part.plain(), &names, shown);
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

/// The part `shown` of a piece's `text`, each custom emoji in it by its
/// name.
fn copied_names(text: &str, names: &[&str], shown: Part) -> String {
    let piece = copied(text, shown);
    // A custom emoji copies as its name, those before the selection
    // counted out.
    if names.is_empty() {
        return piece;
    }
    let before = match shown {
        Part::Range(from, _) => {
            let start = text
                .split('\n')
                .take(from.0)
                .map(|line| line.len() + 1)
                .sum::<usize>()
                + from.1;
            text.get(..start.min(text.len()))
                .map_or(0, |head| head.matches(crate::markdown::EMOJI_MARK).count())
                .min(names.len())
        }
        _ => 0,
    };
    let mut names = names[before..].iter();
    piece
        .chars()
        .map(|c| match c {
            crate::markdown::EMOJI_MARK => names
                .next()
                .map_or(c.to_string(), |name| (*name).to_owned()),
            c => c.to_string(),
        })
        .collect()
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

    use super::{Mark, PartNo, copied_message};
    use crate::timeline::{RowLook, body_of};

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
