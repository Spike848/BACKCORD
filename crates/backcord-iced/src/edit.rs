//! Editing a message of one's own in its row, as Discord's client does: the
//! text becomes a field there, with "escape to cancel • enter to save"
//! under it and the emoji button beside it. The field is its own text
//! (`App::edit`, the core's `Editing`), apart from the room's draft and a
//! reply being written, which stay as they were. Enter saves (the core asks
//! first when the text is empty, and closes an edit that changed nothing),
//! Escape or the hint's cancel closes it. It takes `@` and `:name`
//! suggestions and the emoji picker.

use backcord_core::application::Action;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Id, button, column, container, operation, row, scrollable::AbsoluteOffset, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message, NOBODY},
    composer::{BUTTON_INSET, EDIT, Event, PAD, Writing},
    controls::ink_style,
    field::{self, Field},
    fonts::MEDIUM,
    picker::Target,
    pictures::Icon,
    popover::{Popover, Side},
    timeline::TIMELINE,
};

/// Room kept under a row as its edit opens, so the field is in view as it
/// grows from the message's text.
const EDIT_ROOM: f32 = 64.0;

/// Edits a message of one's own in its row: its text in the edit's
/// field, which takes the keys, and the row scrolled into view.
pub fn begin_edit(app: &mut App, item: String) -> Task<Message> {
    app.client.dispatch(Action::Edit(item));
    take_edit(app)
}

/// The edit the core began, if it did: its text in the field, its row
/// in view, the keys in the field.
pub fn take_edit(app: &mut App) -> Task<Message> {
    let Some(edit) = app.client.state().edit() else {
        return Task::none();
    };
    let (item, text) = (edit.item.clone(), edit.text.clone());
    app.composer.editing = Some(item.clone());
    app.composer.edit.reset(&text);
    app.composer.suggest.clear(&mut app.client);
    let reveal = app
        .timeline
        .messages
        .iter()
        .position(|message| message.item == item)
        .map_or_else(Task::none, |index| reveal_row(app, index));
    Task::batch([app.sync(), reveal, operation::focus(EDIT)])
}

/// Enter in the edit, or the hint's save: the core saves it, or asks
/// whether to delete a message emptied.
pub fn save_edit(app: &mut App) -> Task<Message> {
    save_edit_gated(app, crate::sendguard::Passed::default())
}

/// The edit saved, past Secret Guard's question unless `passed` says it
/// was answered (`sendguard.rs`).
pub fn save_edit_gated(app: &mut App, passed: crate::sendguard::Passed) -> Task<Message> {
    if let Some(asks) = crate::sendguard::gate(app, crate::sendguard::Target::Edit, passed) {
        return asks;
    }
    app.client
        .dispatch(Action::SetEditText(app.composer.edit.text()));
    // The core saves nothing while the same edit is on its way, nor a text
    // it refuses, as one too long: the edit stays.
    let state = app.client.state();
    let (saving, sending) = (state.saving.len(), state.sending.is_some());
    app.client.dispatch(Action::SaveEdit);
    let state = app.client.state();
    let waits = state.edit().is_some_and(|edit| {
        if edit.silent {
            // It goes as a message, after the one being sent.
            sending || state.sending.is_none()
        } else {
            state.saving.len() == saving
        }
    });
    app.composer.suggest.clear(&mut app.client);
    let focus = if app.client.state().confirm_delete.is_some() {
        app.confirm_focus = true;
        operation::focus(NOBODY)
    } else if waits {
        operation::focus(EDIT)
    } else {
        operation::focus(crate::composer::COMPOSER)
    };
    Task::batch([app.sync(), focus])
}

/// Scrolls row `index` into view, with room under it for its edit.
pub(crate) fn reveal_row(app: &mut App, index: usize) -> Task<Message> {
    let total = app.timeline.total_height();
    let view_top = app.timeline.view_top();
    let view_bottom = view_top + app.timeline.height;
    let (top, bottom) = (
        app.timeline.tops[index],
        app.timeline.tops[index + 1] + EDIT_ROOM,
    );
    app.timeline.from_end = if bottom > view_bottom {
        (total - bottom).max(0.0)
    } else if top < view_top {
        (total - app.timeline.height - top).max(0.0)
    } else {
        return Task::none();
    };
    app.timeline.at_end = app.timeline.from_end <= 2.0;
    operation::scroll_to(
        TIMELINE,
        AbsoluteOffset {
            x: None,
            y: Some(app.timeline.from_end),
        },
    )
}

/// The edit's field's top in the window, roughly: its row's foot less
/// the hint, the field and what follows the text.
pub fn edit_top(app: &App) -> Option<f32> {
    let index = app
        .timeline
        .messages
        .iter()
        .position(|message| Some(&message.item) == app.composer.editing.as_ref())?;
    let foot = crate::header::HEIGHT + 1.0 + app.timeline.tops[index + 1] - app.timeline.view_top();
    let reactions = if app.timeline.messages[index].reactions.is_empty() {
        0.0
    } else {
        30.0
    };
    Some(foot - 4.0 - 17.0 - 5.0 - 4.0 - reactions - app.composer.edit.height())
}

