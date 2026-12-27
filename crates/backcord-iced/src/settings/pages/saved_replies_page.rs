//! Custom Commands' gear: Blanks in Saved Replies' switch, and the saved
//! texts as a list, each opening to its name and its text over several
//! lines. They stay in `custom_commands` of `layout.json` as one line
//! (`backcord_core::saved_replies::list`); Chat Buttons and the composers
//! read them from there.

use backcord_core::saved_replies::{clean_name, entries, list};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, row},
};

use super::{
    Pref,
    compose_plus::{Setting, Switch},
    pref,
};
use crate::{
    app::Message,
    controls::{Kind, action, lit_style},
    ctx::Ctx,
    field,
    fonts::SEMIBOLD,
    form::{self, switch},
    pictures::Icon,
    widgets::{come, press::key_button, unroll},
};

/// The open one's fields, and those of the one folding away.
const NAME: &str = "saved-reply-name";
const TEXT: &str = "saved-reply-text";
const NAME_AWAY: &str = "saved-reply-name-away";
const TEXT_AWAY: &str = "saved-reply-text-away";

/// Discord's limit on a message with Nitro, which the text counts to.
const LONGEST: i64 = 4000;

/// A change in the list.
#[derive(Clone, Debug)]
pub enum Edit {
    /// A new one, open to be written.
    Add,
    /// Opens the one at this place, or folds it away.
    Open(usize),
    Remove(usize),
    /// The open one's name, and its text's keys.
    Name(String),
    Text(field::Event),
}

/// The list's open saved reply while Settings is open.
#[derive(Default)]
pub struct Editor {
    open: Option<Entry>,
    /// The one folding away.
    away: Option<Entry>,
}

struct Entry {
    at: usize,
    name: String,
    text: field::Draft,
}

impl Editor {
    /// Makes `edit` on the saved replies as `written`: what's written of
    /// them then, if that changed.
    pub(super) fn change(&mut self, edit: Edit, written: &str) -> Option<String> {
        let mut kept = entries(written);
        match edit {
            Edit::Add => {
                // One still empty is written before another.
                let empty = kept
                    .iter()
                    .position(|(name, text)| name.is_empty() && text.is_empty());
                let at = empty.unwrap_or_else(|| {
                    kept.push(Default::default());
                    kept.len() - 1
                });
                if self.open.as_ref().is_none_or(|open| open.at != at) {
                    self.show(at, &kept);
                }
            }
            Edit::Open(at) => {
                if self.open.as_ref().is_some_and(|open| open.at == at) {
                    self.away = self.open.take();
                } else {
                    self.show(at, &kept);
                }
                return None;
            }
            Edit::Remove(at) => {
                if at >= kept.len() {
                    return None;
                }
                kept.remove(at);
                self.away = None;
                self.open.take_if(|open| open.at == at);
                if let Some(open) = &mut self.open
                    && open.at > at
                {
                    open.at -= 1;
                }
            }
            Edit::Name(typed) => {
                let open = self.open.as_mut()?;
                let (name, _) = kept.get_mut(open.at)?;
                open.name = clean_name(&typed);
                name.clone_from(&open.name);
            }
            Edit::Text(field::Event::Edited(typed, _)) => {
                let open = self.open.as_ref()?;
                let (_, text) = kept.get_mut(open.at)?;
                *text = typed;
            }
            Edit::Text(_) => return None,
        }
        Some(list(&kept))
    }

    /// Opens the one at `at`, folding away the one before.
    fn show(&mut self, at: usize, kept: &[(String, String)]) {
        self.away = self.open.take();
        self.open = kept.get(at).map(|(name, text)| {
            let draft = field::Draft::default();
            draft.reset(text);
            Entry {
                at,
                name: name.clone(),
                text: draft,
            }
        });
    }
}

fn set(edit: Edit) -> Message {
    pref(Pref::ComposePlus(Setting::Reply(edit)))
}

/// Custom Commands' dialog: its name, what it does, and its settings.
pub fn dialog<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let blanks = prefs.reply_blanks.unwrap_or(false);
    let kept = entries(prefs.custom_commands.as_deref().unwrap_or_default());
    let mut parts = vec![
        switch(
            tr("Blanks in Saved Replies"),
            blanks,
            Some(pref(Pref::ComposePlus(Setting::Blanks(!blanks)))),
        )
        .description(tr(
            "A word in braces, as {order}, is a blank: the text waits in the composer until it's filled, and Tab goes to the next one. {date}, {time}, {server}, {channel}, {me} and {name} fill themselves. In one line: /name first | second.",
        ))
        .view(ctx.look),
        form::heading(theme, tr("SAVED REPLIES")),
    ];
    if kept.is_empty() {
        parts.push(form::note(theme, tr("No saved replies yet.")));
    }
    for (at, (name, text)) in kept.iter().enumerate() {
        parts.push(come::appear(
            column![
                head(ctx, at, name, text),
                fold(ctx, editor, at, name, text, &kept)
            ],
            come::How::Rise(6.0),
        ));
    }
    parts.push(form::buttons([action(
        theme,
        tr("Add a reply"),
        Kind::Primary,
        Some(set(Edit::Add)),
    )
    .into()]));
    parts.push(form::note(
        theme,
        tr(
            "Chat Buttons shows them as buttons too. Keep no passwords here: these texts are saved as they are, and go in a settings backup.",
        ),
    ));
    (
        tr("Custom Commands"),
        tr(Switch::CustomCommands.card().1),
        parts,
    )
}

/// A saved reply's row: its name and the start of its text, which open it,
/// and Remove.
fn head<'a>(ctx: Ctx<'a>, at: usize, name: &str, text: &str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown = if name.is_empty() {
        tr("New reply").to_owned()
    } else {
        format!("/{name}")
    };
    let words = column![
        crate::elide::elide(shown.clone())
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text),
        crate::elide::elide(text.to_owned())
            .size(12)
            .color(theme.muted),
    ]
    .spacing(2);
    let press = set(Edit::Open(at));
    let open = key_button(
        shown,
        theme.text,
        4.0,
        Some(press.clone()),
        button(container(words).width(Length::Fill).clip(true))
            .padding([6, 10])
            .width(Length::Fill)
            .style(lit_style(None, theme.active, 4.0))
            .on_press(press),
    );
    row![
        open,
        ctx.look
            .icon_button(Icon::Trash, tr("Remove"), set(Edit::Remove(at)))
            .size(32.0, 18),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// What a row opens to: its name, its text, and what keeps it from being
/// used; nothing while it's folded.
fn fold<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    at: usize,
    name: &str,
    text: &str,
    kept: &[(String, String)],
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let open = editor.open.as_ref().filter(|open| open.at == at);
    let away = editor.away.as_ref().filter(|away| away.at == at);
    let Some(entry) = open.or(away) else {
        return unroll::fold(Space::new(), false, at as u64);
    };
    let (name_id, text_id) = if open.is_some() {
        (NAME, TEXT)
    } else {
        (NAME_AWAY, TEXT_AWAY)
    };
    let left = LONGEST - text.chars().count() as i64;
    let mut body = column![
        form::heading(theme, tr("NAME")),
        form::field(theme, name_id, tr("Name"), &entry.name)
            .on_input(|typed| set(Edit::Name(typed))),
        form::heading(theme, tr("TEXT")),
        form::area(
            theme,
            &entry.text,
            text_id,
            tr("Text"),
            left,
            true,
            |event| { set(Edit::Text(event)) }
        ),
    ]
    .spacing(8);
    if let Some(why) = unused(name, text, at, kept) {
        body = body.push(form::note(theme, why));
    }
    unroll::fold(
        container(body).padding(iced::Padding::from([8.0, 10.0])),
        open.is_some(),
        at as u64,
    )
}

/// Why the saved reply at `at` isn't used as it's written, if it isn't.
fn unused(name: &str, text: &str, at: usize, kept: &[(String, String)]) -> Option<String> {
    if name.is_empty() || text.trim().is_empty() {
        return Some(tr("It's used once it has a name and a text.").to_owned());
    }
    if backcord_core::built_in::ALL
        .iter()
        .any(|command| command.name() == name)
    {
        return Some(tf(
            "Discord has a /{} of its own, which goes first there: choose another name.",
            &[name.to_owned()],
        ));
    }
    let taken = kept.iter().take(at).any(|(other, _)| other == name);
    taken.then(|| tr("Another one has this name, and goes first.").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_adds_changes_and_removes_what_parse_commands_reads() {
        let mut editor = Editor::default();
        let mut written = "hi = Hello; bye = See you".to_owned();
        let change = |editor: &mut Editor, written: &mut String, edit| {
            if let Some(changed) = editor.change(edit, written) {
                *written = changed;
            }
        };
        change(&mut editor, &mut written, Edit::Add);
        change(&mut editor, &mut written, Edit::Add);
        assert_eq!(entries(&written).len(), 3, "the empty one first");
        change(&mut editor, &mut written, Edit::Name("/Ship it".into()));
        let text = "Hi {who};\nit's on its way".to_owned();
        let typed = field::Event::Edited(text.clone(), 0);
        change(&mut editor, &mut written, Edit::Text(typed));
        change(&mut editor, &mut written, Edit::Remove(0));
        let typed = field::Event::Edited(format!("{text}!"), 0);
        change(&mut editor, &mut written, Edit::Text(typed));
        assert_eq!(
            backcord_core::compose_plus::parse_commands(&written),
            [
                ("bye".to_owned(), "See you".to_owned()),
                ("shipit".to_owned(), format!("{text}!"))
            ],
            "the open one stays open as one over it goes"
        );
        assert!(editor.change(Edit::Open(1), &written).is_none());
        assert!(editor.open.is_none() && editor.away.is_some());
        assert!(editor.change(Edit::Name("x".into()), &written).is_none());
        assert!(editor.change(Edit::Remove(9), &written).is_none());
    }

    #[test]
    fn a_reply_that_isnt_used_says_why() {
        let kept = [
            ("hi".to_owned(), "Hello".to_owned()),
            ("hi".to_owned(), "Hey".to_owned()),
        ];
        assert!(unused("hi", "Hello", 0, &kept).is_none());
        assert!(unused("hi", "Hey", 1, &kept).is_some());
        assert!(unused("shrug", "x", 0, &kept).is_some());
        assert!(unused("", "x", 0, &kept).is_some());
        assert!(unused("a", " ", 0, &kept).is_some());
    }
}