/// The field in place of a message's text while it's edited.
pub fn inline_edit<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let field = Field::new(
        &ctx.composer.edit,
        Id::new(EDIT),
        String::new(),
        |event| Message::Write(Event::Field(Writing::Edit, event)),
        field::Colors {
            ground: iced::Color::TRANSPARENT,
            text: theme.text,
            placeholder: theme.placeholder,
            selection: theme.selection,
        },
    )
    .emoji(crate::composer::field_emoji(ctx, &ctx.composer.edit))
    .padding(Padding {
        top: PAD,
        right: 6.0,
        bottom: PAD,
        left: 6.0,
    })
    .markdown()
    .spelling(&ctx.composer.spelling, theme.danger)
    .passes(crate::shortcuts::passes)
    .suggesting(crate::suggest::suggesting(ctx, Writing::Edit));
    let tint = match ctx.picker {
        Some(picker) if picker.target == Target::Edit => theme.text,
        _ => theme.secondary,
    };
    let emoji = crate::composer::composer_button(
        ctx,
        Icon::Smile,
        backcord_iced_kit::i18n::tr("Add an emoji"),
        18,
        tint,
        Some(Message::Write(Event::EditEmoji)),
    );
    let mut line = row![field];
    // Add Attachments: files go with the edit too.
    if let Some(attach) = crate::composing::edit_attach_button(ctx) {
        line = line.push(container(attach).padding(Padding::ZERO.bottom(BUTTON_INSET)));
    }
    let line = line
        .push(
            container(crate::format::button(
                ctx,
                crate::format::Target::Writing(Writing::Edit),
            ))
            .padding(Padding::ZERO.bottom(BUTTON_INSET)),
        )
        .push(container(emoji).padding(Padding::ZERO.bottom(BUTTON_INSET)))
        .spacing(6)
        .align_y(Alignment::End)
        .padding(Padding::ZERO.left(10).right(12));
    let (ground, edge) = (theme.composer, theme.outline_field);
    let frame = container(line)
        .width(Length::Fill)
        .height(Length::Shrink)
        .style(move |_| crate::style::outlined(ground, edge, 8.0));
    let frame = Popover::new(
        frame,
        crate::suggest::suggestions_view(ctx, Writing::Edit),
        Side::Above,
    );
    // Discord's hint: 12 px in the text's colour, its two actions links.
    let words = |words: &'static str| text(words).size(12).font(MEDIUM).color(theme.text);
    let link = |words: &'static str, event: Event| {
        button(text(words).size(12).font(MEDIUM))
            .padding(0)
            .on_press(Message::Write(event))
            .style(ink_style(theme.link, theme.text))
            .by_keys(words, theme.text)
    };
    let hint = row![
        words(backcord_iced_kit::i18n::tr("escape to")),
        link(backcord_iced_kit::i18n::tr("cancel"), Event::CancelEdit),
        words(backcord_iced_kit::i18n::tr("\u{2022} enter to")),
        link(backcord_iced_kit::i18n::tr("save"), Event::SaveEdit),
    ]
    .spacing(3);
    let mut body = column![container(frame).width(Length::Fill)].spacing(5);
    if let Some(files) = edit_files(ctx) {
        body = body.push(files);
    }
    body.push(hint).padding(Padding::ZERO.bottom(4)).into()
}

/// The edited message's own files, one chip each: an X takes it off as
/// Discord's does, and a file taken off shows struck through with a button
/// to put it back. None for a message without files of its own.
fn edit_files<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let edit = ctx.state.edit()?;
    let message = ctx.state.message(&edit.item)?;
    if message.own_files == 0 && edit.added.is_empty() {
        return None;
    }
    let chips = message
        .attachments
        .iter()
        .take(message.own_files)
        .enumerate()
        .map(|(at, file)| {
            let taken = edit.removed.contains(&at);
            let name = crate::elide::elide(file.name.as_str())
                .size(12)
                .font(MEDIUM)
                .color(if taken { theme.muted } else { theme.text })
                // The room of the button after it.
                .reserve(18.0);
            let (icon, tip, tint) = if taken {
                (
                    Icon::Restore,
                    backcord_iced_kit::i18n::tr("Keep attachment"),
                    theme.text,
                )
            } else {
                (
                    Icon::X,
                    backcord_iced_kit::i18n::tr("Remove attachment"),
                    theme.danger_text,
                )
            };
            let toggle = iced::widget::tooltip(
                button(ctx.look.glyph(icon, 14, tint))
                    .padding(2)
                    .on_press(Message::Write(Event::EditFile(at)))
                    .style(crate::controls::lit_style(None, theme.wash(0.1), 4.0))
                    .by_keys(tip, theme.text),
                crate::controls::tip(theme, tip),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6);
            container(
                row![
                    ctx.look.glyph(Icon::File, 14, theme.secondary),
                    name,
                    toggle
                ]
                .width(Length::Shrink)
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([2, 8]))
            .style(move |_| crate::style::outlined(theme.composer, theme.outline_field, 6.0))
            .into()
        });
    // Then those added to it (Add Attachments).
    let chips = chips.chain(crate::composing::added_chips(ctx));
    Some(
        iced::widget::Row::with_children(chips)
            .spacing(6)
            .wrap()
            .into(),
    )
}
