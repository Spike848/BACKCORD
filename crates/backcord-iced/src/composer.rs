//! The composer under the timeline: the message request's answer in its
//! place, the reply's bar over it (with whether the reply mentions its
//! author), the field (`field::Field`) between the + and the emoji button,
//! suggestions over it (`suggest.rs`), and the hint under it. The draft is
//! the core's, per channel (`Action::SetDraft`), which tells the room this
//! account is typing; the field follows it when the core changes it, as
//! when a sent message empties it. A message of one's own is edited in its
//! row (`edit.rs`), in a field of its own beside the draft.

use backcord_core::{
    application::{Action, Compose},
    network::Network,
};
use iced::{
    Alignment, Element, Length, Padding, Task, keyboard,
    widget::{Id, Space, button, column, container, operation, row, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message, NOBODY},
    controls::{self, lit_style},
    field::{self, Field, MenuEdit},
    fonts::BOLD,
    menus::{Menu, MenuAct, MenuRow},
    picker::{Tab, Target},
    pictures::Icon,
    popover::{Popover, Side},
    style::{corners, faded, rounded},
};

/// The composer's field and the inline edit's, for the app's focus tasks.
pub const COMPOSER: &str = "composer";
pub const EDIT: &str = "edit";
/// The reply bar's height.
pub const BAR: f32 = 36.0;
/// The composer's least height (`ClientStyle.composer-height`), the room
/// over and under its text, beside it, and under its buttons.
pub const HEIGHT: f32 = 58.0;
pub const PAD: f32 = 17.0;
pub const GUTTER: f32 = 8.0;
pub const BUTTON_INSET: f32 = 13.0;
/// The hint's line under the composer.
const HINT: f32 = 22.0;

/// Which field is written in: the room's draft, or a message's edit.
/// The composer, the edit in its row and the suggestions over them.
#[derive(Default)]
pub struct Composer {
    /// Sticker Preview's sticker, waiting over the composer (`chat_extras.rs`).
    pub chat_extras_sticker: Option<crate::chat_extras::Sticker>,
    /// The composer's text and history: the core's draft for the open room.
    pub draft: crate::field::Draft,
    /// The draft the core last had, to tell its own changes from ours.
    pub draft_known: String,
    /// Whether the composer's field has the keys, which its outline shows.
    pub focused: bool,
    /// The pointer is on the buttons Compact Compose hides.
    pub pointed: bool,
    /// The message being edited in its row (the core's `edit`), and the
    /// edit's own field.
    pub editing: Option<String>,
    pub edit: crate::field::Draft,
    /// The suggestions over the field typed in last.
    pub suggest: crate::suggest::Suggest,
    /// The composer written in last, the channel's or the thread's.
    pub writing_last: Writing,
    /// A voice message being recorded, or waiting to go.
    pub voice: Option<crate::voice_note::VoiceNote>,
    /// Those of the accounts left, each kept for its own.
    pub voice_left: crate::voice_note::Left,
    /// "Your message is too long.", over the window: the draft's length
    /// and Discord's limit.
    pub too_long: Option<(usize, usize)>,
    /// When this account may send again in the slowed channels it sent in
    /// last, by room; each goes once it's passed.
    pub slow_until: Vec<(String, std::time::Instant)>,
    /// This account's messages Discord didn't have yet as the countdowns
    /// last looked at them ([`Composer::follow_unsent`]).
    unsent: std::sync::Arc<Vec<backcord_core::chat::UnsentMessage>>,
    /// The fields' spellcheck.
    pub spelling: crate::spelling::Spelling,
    /// The draft translated before it's sent, with Translate before
    /// sending on (`translate.rs`).
    pub translation: Option<crate::translate::Outgoing>,
    /// Message Preview: the draft it was laid out from, and how it shows.
    pub preview: Option<(String, crate::markdown::Body)>,
    /// Timed Messages' clock is lit: what's sent goes after its time.
    pub timed: bool,
    /// Word Suggestions' words (`predict.rs`).
    pub predict: crate::predict::Predict,
    /// The App Launcher, while it's open (`app_launcher.rs`).
    pub launcher: Option<crate::app_launcher::Launcher>,
    /// The blanks left to fill of the saved replies put in the composers
    /// (`saved_replies.rs`).
    pub blanks: crate::saved_replies::Blanks,
    /// Paste Tables' offer for what was just pasted (`table_paste.rs`).
    pub table: Option<crate::table_paste::Offer>,
    /// Answer Tray's messages gathered to answer (`answer_tray.rs`).
    pub answers: crate::answer_tray::Trays,
}

/// Message Preview: lays out the draft again when it changed, and lets go
/// of it when the draft empties or the plug-in is off.
pub fn refresh_preview(app: &mut App) {
    let draft = &app.composer.draft_known;
    if !backcord_core::extras::message_preview() || draft.trim().is_empty() {
        app.composer.preview = None;
        return;
    }
    if app
        .composer
        .preview
        .as_ref()
        .is_some_and(|(laid, _)| laid == draft)
    {
        return;
    }
    // As the message will come back: what sending changes changed, and
    // whom it mentions, its times and its emoji shown as a message's are.
    let state = app.client.state();
    let room = state.selected.as_deref().unwrap_or_default();
    let shown = app.client.app.preview_text(room, draft);
    let link = crate::theme::rgb(app.theme.mention);
    let mut body = crate::markdown::parse_among(
        &shown.body,
        &shown.mentions,
        &shown.emoji,
        link,
        "preview",
        |_| true,
    );
    crate::markdown::with_emoji(&mut body, &shown.emoji);
    crate::markdown::link_emoji(&mut body, &shown.emoji, crate::picker::drawn);
    app.composer.preview = Some((draft.clone(), body));
}

/// Chat Buttons, in Plugins: a button for each Custom Command over the
/// composer, which sends its text.
fn chat_buttons<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    let names: Vec<String> = if prefs.chat_buttons.unwrap_or(false) {
        backcord_core::compose_plus::parse_commands(
            prefs.custom_commands.as_deref().unwrap_or_default(),
        )
        .into_iter()
        .map(|(name, _)| name)
        .collect()
    } else {
        Vec::new()
    };
    if names.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let buttons = names.into_iter().map(|name| {
        let words = format!("/{name}");
        button(text(format!("/{name}")).size(13).color(theme.text))
            .padding(Padding {
                top: 4.0,
                right: 10.0,
                bottom: 4.0,
                left: 10.0,
            })
            .on_press(Message::Write(Event::ChatButton(name)))
            .style(lit_style(Some(ground), theme.wash(0.12), 6.0))
            .by_keys(words, theme.text)
    });
    Some(
        iced::widget::row(buttons)
            .spacing(6)
            .wrap()
            .vertical_spacing(6)
            .into(),
    )
}

/// Message Preview's box over the composer: the draft as it'll look sent.
/// An app command's option isn't a message, so it has none, and neither has
/// a `/` word while commands are offered for it.
fn preview_bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let (laid, body) = ctx.composer.preview.as_ref()?;
    let list = crate::commands::command_list(ctx, Writing::Draft);
    if ctx.state.command_draft().is_some() || list.is_some_and(|list| !list.rows.is_empty()) {
        return None;
    }
    if laid.as_str() != ctx.state.draft() {
        return None;
    }
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let look = crate::markdown::Look {
        size: 16.0,
        line_height: 22.0,
        ink: theme.text,
    };
    let inside = column![
        text(backcord_iced_kit::i18n::tr("Preview"))
            .size(12)
            .color(theme.muted),
        ctx.body_view_of(body, usize::MAX, 0, look, None),
    ]
    .spacing(4);
    Some(
        container(
            crate::widgets::scroll_view(container(inside).padding(Padding {
                top: 8.0,
                right: 14.0,
                bottom: 8.0,
                left: 14.0,
            }))
            .height(Length::Shrink),
        )
        .max_height(200.0)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(ground, 8))
        .into(),
    )
}

impl Composer {
    /// The account was left: what waits over the composer goes. A voice
    /// message waits aside for its account, from the next sync
    /// ([`crate::voice_note::follow_account`]).
    pub(crate) fn account_left(&mut self) {
        let Self {
            chat_extras_sticker,
            too_long,
            slow_until,
            translation,
            preview,
            launcher,
            blanks,
            table,
            answers,
            // Follow the room and the core's draft, at the next sync.
            draft: _,
            draft_known: _,
            editing: _,
            edit: _,
            suggest: _,
            unsent: _,
            voice: _,
            voice_left: _,
            // The person's, whoever is signed in.
            focused: _,
            pointed: _,
            writing_last: _,
            spelling: _,
            timed: _,
            predict: _,
        } = self;
        *chat_extras_sticker = None;
        *too_long = None;
        slow_until.clear();
        *translation = None;
        *preview = None;
        *launcher = None;
        blanks.clear();
        *table = None;
        answers.clear();
    }

    /// How long until this account may send in `room` again, while its
    /// slowmode holds it back.
    pub fn cooling(&self, room: &str) -> Option<std::time::Duration> {
        let now = std::time::Instant::now();
        self.slow_until
            .iter()
            .find(|(slowed, _)| slowed == room)
            .and_then(|(_, until)| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
    }

    /// A message that didn't go starts no slowmode: once one is refused, its
    /// channel's countdown ends, and once one held back is cancelled, it
    /// ends when that one would have gone.
    pub fn follow_unsent(
        &mut self,
        unsent: &std::sync::Arc<Vec<backcord_core::chat::UnsentMessage>>,
    ) {
        use backcord_core::chat::Delivery;
        if std::sync::Arc::ptr_eq(&self.unsent, unsent) {
            return;
        }
        let before = std::mem::replace(&mut self.unsent, unsent.clone());
        for message in unsent.iter() {
            let known = before.iter().find(|known| known.item == message.item);
            if message.delivery == Delivery::Failed
                && known.is_none_or(|known| known.delivery != Delivery::Failed)
            {
                self.slow_until
                    .retain(|(slowed, _)| *slowed != message.room);
            }
        }
        for gone in before.iter() {
            // One that goes stops being held before it leaves.
            let Delivery::Queued(until) = gone.delivery else {
                continue;
            };
            let left = until.duration_since(std::time::SystemTime::now());
            if let Ok(left) = left
                && unsent.iter().all(|other| other.room != gone.room)
                && let Some((_, slowed)) = self
                    .slow_until
                    .iter_mut()
                    .find(|(slowed, _)| *slowed == gone.room)
            {
                *slowed = (*slowed).min(std::time::Instant::now() + left);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Writing {
    #[default]
    Draft,
    Edit,
    /// The thread beside the channel's composer, the New Thread form's
    /// first message, and a new forum post's (`thread.rs`, `forum.rs`).
    Aside,
    NewThread,
    NewPost,
}

/// What the composer's parts send.
#[derive(Clone, Debug)]
pub enum Event {
    /// The pointer on the composer's buttons, or off them.
    Pointed(bool),
    /// Timed Messages' clock, lit or not.
    ToggleTimed,
    /// A field's keys and text.
    Field(Writing, field::Event),
    /// The clipboard's text, for a field's paste; with `true`, Paste as
    /// Plain Text's, which a long text doesn't turn into a file.
    Pasted(Writing, Option<String>, bool),
    /// A suggestion clicked, by its place.
    Suggestion(usize),
    CancelReply,
    TogglePing,
    /// Discord's "Create Thread" over a long chain of replies: a thread
    /// from the message replied to.
    ThreadFromReply(String),
    /// The message request's Accept (true) or Ignore.
    Answer(bool),
    /// The +.
    Plus,
    /// Better Upload Button: the +'s menu, at a right click.
    PlusMenu,
    /// Chat Buttons: a Custom Command's button, by its name.
    ChatButton(String),
    /// Word Suggestions: a word chosen over the composer.
    Predict(String),
    /// The edit's hint: cancel or save; its emoji button.
    CancelEdit,
    SaveEdit,
    EditEmoji,
    /// Takes a file off the message being edited, by its place among its
    /// attachments, or puts it back.
    EditFile(usize),
    /// A message of one's own that didn't go: send it again, or not; an
    /// answer only this account sees, dismissed.
    Retry(String),
    CancelSend(String),
    /// One's text back in the composer, in place of sending it.
    TakeBack(String),
    /// Those of other conversations, over the composer.
    Unsent(crate::unsent::Event),
    Dismiss(String),
    /// Files to go with the message.
    Uploads(crate::uploads::Event),
    /// An app command's pill clicked in one of the composers: its option, or
    /// a file option's file; the file chosen for that command
    /// (`CommandDraft::id`).
    CommandOption(Writing, usize),
    CommandFile(Writing, usize),
    CommandFileChosen(String, usize, String),
    /// The commands' list scrolled to this far down.
    CommandsScrolled(f32),
    /// The pointer moved over the commands' list: how far from its left and
    /// up from its foot.
    CommandPointer(iced::Point),
    /// The rail beside the list was clicked: to this section of it.
    CommandSection(usize),
    /// The voice message's button and bar.
    Voice(crate::voice_note::Event),
    /// "Your message is too long.": Upload as File (true), or Back.
    TooLong(bool),
    /// A slowmode's countdown is over.
    SlowTick,
    /// The locked thread's notice's Open or Unlock, by its room id.
    ChangeThread(String, backcord_core::application::MenuChoice),
}

/// What the composer shows for the open room, from the core's state.
pub struct Look {
    pub enabled: bool,
    /// Discord's one bar in place of the composer, where this account may
    /// not write.
    pub locked: bool,
    /// The person this one-to-one DM is with, blocked by this account:
    /// Discord's bar in place of the composer, with Unblock.
    pub blocked: Option<String>,
    /// The line under it: why it can't send, or nothing; with Matrix,
    /// whether the room is end-to-end encrypted, under a lock if it is.
    pub hint: String,
    pub encrypted: bool,
    /// A message request's title, answered in place of the composer.
    pub request: Option<String>,
    pub attach: bool,
    /// What the Discord channel's permissions turn off, which the composer
    /// says in Discord's words.
    pub disabled: backcord_core::application::Disabled,
    /// The + opens a menu (threads or polls can start here).
    pub plus: bool,
    /// The draft's characters against Discord's limit, where it has one. None
    /// written keeps the counter's place, so the box doesn't move up with the
    /// first letter.
    pub count: Option<Count>,
    /// The channel's slowmode, where this account waits it out: the
    /// seconds between messages, and how long until it may send again.
    pub slow: Option<(u32, Option<std::time::Duration>)>,
    /// The messages Send Queue holds back here: how many, and when the
    /// first goes.
    pub queued: Option<(usize, std::time::SystemTime)>,
}

impl Look {
    /// Whether the line under the box shows (`HINT` tall), or the gutter.
    fn has_foot(&self) -> bool {
        !self.hint.is_empty()
            || self.count.is_some()
            || self.slow.is_some()
            || self.queued.is_some()
    }
}

/// The composer's character counter: Discord's characters left from
/// [`COUNT_FROM`] before the limit, the length out of it before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub length: usize,
    pub limit: usize,
}

impl Count {
    /// Characters left, below zero past the limit.
    pub fn remaining(self) -> i64 {
        self.limit as i64 - self.length as i64
    }

    pub fn over(self) -> bool {
        self.length > self.limit
    }
}

/// How near the limit the counter starts to show.
pub const COUNT_FROM: usize = 200;

/// The file a long text goes as, Discord's name for it.
pub const TEXT_FILE: &str = "message.txt";

/// What the reply bar over a composer shows: whom it replies to, the first
/// line's text and custom emoji, and whether it mentions them.
pub struct ReplyBar<'a> {
    pub author: &'a str,
    pub body: &'a str,
    pub emoji: &'a [backcord_core::chat::CustomEmoji],
    pub ping: bool,
}

/// A reply's bar over a composer: its author, first line, custom emoji, and
/// whether it mentions them.
pub fn reply_bar_info(compose: Option<&Compose>) -> Option<ReplyBar<'_>> {
    let Compose::Reply {
        author,
        body,
        emoji,
        ping,
        ..
    } = compose?;
    Some(ReplyBar {
        author,
        body: body.lines().next().unwrap_or_default(),
        emoji,
        ping: *ping,
    })
}

/// `[words](address)` for an address pasted over selected `words`, with
/// `before` the text up to them. None where that wouldn't link them: more
/// than an address pasted, words with brackets or on several lines or an
/// address themselves, or in code.
pub fn linked_words(before: &str, words: &str, address: &str) -> Option<String> {
    let address = address.trim();
    let web = address.starts_with("https://") || address.starts_with("http://");
    let whole = |text: &str| backcord_core::links::address_at(text) == Some(text.len());
    if !web
        || !whole(address)
        || words.trim().is_empty()
        || words.contains(['[', ']', '\n', '`'])
        || whole(words.trim())
        || before.matches('`').count() % 2 == 1
    {
        return None;
    }
    Some(format!("[{words}]({address})"))
}

/// The top of the composer's buttons, which stay on its last line:
/// the expression picker opens 8 px over them.
pub fn composer_buttons_top(app: &App) -> f32 {
    app.window.height - composer_foot(app) - BUTTON_INSET - 32.0
}

/// The room under the composer's box: its hint, or the gutter.
fn composer_foot(app: &App) -> f32 {
    if composer_look(app.ctx()).has_foot() {
        HINT
    } else {
        GUTTER
    }
}

/// The composer box's top in the window, where what opens over it sits.
pub fn composer_top(app: &App) -> f32 {
    let foot = composer_foot(app);
    let tray = if app.client.state().staged().is_empty() {
        0.0
    } else {
        crate::uploads::TRAY
    };
    app.window.height - foot - app.composer.draft.height().max(HEIGHT) - tray
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Field(which, event) => field_event(app, which, event),
        Event::Pointed(on) => {
            app.composer.pointed = on;
            Task::none()
        }
        Event::ToggleTimed => {
            app.composer.timed = !app.composer.timed;
            Task::none()
        }
        Event::Pasted(which, pasted, plain) => {
            // A text past Discord's limit goes as message.txt, as
            // Discord's composer makes it, unless Split Long Messages
            // would send it in parts.
            if let Some(text) = &pasted
                && which == Writing::Draft
                && !plain
                && !backcord_core::extras::split_long()
                && app.client.state().can_attach()
                // A command's option takes no waiting file: text stays text.
                && app.client.state().command_draft().is_none()
                && draft_limit(app).is_some_and(|limit| text.chars().count() > limit)
            {
                return stage_text(app, text, false);
            }
            if pasted.is_some() {
                let draft = writing(app.ctx(), which);
                let start = draft.selected().map_or(draft.caret(), |range| range.start);
                let mut table = None;
                // Auto Code Block: code goes in a block naming its language.
                let pasted = if plain {
                    pasted
                } else {
                    let (text, caret) = (draft.text(), draft.caret());
                    let before = text.get(..caret).unwrap_or(&text);
                    // Paste Tables: cells are pasted as ever, then offered
                    // as a table.
                    table = crate::table_paste::found(app, which, before, pasted.as_deref());
                    // An address over selected words links them, as in
                    // Discord's composer; not in a command's option.
                    let words = draft
                        .selected()
                        .filter(|_| crate::commands::command(app.client.state(), which).is_none())
                        .and_then(|range| text.get(range));
                    let link = words
                        .zip(pasted.as_deref())
                        .and_then(|(words, address)| linked_words(before, words, address));
                    if link.is_some() {
                        link
                    } else {
                        crate::compose_extras::pasted(&app.layout.prefs, before, pasted)
                    }
                };
                draft.act(MenuEdit::Paste, pasted);
                let (text, caret) = (draft.text(), draft.caret());
                edited(app, which, text, caret);
                crate::table_paste::offer(app, which, start, table);
            }
            Task::none()
        }
        Event::Suggestion(index) => {
            // The keys go back to the field the suggestion was for: a
            // side composer's, the form's, the edit's or the channel's.
            let which = app.composer.suggest.field;
            app.composer.suggest.set_index(index);
            Task::batch([
                crate::suggest::choose_suggestion(app, which),
                operation::focus(crate::thread::field_id(which)),
            ])
        }
        Event::CancelReply => {
            app.client.dispatch(Action::CancelCompose);
            Task::batch([app.sync(), refocus(app)])
        }
        Event::TogglePing => {
            app.client
                .dispatch(Action::ToggleReplyPing { aside: false });
            Task::batch([app.sync(), refocus(app)])
        }
        Event::ThreadFromReply(item) => {
            app.client.dispatch(Action::CancelCompose);
            app.client.dispatch(Action::NewThread {
                message: Some(item),
                from: backcord_core::application::ThreadFrom::Message,
            });
            app.sync()
        }
        Event::Answer(accept) => {
            app.client.dispatch(Action::AnswerRequest(accept));
            Task::batch([app.sync(), refocus(app)])
        }
        Event::ChangeThread(room, choice) => {
            app.client.dispatch(Action::ChangeThread { room, choice });
            app.sync()
        }
        Event::Plus => {
            // Better Upload Button, in Plugins: the files at once.
            if app.layout.prefs.better_upload.unwrap_or(false) && composer_look(app.ctx()).attach {
                return crate::uploads::attach(app);
            }
            plus(app)
        }
        // Better Upload Button's right click: the menu, where there is one.
        Event::PlusMenu => {
            if plus_has_menu(app, &composer_look(app.ctx())) {
                plus(app)
            } else {
                Task::none()
            }
        }
        Event::Predict(word) => crate::predict::choose(app, &word),
        Event::ChatButton(name) => {
            if let Some(put) = crate::saved_replies::button(app, &name) {
                return put;
            }
            if let Some(room) = app.client.state().selected.clone() {
                app.client.dispatch(Action::ReplyFromNotification {
                    room,
                    text: format!("/{name}"),
                });
            }
            app.sync()
        }
        Event::CancelEdit => {
            app.client.dispatch(Action::CancelEdit);
            Task::batch([app.sync(), operation::focus(COMPOSER)])
        }
        Event::SaveEdit => crate::edit::save_edit(app),
        Event::EditEmoji => crate::picker::open_picker(app, Target::Edit, Tab::Emoji),
        Event::EditFile(at) => {
            app.client.dispatch(Action::ToggleEditFile(at));
            app.sync()
        }
        Event::Retry(item) => {
            app.client.dispatch(Action::Retry(item));
            app.sync()
        }
        Event::CancelSend(item) => {
            app.client.dispatch(Action::CancelSend(item));
            app.sync()
        }
        Event::TakeBack(item) => {
            app.client.dispatch(Action::TakeBack(item));
            let focus = refocus(app);
            Task::batch([app.sync(), focus])
        }
        Event::Unsent(event) => crate::unsent::update(app, event),
        Event::Dismiss(item) => {
            app.client.dispatch(Action::DismissEphemeral(item));
            app.sync()
        }
        Event::Uploads(event) => crate::uploads::update(app, event),
        Event::CommandOption(which, index) => {
            app.composer.writing_last = which;
            crate::suggest::turn_to(app, which);
            let focused = crate::commands::focus_option(app, which, index);
            Task::batch([focused, operation::focus(crate::thread::field_id(which))])
        }
        Event::CommandFile(which, index) => {
            app.composer.writing_last = which;
            crate::commands::command_file(app, which, index)
        }
        Event::CommandFileChosen(command, index, value) => {
            crate::uploads::option_file(app, &command, index, value)
        }
        Event::CommandsScrolled(offset) => crate::commands::scrolled(app, offset),
        Event::CommandPointer(at) => {
            crate::commands::pointed(app, at);
            Task::none()
        }
        Event::CommandSection(at) => {
            let field = crate::thread::field_id(app.composer.suggest.field);
            let goes = crate::commands::to_section(app, at);
            Task::batch([goes, operation::focus(field)])
        }
        Event::Voice(event) => crate::voice_note::update(app, event),
        Event::SlowTick => {
            let now = std::time::Instant::now();
            app.composer.slow_until.retain(|(_, until)| *until > now);
            Task::none()
        }
        Event::TooLong(upload) => {
            app.composer.too_long = None;
            if upload {
                return upload_draft_as_file(app);
            }
            refocus(app)
        }
    }
}

/// Discord's limit on the open channel's messages: 2,000 characters, 4,000
/// with Nitro; none elsewhere.
fn draft_limit(app: &App) -> Option<usize> {
    let room = app.client.state().selected.as_deref()?;
    app.client.app.message_limit(room)
}

/// The draft goes as message.txt with the next message, as Discord's
/// "Upload your message as a file" and "Upload as File" send it, and the
/// composer empties; it stays when the file can't go, and the core says
/// why.
pub fn upload_draft_as_file(app: &mut App) -> Task<Message> {
    let text = app.client.state().draft().to_owned();
    if text.trim().is_empty() {
        return Task::none();
    }
    stage_text(app, &text, true)
}

/// `text` written to message.txt in a folder of its own in the system's
/// temporary folder and staged; with `empties`, the composer empties once
/// it's staged.
fn stage_text(app: &mut App, text: &str, empties: bool) -> Task<Message> {
    let path = match text_file(text) {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!(%error, "could not write a long message to a file");
            let why = backcord_iced_kit::i18n::t(format!("Couldn't save the file: {error}"));
            app.client.dispatch(Action::Notice(why));
            return Task::batch([app.sync(), refocus(app)]);
        }
    };
    let before = app.client.state().staged().len();
    app.client.dispatch(Action::Stage(vec![path]));
    if empties && app.client.state().staged().len() > before {
        replace_text(app, Writing::Draft, String::new(), 0);
        app.composer.suggest.clear(&mut app.client);
    }
    Task::batch([app.sync(), refocus(app)])
}

/// How long a long message's file is kept, for its upload.
const TEXT_FILE_KEPT: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The folder of the temporary folder long messages' files are in.
pub(crate) const TEXT_FILES: &str = "backcord-text-files";

/// Writes `text` to [`TEXT_FILE`] in a new folder of the system's
/// temporary folder, and has those older than [`TEXT_FILE_KEPT`] deleted.
/// Written at once: what's typed next must find the draft gone to it.
fn text_file(text: &str) -> std::io::Result<std::path::PathBuf> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let all = std::env::temp_dir().join(TEXT_FILES);
    let folder = all.join(stamp.to_string());
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(TEXT_FILE);
    std::fs::write(&path, text)?;
    backcord_core::backcord_discord::threads::on_its_own("backcord-tidy-texts", move || {
        tidy_text_files(&all, stamp);
    });
    Ok(path)
}

/// Deletes the folders of `all` older than [`TEXT_FILE_KEPT`] at `now`, in
/// nanoseconds: each is named after the time it was made.
fn tidy_text_files(all: &std::path::Path, now: u128) {
    for old in std::fs::read_dir(all).into_iter().flatten().flatten() {
        if old
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u128>().ok())
            .is_some_and(|made| now.saturating_sub(made) > TEXT_FILE_KEPT.as_nanos())
        {
            std::fs::remove_dir_all(old.path()).ok();
        }
    }
}

/// The keys go back to the field being written in: the edit while one
/// is open, else the composer; not while a screen or a dialog covers it,
/// which keeps the keys, as after a member's profile from Members or an
/// answer given over Settings.
pub fn refocus(app: &App) -> Task<Message> {
    // A server's or a channel's settings keep them, over the viewer too.
    if app.server_screen.is_open() || app.channel_screen.is_open() {
        return Task::none();
    }
    // The picture viewer and a video full screen keep them from the
    // fields under them.
    if app.client.state().viewer.is_some() || app.playback.clip_full {
        return operation::focus(crate::app::NOBODY);
    }
    // Any other screen or dialog over the window keeps the keys itself.
    if app.dialog_holds_keys() {
        return Task::none();
    }
    // A popover's field, while it's open.
    if app.client.state().thread_list().is_some() {
        return operation::focus(crate::header_popovers::THREADS_SEARCH);
    }
    if crate::header_popovers::popover_open(app) {
        return operation::focus(crate::header_popovers::PEOPLE_FIELD);
    }
    operation::focus(if app.composer.editing.is_some() {
        EDIT
    } else if writing_aside(app) {
        crate::thread::COMPOSER
    } else if app.client.state().new_post().is_some() {
        // A forum has no composer: its New Post's body has the keys.
        crate::forum::BODY
    } else {
        COMPOSER
    })
}

/// A key nothing took: one that writes goes on the end of the composer
/// written in last (the thread beside's or the channel's), which takes the
/// keys, as Discord's window sends typing anywhere to its composer; Tab
/// only gives it the keys. Ctrl+V pastes there as the composer's own does,
/// at its caret, as Discord's window hands a paste with no field focused
/// to its composer (`GLOBAL_CLIPBOARD_PASTE`). Not under a card or a
/// popup, nor push to talk's own key in a call; stepping through the
/// messages, only letters, digits and Ctrl+V leave them. What's written
/// is the system's `text` for the key, so Shift and Caps Lock count.
pub fn type_anywhere(
    app: &mut App,
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    text: Option<&str>,
) -> Task<Message> {
    let typed = field::Typed::of(key, modifiers, text);
    let tab = *key == keyboard::Key::Named(keyboard::key::Named::Tab)
        && !modifiers.command()
        && !modifiers.alt();
    // The key as the layout has it unmodified, so Shift or Caps Lock too.
    let pastes =
        modifiers.command() && !modifiers.alt() && key.as_ref() == keyboard::Key::Character("v");
    if (typed.is_none() && !tab && !pastes) || composer_covered(app) {
        return Task::none();
    }
    if app.keyed.is_some() {
        let letters = matches!(&typed, Some(field::Typed::Text(text))
            if text.chars().all(char::is_alphanumeric));
        if !letters && !pastes {
            return Task::none();
        }
        crate::timeline::keys::leave_messages(app);
    }
    // Holding the key to talk shouldn't also write it: only that key, by
    // where it is, while it sends.
    let voice = &app.client.state().voice;
    if app.talk_pressed && voice.active() && !voice.muted {
        return Task::none();
    }
    let (which, field) = if writing_aside(app) {
        let Some(aside) = &app.aside else {
            return Task::none();
        };
        if !app.client.state().can_write_in(&aside.room) {
            return Task::none();
        }
        (Writing::Aside, crate::thread::COMPOSER)
    } else {
        if !composer_look(app.ctx()).enabled || app.composer.editing.is_some() {
            return Task::none();
        }
        (Writing::Draft, COMPOSER)
    };
    if pastes {
        return Task::batch([paste(app, which), operation::focus(field)]);
    }
    if let Some(typed) = typed {
        let draft = writing(app.ctx(), which);
        draft.type_at_end(&typed);
        let (text, caret) = (draft.text(), draft.caret());
        edited(app, which, text, caret);
    }
    operation::focus(field)
}

/// Something over the window that keys typed with nothing focused
/// aren't for: a card, a popup, the picker or a full view.
pub(crate) fn composer_covered(app: &App) -> bool {
    let state = app.client.state();
    app.profiles.card.is_some()
        || app.profiles.shown.is_some()
        || app.cards.server.is_some()
        || app.cards.expression.is_some()
        || state.role.is_some()
        || app.win.picker.is_open()
        || app.call.popup.is_some()
        || app.playback.clip_full
        || crate::call::stage::full_shown(app)
        || app.inbox.is_some()
        || state.select_menu.is_some()
        || state.forwarding.is_some()
        || state.viewer.is_some()
}

/// The thread beside the channel's composer was written in last, and
/// shows: keys typed anywhere go to it, and Escape cancels its reply.
pub fn writing_aside(app: &App) -> bool {
    app.composer.writing_last == Writing::Aside
        && app.aside.is_some()
        && crate::thread::aside_shown(app)
}

fn field_event(app: &mut App, which: Writing, event: field::Event) -> Task<Message> {
    // The keys come back to the composer written in last: the thread's
    // or the channel's.
    if matches!(which, Writing::Draft | Writing::Aside) {
        app.composer.writing_last = which;
    }
    match event {
        field::Event::Edited(text, caret) => {
            edited(app, which, text, caret);
            // Other words, another list: its first row is lit, and shows.
            if crate::commands::command_list(app.ctx(), which).is_some() {
                app.composer.suggest.set_index(0);
                if app.composer.suggest.command_offset > 0.0 {
                    return crate::commands::list_to_top(app);
                }
            }
            Task::none()
        }
        field::Event::Moved(caret) => {
            let text = writing(app.ctx(), which).text();
            crate::suggest::caret_moved(app, which, &text, caret);
            Task::none()
        }
        field::Event::Send => match which {
            Writing::Draft => send(app),
            Writing::Edit => crate::edit::save_edit(app),
            Writing::Aside => crate::thread::update(app, crate::thread::Event::Send),
            Writing::NewThread => crate::thread::update(app, crate::thread::Event::Create),
            Writing::NewPost => crate::forum::update(app, crate::forum::Event::Create),
        },
        field::Event::Step(step) => {
            let count = crate::suggest::suggestion_count(app);
            if crate::commands::waits(app.ctx(), which) {
                app.composer.suggest.begin(step, count);
            } else {
                app.composer.suggest.step(step, count);
            }
            crate::app::focus::tell_lit(|| crate::suggest::lit_words(app));
            if crate::commands::command_list(app.ctx(), which).is_some() {
                let lit = app.composer.suggest.lit(count);
                return crate::commands::keep_lit_in_view(app, lit);
            }
            Task::none()
        }
        field::Event::Choose => crate::suggest::choose_suggestion(app, which),
        field::Event::Escape => {
            if crate::suggest::dismiss_suggestions(app) {
                // Closing the options to add, what was typed to find one goes
                // with them.
                return if matches!(which, Writing::Draft | Writing::Aside) {
                    app.sync()
                } else {
                    Task::none()
                };
            }
            // With no list over it, Escape stops writing a command and
            // empties the composer.
            if crate::commands::close_command(app, which, false) {
                return app.sync();
            }
            // Under a server's or a channel's settings, Escape is
            // theirs: it comes to them as a key.
            if app.server_screen.is_open() || app.channel_screen.is_open() {
                return Task::none();
            }
            // Escape in the thread's composer cancels its reply first.
            if which == Writing::Aside && app.client.state().aside_compose().is_some() {
                return crate::thread::update(app, crate::thread::Event::CancelReply);
            }
            if matches!(
                which,
                Writing::Aside | Writing::NewThread | Writing::NewPost
            ) {
                return app.escape();
            }
            // Escape in the edit's field ends the edit.
            if which == Writing::Edit {
                app.client.dispatch(Action::CancelEdit);
                return Task::batch([app.sync(), operation::focus(COMPOSER)]);
            }
            app.escape()
        }
        field::Event::Emoji => match which {
            Writing::Draft => crate::picker::open_picker(app, Target::Composer, Tab::Emoji),
            Writing::Edit => crate::picker::open_picker(app, Target::Edit, Tab::Emoji),
            _ => Task::none(),
        },
        // Ctrl+G opens the GIFs, as Discord's; again, it closes them.
        field::Event::Gifs if which == Writing::Draft && app.client.state().can_pick_gifs() => {
            crate::picker::open_picker(app, Target::Composer, Tab::Gifs)
        }
        field::Event::Gifs => Task::none(),
        field::Event::Menu(at) => {
            let row = MenuRow::new;
            // A misspelled word's suggestions first, and Spellcheck last.
            let (mut rows, spelling) = crate::spelling::menu_rows(app, which);
            let start = rows.len();
            if writing(app.ctx(), which).selection().is_some() {
                rows.push(row(
                    MenuAct::Field(which, MenuEdit::Cut),
                    backcord_iced_kit::i18n::tr("Cut"),
                    Icon::Scissors,
                ));
                rows.push(row(
                    MenuAct::Field(which, MenuEdit::Copy),
                    backcord_iced_kit::i18n::tr("Copy"),
                    Icon::Copy,
                ));
            }
            rows.push(row(
                MenuAct::Field(which, MenuEdit::Paste),
                backcord_iced_kit::i18n::tr("Paste"),
                Icon::Paste,
            ));
            rows.push(row(
                MenuAct::Field(which, MenuEdit::PastePlain),
                backcord_iced_kit::i18n::tr("Paste as Plain Text"),
                Icon::Paste,
            ));
            rows.push(row(
                MenuAct::Field(which, MenuEdit::SelectAll),
                backcord_iced_kit::i18n::tr("Select All"),
                Icon::TextSelect,
            ));
            if let Some(cut) = rows.get_mut(start).filter(|_| start > 0) {
                cut.separated = true;
            }
            rows.extend(spelling);
            app.win.menu = Some(Menu::new(at, rows).width(crate::menus::FIELD_WIDTH));
            operation::focus(NOBODY)
        }
        // Up in an empty composer edits the last message of one's own: the
        // core's rule, which leaves Up to a command being written.
        field::Event::UpFromEmpty => {
            if which != Writing::Draft {
                return Task::none();
            }
            app.client.dispatch(Action::EditLast);
            crate::edit::take_edit(app)
        }
        field::Event::UpToMessages => crate::timeline::keys::step_into_messages(app),
        field::Event::Paste => paste(app, which),
        field::Event::PastePlain => paste_plain(which),
        field::Event::Format(format) => {
            crate::format::format_writing(app, which, crate::format::key_style(format))
        }
        field::Event::Focus(focused) => {
            if which == Writing::Draft {
                app.composer.focused = focused;
            }
            if focused {
                crate::suggest::turn_to(app, which);
                crate::timeline::keys::leave_messages(app);
            }
            Task::none()
        }
        field::Event::Tab(back) => match crate::saved_replies::tab(app, which, back) {
            Some(goes) => goes,
            None => crate::commands::command_tab(app, which, back),
        },
        field::Event::Past(back) => crate::commands::command_past(app, which, back),
        field::Event::BackFromEmpty => {
            if crate::commands::close_command(app, which, true) {
                return app.sync();
            }
            Task::none()
        }
    }
}

/// Ctrl+V and the menu's Paste: in the composer, files copied in a file
/// manager or a picture go with the message, and otherwise the text is
/// pasted; the edit's field takes text alone. The clipboard is read for
/// files even with the message full, so the core says why they can't go;
/// where files never go (the preview, a channel not to write in), it's
/// the text that is pasted.
fn paste(app: &App, which: Writing) -> Task<Message> {
    use crate::uploads::Event as Uploads;
    let state = app.client.state();
    let full =
        |staged: &[backcord_core::chat::Staged]| staged.len() >= backcord_core::chat::MAX_FILES;
    let files_go = match which {
        Writing::Draft => state.can_attach() || full(state.staged()),
        Writing::Aside => state.aside_can_attach() || full(state.aside_staged()),
        _ => false,
    };
    let aside = which == Writing::Aside;
    if files_go
        && let Some(room) = crate::uploads::room_of(app, aside)
        && let Some(read) = crate::desktop::desktop().paste_reader()
    {
        return Task::perform(
            async move { tokio::task::spawn_blocking(read).await.ok().flatten() },
            move |pasted| {
                let (files, preview) = match pasted {
                    Some(pasted) => (Some(pasted.files), pasted.preview),
                    None => (None, None),
                };
                let paste = if aside {
                    Uploads::ClipboardAside(room, files)
                } else {
                    Uploads::Clipboard(room, files)
                };
                Message::Write(Event::Uploads(match preview {
                    Some(preview) => Uploads::Previewed(preview, Box::new(paste)),
                    None => paste,
                }))
            },
        );
    }
    iced::clipboard::read().map(move |text| Message::Write(Event::Pasted(which, text, false)))
}

/// Ctrl+Shift+V and the menu's Paste as Plain Text, as Discord's: the
/// clipboard's text alone, never its files or picture, and a long text
/// stays text.
fn paste_plain(which: Writing) -> Task<Message> {
    iced::clipboard::read().map(move |text| Message::Write(Event::Pasted(which, text, true)))
}

/// Whether the + has a menu, not only the file dialog: Discord's (threads,
/// polls), or a row a setting or plugin adds.
fn plus_has_menu(app: &App, look: &Look) -> bool {
    let prefs = &app.layout.prefs;
    look.plus
        || crate::voice_note::offers_file(app)
        || look.count.is_some_and(Count::over)
        || crate::anonli::ready(prefs)
        || prefs.file_hosts.unwrap_or(false)
        || crate::compose_extras::has_rows(prefs, app.client.state())
        || !crate::writing_extras::composer_rows(app).is_empty()
        || !crate::game_mentions::composer_rows(app).is_empty()
}

/// The + opens Discord's menu where threads or polls can start, and the
/// file dialog elsewhere.
fn plus(app: &mut App) -> Task<Message> {
    let look = composer_look(app.ctx());
    let too_long = look.count.is_some_and(Count::over);
    let anonli = crate::anonli::ready(&app.layout.prefs);
    let file_hosts = app.layout.prefs.file_hosts.unwrap_or(false);
    // A voice message from a sound file, where one may be sent.
    let voice_file = crate::voice_note::offers_file(app);
    if !plus_has_menu(app, &look) {
        return crate::uploads::attach(app);
    }
    let mut rows = vec![MenuRow {
        disabled: !look.attach,
        subtitle: look.disabled.attachments.then(|| {
            backcord_iced_kit::i18n::tr(backcord_core::application::Disabled::ATTACHMENTS).into()
        }),
        check: crate::controls::Check::None,
        ..MenuRow::new(
            MenuAct::Upload,
            backcord_iced_kit::i18n::tr("Upload a File"),
            Icon::File,
        )
    }];
    // Anon.li Drop, in Settings › Security.
    if anonli {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::AnonLi,
                backcord_iced_kit::i18n::tr("Upload with Anon.li Drop"),
                Icon::Lock,
            )
        });
    }
    // External Upload, in Plugins.
    if file_hosts {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            label: crate::file_hosts::label(&app.layout.prefs).into(),
            ..MenuRow::new(MenuAct::FileHost, "", Icon::Link)
        });
    }
    if voice_file {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::VoiceFile,
                backcord_iced_kit::i18n::tr("Send a sound file as a voice message"),
                Icon::Mic,
            )
        });
    }
    // Past the limit, Discord's menu offers the text as a file.
    if too_long && look.attach {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::UploadText,
                backcord_iced_kit::i18n::tr("Upload your message as a file"),
                Icon::File,
            )
        });
    }
    if app.client.app.can_start_threads() {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::NewThread,
                backcord_iced_kit::i18n::tr("Create Thread"),
                Icon::Thread,
            )
        });
    }
    if app.client.app.can_create_polls() {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::NewPoll,
                backcord_iced_kit::i18n::tr("Create Poll"),
                Icon::ChartBar,
            )
        });
    }
    // While this account's Spotify plays, as Discord's menu offers it.
    if app.client.app.can_invite_to_listen_along() {
        rows.push(MenuRow {
            disabled: false,
            subtitle: None,
            check: crate::controls::Check::None,
            ..MenuRow::new(
                MenuAct::InviteListenAlong,
                backcord_iced_kit::i18n::tr("Invite to Listen Along"),
                Icon::Headphones,
            )
        });
    }
    // Discord's Use Apps: the same launcher as the Apps button's.
    if look.enabled && crate::app_launcher::offered(app.ctx()) {
        rows.push(MenuRow::new(
            MenuAct::UseApps,
            backcord_iced_kit::i18n::tr("Use Apps"),
            Icon::Slash,
        ));
    }
    rows.extend(crate::writing_extras::composer_rows(app));
    rows.extend(crate::compose_extras::composer_rows(app));
    rows.extend(crate::game_mentions::composer_rows(app));
    let at = iced::Point::new(
        crate::conversation::chat_left(app) + GUTTER + 10.0,
        composer_top(app) - 8.0,
    );
    app.win.menu = Some(Menu::new(at, rows).anchor(crate::widgets::Anchor::Bottom));
    operation::focus(NOBODY)
}

/// What a dice roll sends, in Discord's words.
pub fn dice_message(roll: backcord_core::dice::Roll) -> String {
    let backcord_core::dice::Roll {
        count,
        sides,
        total,
    } = roll;
    if count == 1 {
        backcord_iced_kit::i18n::t(format!("I rolled a D{sides} and got **{total}**!"))
    } else {
        backcord_iced_kit::i18n::t(format!("I rolled {count} D{sides} and got **{total}**!"))
    }
}

/// Enter: the draft sent. The core empties the draft once the message is
/// sent; `sync` follows it.
pub(crate) fn send(app: &mut App) -> Task<Message> {
    if app.client.state().selected.is_none() {
        return Task::none();
    }
    // A custom plug-in's command runs here, or from a chat window in the
    // main one, and goes nowhere.
    let typed = app.composer.draft.text();
    if typed.starts_with('/')
        && let Some(room) = app.client.state().selected.clone()
        && let Some(ran) = crate::chatwin::run_command(&typed, &room)
    {
        if !ran {
            app.client.app.state.notice = Some(
                backcord_iced_kit::i18n::tr(
                    "BACKCORD's main window couldn't be asked to run that command.",
                )
                .to_owned(),
            );
            return app.sync();
        }
        app.composer.draft.reset("");
        app.client.dispatch(Action::SetDraft(String::new()));
        app.composer.suggest.clear(&mut app.client);
        return app.sync();
    }
    if let Some(task) = crate::commands::command_enter(app, Writing::Draft) {
        return task;
    }
    if let Some(task) = crate::saved_replies::enter(app, Writing::Draft) {
        return task;
    }
    let commanding = app.client.state().command_draft().is_some();
    // Sticker Preview: the sticker waiting goes first.
    if !commanding && let Some(sent) = crate::chat_extras::enter(app) {
        return sent;
    }
    if !commanding {
        let mut text = app.composer.draft.text();
        // Discord's dice roll goes as an ordinary message saying what
        // came up, in the window's language as Discord's client writes it.
        let discord = app
            .client
            .state()
            .selected_room()
            .is_some_and(|room| room.network == Network::Discord);
        // Text to Speech File: /wav's text becomes a .wav waiting to go.
        if let Some(spoken) = crate::reply_extras::speech(app, &text) {
            return spoken;
        }
        // GIF Roulette: /gifroulette becomes one of the favourite GIFs;
        // with none to send yet, it stays written.
        if discord && crate::view_extras::roulette(app, &mut text) {
            return Task::none();
        }
        // Fun Commands: the text rewritten, or Chinese Whispers waited for.
        if discord && let Some(waits) = crate::fun::rewrite(app, &mut text) {
            return waits;
        }
        // Fake Messages' commands, done here, and Image Commands'.
        if discord && let Some(done) = crate::image_extras::enter(app, &mut text) {
            return done;
        }
        // User Embeds and Animated Messages: their commands rewritten.
        if discord {
            crate::chat_extras::rewrite(app, &mut text);
        }
        // Colour Text: `/color red …` as the ansi block that shows it.
        if discord
            && text.trim_start().starts_with('/')
            && crate::text_extras::config().colour_text
            && let Some(coloured) = crate::text_extras::coloured(&text)
        {
            text = coloured;
        }
        if discord && let Some((count, sides)) = backcord_core::dice::asked(&text) {
            text = dice_message(backcord_core::dice::roll(count, sides));
        } else if let Some(waits) = crate::translate::held(app, &mut text) {
            // Translate before sending: its translation shows first.
            return waits;
        }
        // A slowmode still counting down holds the message as written: what
        // follows would leave its signature in the draft.
        let held = app
            .client
            .state()
            .selected_room()
            .filter(|room| room.slowmode > 0)
            .is_some_and(|room| app.composer.cooling(&room.id).is_some());
        if held && !backcord_core::extras::send_queue() {
            return Task::none();
        }
        // Sent From My Uname's signature, under what goes.
        if discord {
            crate::fun::sign(app, &mut text);
            // Animated Messages: its message as it goes.
            crate::chat_extras::going(app, &text);
        }
        // Keyboard Sounds: Enter's.
        crate::fun::pressed(app, backcord_core::fun_sounds::Key::Enter);
        app.client.dispatch(Action::SetDraft(text));
        // Past Discord's limit without Split Long Messages: Discord's
        // "Your message is too long.", which offers it as a file.
        let length = app.client.state().draft().chars().count();
        if !backcord_core::extras::split_long()
            && let Some(limit) = draft_limit(app).filter(|limit| length > *limit)
        {
            // Long Messages as Files: it goes as message.txt at once.
            if backcord_core::extras::long_as_file() && app.client.state().can_attach() {
                let text = app.client.state().draft().to_owned();
                return stage_text(app, &text, true);
            }
            app.composer.too_long = Some((length, limit));
            return operation::focus(NOBODY);
        }
    }
    send_gated(app, commanding, crate::sendguard::Passed::default())
}

/// What Enter sends, ready to go: past Secret Guard's and Confirm Mass
/// Mentions' questions (`sendguard.rs`), unless `passed` says they were
/// answered, it goes, or Undo Send holds it.
pub(crate) fn send_gated(
    app: &mut App,
    commanding: bool,
    passed: crate::sendguard::Passed,
) -> Task<Message> {
    if !commanding
        && let Some(asks) = crate::sendguard::gate(app, crate::sendguard::Target::Draft, passed)
    {
        return asks;
    }
    // Timed Messages: the message this sends goes after its time.
    let timed = (!commanding && app.composer.timed)
        .then(backcord_core::extras::timed_messages)
        .flatten()
        .and_then(|after| {
            let room = app.client.state().selected.as_deref()?;
            let (_, channel) = backcord_core::discord::parse_room(room)?;
            Some((channel.to_owned(), after))
        });
    let idle = app.client.state().sending.is_none();
    // A slowmode this account waits out: nothing goes until its countdown
    // ends, as Discord's composer holds it, and a message sent starts it.
    let slowed = app
        .client
        .state()
        .selected_room()
        .filter(|room| room.slowmode > 0 && !commanding)
        .map(|room| (room.id.clone(), room.slowmode));
    // With Send Queue it goes in the queue, held until the countdown ends.
    let hold = slowed
        .as_ref()
        .and_then(|(room, _)| app.composer.cooling(room));
    if hold.is_some() && !backcord_core::extras::send_queue() {
        return Task::none();
    }
    // Double Send Guard and Wrong Channel Guard, in Plugins: before the list
    // moves, as what's read stays while they ask.
    if !commanding && let Some(asks) = crate::chat_extras::gate(app, passed) {
        return asks;
    }
    // Sending goes to the newest message, as Discord does, so the sent
    // one shows; from a window of older messages, once the newest have
    // replaced it.
    let mut to_end = Task::none();
    if app.client.state().can_send() {
        if app.client.state().detached {
            app.timeline.latest_due = true;
        } else {
            to_end = crate::timeline::scroll::go_to_end(app);
        }
    }
    // Undo Send, in Plugins: the message waits under its bar.
    let held = if commanding {
        None
    } else {
        crate::sendguard::hold(app, timed.as_ref().map(|(_, after)| *after), false)
    };
    match held {
        Some(true) => {
            app.composer.suggest.clear(&mut app.client);
            return Task::batch([to_end, app.sync()]);
        }
        Some(false) => {}
        None => app.client.dispatch(match hold {
            Some(left) => Action::SendHeld(std::time::SystemTime::now() + left),
            None => Action::Send,
        }),
    }
    // Each part of a message that went is timed. Enter that sent nothing
    // used to arm the channel too, and its next message, not a timed one,
    // was deleted.
    if let Some((channel, after)) = &timed
        && idle
        && app.client.state().sending.is_some()
    {
        for _ in 0..app.client.app.parts_going() {
            backcord_core::extras::arm_timed(channel, *after, hold.unwrap_or_default());
        }
    }
    crate::composing::sent(app);
    crate::status_plugins::sent(app);
    crate::sound_extras::sent(app);
    if let Some((room, every)) = slowed
        && app.client.state().sending.as_deref() == Some(room.as_str())
    {
        // A held message starts the next countdown once it goes.
        let until = std::time::Instant::now()
            + hold.unwrap_or_default()
            + std::time::Duration::from_secs(every.into());
        app.composer
            .slow_until
            .retain(|(slowed, _)| *slowed != room);
        app.composer.slow_until.push((room, until));
    }
    app.composer.suggest.clear(&mut app.client);
    Task::batch([to_end, app.sync()])
}

/// A field's menu chose Cut, Copy, Paste or Select All.
pub fn field_menu(app: &mut App, which: Writing, edit: MenuEdit) -> Task<Message> {
    app.win.menu = None;
    let focus = operation::focus(crate::thread::field_id(which));
    if edit == MenuEdit::Paste {
        return Task::batch([focus, paste(app, which)]);
    }
    if edit == MenuEdit::PastePlain {
        return Task::batch([focus, paste_plain(which)]);
    }
    let draft = writing(app.ctx(), which);
    let copied = draft.act(edit, None);
    if edit == MenuEdit::Cut {
        let (text, caret) = (draft.text(), draft.caret());
        edited(app, which, text, caret);
    }
    match copied {
        Some(copied) => Task::batch([focus, iced::clipboard::write(copied)]),
        None => focus,
    }
}

/// A field's text changed: the core's draft or edit follows, and so do the
/// suggestions. A draft changed tells the room this account is typing (the
/// core's).
pub fn edited(app: &mut App, which: Writing, text: String, caret: usize) {
    let before =
        matches!(which, Writing::Draft).then(|| app.client.state().draft().chars().count());
    crate::fun::typed(app, before, &text, caret);
    // A custom emoji's name closed with its colon becomes the emoji.
    if text
        .get(..caret)
        .is_some_and(|before| before.ends_with(':'))
        && let Some((text, caret)) =
            backcord_core::emoji::typed(&text, caret, app.client.app.usable_emoji())
    {
        replace_text(app, which, text.clone(), caret);
        crate::suggest::caret_moved(app, which, &text, caret);
        return;
    }
    keep_text(app, which, text.clone());
    // The core may have kept something else: the field shows that.
    let kept = writing(app.ctx(), which).text();
    let caret = if kept == text {
        caret
    } else {
        writing(app.ctx(), which).caret()
    };
    crate::suggest::caret_moved(app, which, &kept, caret);
}

/// The core's draft or edit takes a field's text.
pub(crate) fn keep_text(app: &mut App, which: Writing, text: String) {
    crate::saved_replies::follow(app, which, &text);
    crate::table_paste::follow(app, which, &text);
    match which {
        Writing::Edit => app.client.dispatch(Action::SetEditText(text)),
        Writing::Draft if app.client.state().selected.is_some() => {
            app.client.dispatch(Action::SetDraft(text.clone()));
            app.composer.draft_known = app.client.state().draft().to_owned();
            // The core took the text as something else, as a command's
            // name and a space picks it: the field shows what it kept.
            if app.composer.draft_known != text {
                app.composer.draft.reset(&app.composer.draft_known);
            }
            refresh_preview(app);
            crate::predict::follow(app);
        }
        Writing::Draft => {}
        Writing::Aside => {
            app.client.dispatch(Action::SetAsideDraft(text.clone()));
            app.drafts.aside_known = app.client.state().aside_draft().to_owned();
            // As above: a command picked, its option shows.
            if app.drafts.aside_known != text {
                app.drafts.aside.reset(&app.drafts.aside_known);
            }
        }
        Writing::NewThread => {
            app.client.dispatch(Action::WriteNewThread {
                name: None,
                body: Some(text.clone()),
            });
            app.drafts.first_known = text;
        }
        Writing::NewPost => crate::forum::forum_body(app, text),
    }
}

/// Puts `text` in a field with the caret at `caret`, and in the core's
/// draft or edit with it.
pub fn replace_text(app: &mut App, which: Writing, text: String, caret: usize) {
    writing(app.ctx(), which).replace(&text, caret);
    keep_text(app, which, text);
}

/// An emoji's text goes in at the field's caret, or in place of what's
/// selected, as typing it would.
pub fn insert(app: &mut App, which: Writing, inserted: &str) {
    let draft = writing(app.ctx(), which);
    let text = draft.text();
    let at = draft.caret().min(text.len());
    let taken = draft.selected().unwrap_or(at..at);
    let text = format!("{}{inserted}{}", &text[..taken.start], &text[taken.end..]);
    let caret = taken.start + inserted.len();
    replace_text(app, which, text.clone(), caret);
    crate::suggest::caret_moved(app, which, &text, caret);
}

/// A composer button, kept [`BUTTON_INSET`] off the box's foot, so it stays
/// on the last line as the field grows.
fn lift<'a>(button: Element<'a, Message>) -> Element<'a, Message> {
    container(button)
        .padding(Padding::ZERO.bottom(BUTTON_INSET))
        .into()
}

/// This account's timeout in a server, ending at `until` (Unix
/// milliseconds): for how much longer, in whole minutes rounded up, and
/// until when, as the composer and the call's dock say it.
pub(crate) fn timed_out_line(until: u64, twelve_hour: bool) -> String {
    let minutes = until
        .saturating_sub(backcord_core::clock::now_ms())
        .div_ceil(60_000)
        .max(1);
    let (days, hours, rest) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let left = if days > 0 {
        format!("{days}d {hours}h {rest}m")
    } else if hours > 0 {
        format!("{hours}h {rest}m")
    } else {
        format!("{rest}m")
    };
    backcord_iced_kit::i18n::t(format!(
        "You're timed out in this server for {}, until {}.",
        left,
        crate::place_menus::until(until / 1000, twelve_hour)
    ))
}

/// What the composer shows for the open room.
pub fn composer_look(ctx: crate::ctx::Ctx<'_>) -> Look {
    let state = ctx.state;
    let room = state.selected_room();
    let discord = room.is_some_and(|room| room.network == Network::Discord);
    let enabled = state.room_ready
        && !state.busy
        && state.shows_text()
        && room.is_some_and(|room| {
            if discord {
                state.writable(room)
            } else {
                state.preview || room.encrypted
            }
        });
    let timed_out = room
        .and_then(|room| room.timed_out_until)
        .filter(|_| discord)
        .map(|until| timed_out_line(until, ctx.layout.prefs.twelve_hour_clock));
    let request = room.filter(|room| room.request).map(|room| {
        if !discord {
            backcord_iced_kit::i18n::t(format!("You're invited to {}", room.name))
        } else if room.category == backcord_core::discord::SPAM {
            backcord_iced_kit::i18n::t(format!("Discord thinks {} may be spam", room.name))
        } else {
            backcord_iced_kit::i18n::t(format!("{} wants to message you", room.name))
        }
    });
    let blocked = room
        .filter(|room| discord && !room.request && state.recipient_blocked(room))
        .and_then(|room| room.person.clone());
    let locked = timed_out.is_none()
        && !state.preview
        && discord
        && (blocked.is_some()
            || room.is_some_and(|room| !room.request && (room.read_only || room.locked)));
    let disabled = room
        .filter(|_| discord && enabled && !locked)
        .map(|room| ctx.app.disabled_in(&room.id))
        .unwrap_or_default();
    // Without Matrix everything is Discord, so the lines on encryption
    // say nothing new; what stops sending still shows.
    let discord_only = !cfg!(feature = "matrix");
    let hint = if room.is_none() {
        backcord_iced_kit::i18n::tr("Choose a DM or server channel to write a message.")
    } else if state.preview {
        ""
    } else if request.is_some() {
        if discord_only || !discord {
            ""
        } else {
            backcord_iced_kit::i18n::tr("Discord · not end-to-end encrypted.")
        }
    } else if let Some(timed_out) = &timed_out {
        timed_out
    } else if locked {
        ""
    } else if discord && !state.discord_online {
        backcord_iced_kit::i18n::tr("Discord is disconnected. BACKCORD is reconnecting.")
    } else if disabled.embeds && state.draft().contains("://") {
        // A link written where it won't unfurl.
        backcord_iced_kit::i18n::tr(backcord_core::application::Disabled::EMBEDS)
    } else if discord_only {
        ""
    } else if discord {
        backcord_iced_kit::i18n::tr(
            "Discord · not end-to-end encrypted. Enter to send, Shift+Enter for a new line.",
        )
    } else if !state.trusted {
        backcord_iced_kit::i18n::tr("Sending is locked until this device is verified.")
    } else if room.is_some_and(|room| room.encrypted) {
        backcord_iced_kit::i18n::tr(
            "End-to-end encrypted. Enter to send, Shift+Enter for a new line.",
        )
    } else {
        backcord_iced_kit::i18n::tr("Unencrypted room. Reading only in this build.")
    }
    .to_owned();
    // The counter, for any text: Discord's characters left near the limit
    // and past it, the length out of the limit before. A command being
    // written counts nothing but keeps its place, so the box doesn't move
    // as one is picked.
    let count = state
        .selected
        .as_deref()
        .filter(|_| enabled && !locked && request.is_none())
        .and_then(|room| ctx.app.message_limit(room))
        .map(|limit| Count {
            length: if state.command_draft().is_some() {
                0
            } else {
                state.draft().chars().count()
            },
            limit,
        });
    let slow = room
        .filter(|room| enabled && room.slowmode > 0)
        .map(|room| (room.slowmode, ctx.composer.cooling(&room.id)));
    Look {
        slow,
        queued: queued_in(&state.messages),
        enabled,
        locked,
        blocked,
        encrypted: room.is_some_and(|room| room.encrypted),
        hint,
        request,
        attach: state.can_attach() && !disabled.attachments,
        disabled,
        plus: ctx.app.can_start_threads()
            || ctx.app.can_create_polls()
            || ctx.app.can_invite_to_listen_along(),
        count,
    }
}

/// An icon button in `tint`, greyed without a message.
pub fn composer_button(
    ctx: crate::ctx::Ctx<'_>,
    icon: Icon,
    label: &'static str,
    glyph: u32,
    tint: iced::Color,
    message: Option<Message>,
) -> Element<'static, Message> {
    let tint = if message.is_some() {
        tint
    } else {
        faded(tint, 0.45)
    };
    let face = ctx.look.glyph(icon, glyph, tint).boxed(32);
    let face = button(face)
        .padding(0)
        .width(32)
        .height(32)
        .on_press_maybe(message.clone())
        .style(lit_style(None, ctx.look.theme.wash(0.1), 6.0));
    let face = crate::widgets::press::key_button(label, ctx.look.theme.text, 6.0, message, face);
    tooltip(
        face,
        controls::tip(ctx.look.theme, label),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let look = composer_look(ctx);
    // The bars over the box come and go (Word Suggestions' and Message
    // Preview's with the first letter typed), so they're a column of their
    // own: the box stays the same child, and its field keeps the keys.
    let mut compose = column![];
    let last = if let Some(title) = &look.request {
        request_bar(ctx, title)
    } else {
        if let Some((item, replies)) = ctx.app.thread_suggestion() {
            compose = compose.push(thread_suggestion(ctx, item, replies));
        }
        if let Some(reply) = reply_bar_info(ctx.state.compose()) {
            compose = compose.push(crate::widgets::come::appear(
                reply_bar(ctx, reply),
                crate::widgets::come::How::Rise(6.0),
            ));
        }
        if let Some(translation) = crate::translate::bar(ctx) {
            compose = compose.push(translation);
        }
        if let Some(unsent) = crate::unsent::bar(ctx) {
            compose = compose.push(unsent);
        }
        if let Some(room) = ctx.state.selected.as_deref()
            && let Some(held) = crate::sendguard::bar(ctx, room)
        {
            compose = compose.push(held);
        }
        if let Some(room) = ctx.state.selected.as_deref()
            && let Some(sticker) = crate::chat_extras::sticker_bar(ctx, room)
        {
            compose = compose.push(sticker);
        }
        if let Some(preview) = preview_bar(ctx) {
            compose = compose.push(preview);
        }
        // Word Suggestions: under the preview, over the field.
        if look.enabled
            && ctx.composer.editing.is_none()
            && let Some(words) = crate::predict::bar(ctx)
        {
            compose = compose.push(words);
        }
        // A moderator writes in a locked thread under Discord's notice; the
        // rest see it in the locked bar.
        if !look.locked
            && let Some(room) = ctx.state.selected.as_deref()
            && let Some(notice) = thread_notice(ctx, room)
        {
            compose = compose.push(notice);
        }
        if look.enabled
            && let Some(buttons) = chat_buttons(ctx)
        {
            compose = compose.push(buttons);
        }
        if let Some(person) = &look.blocked {
            blocked_bar(ctx, person)
        } else if look.locked {
            locked_bar(ctx)
        } else {
            composer_box(ctx, &look)
        }
    };
    // A column of their own too: an answer being written keeps the keys as
    // the bars over it come and go.
    let gathered = look.enabled.then(|| gathered_bars(ctx, Writing::Draft));
    let compose = column![compose, column(gathered), last];
    let foot: Element<'a, Message> = if !look.has_foot() {
        Space::new().height(GUTTER).into()
    } else {
        let muted = ctx.look.theme.muted;
        let mut line = row![].spacing(6).align_y(Alignment::Center);
        if look.encrypted {
            line = line.push(ctx.look.glyph(Icon::Lock, 12, muted));
        }
        line = line.push(
            container(text(look.hint).size(14).color(muted))
                .width(Length::Fill)
                .clip(true),
        );
        if let Some(count) = look.count.filter(|count| count.length > 0) {
            line = line.push(counter(ctx, count));
        }
        if let Some((count, until)) = look.queued {
            line = line.push(queue_mark(ctx, count, until));
        }
        if let Some((every, left)) = look.slow {
            line = line.push(slowmode(ctx, every, left));
        }
        container(line)
            .height(HINT)
            .padding(Padding::ZERO.left(4))
            .align_y(Alignment::Center)
            .into()
    };
    container(compose.push(foot))
        .padding(Padding::ZERO.left(GUTTER).right(GUTTER))
        .into()
}

/// Answer Tray's and Paste Tables' bars over the composer `which`.
pub(crate) fn gathered_bars<'a>(ctx: crate::ctx::Ctx<'a>, which: Writing) -> Element<'a, Message> {
    let mut bars = column![];
    if let Some(tray) = crate::answer_tray::bar(ctx, which) {
        bars = bars.push(tray);
    }
    if let Some(table) = crate::table_paste::bar(ctx, which) {
        bars = bars.push(table);
    }
    bars.into()
}

/// Discord's character counter: the characters left, and past the limit
/// how many too many, in red unless Split Long Messages sends it in parts:
/// a click then chooses where it's cut.
fn counter<'a>(ctx: crate::ctx::Ctx<'a>, count: Count) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let split = backcord_core::extras::split_long();
    let (ink, tip) = if !count.over() {
        (
            theme.muted,
            backcord_iced_kit::i18n::t(format!("{} characters remaining", count.remaining())),
        )
    } else if split {
        (
            theme.muted,
            backcord_iced_kit::i18n::tr(
                "Message is too long. It goes in parts: click to choose where it's cut.",
            )
            .to_owned(),
        )
    } else {
        (
            theme.danger_text,
            backcord_iced_kit::i18n::tr("Message is too long").to_owned(),
        )
    };
    // Far from the limit, the length out of it, as 12/2000.
    let shown = if count.length + COUNT_FROM < count.limit {
        format!("{}/{}", count.length, count.limit)
    } else {
        count.remaining().to_string()
    };
    let number = text(shown).size(12).font(BOLD).color(ink);
    // Past the limit, it opens the cuts (`split_cuts.rs`).
    let number: Element<'a, Message> = if count.over() && split {
        button(number)
            .padding(0)
            .style(controls::ink_style(ink, theme.text))
            .on_press(Message::SplitCuts(crate::split_cuts::Event::Open))
            .by_keys(tip.clone(), theme.text)
    } else {
        number.into()
    };
    tooltip(number, controls::tip(theme, tip), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// The messages Send Queue holds back among `messages`: how many, and
/// when the first goes.
pub fn queued_in(
    messages: &[std::sync::Arc<backcord_core::chat::ChatMessage>],
) -> Option<(usize, std::time::SystemTime)> {
    let untils = messages
        .iter()
        .filter_map(|message| match message.delivery {
            backcord_core::chat::Delivery::Queued(until) => Some(until),
            _ => None,
        });
    untils.fold(None, |found, until| match found {
        None => Some((1, until)),
        Some((count, first)) => Some((count + 1, first.min(until))),
    })
}

/// How long until `until`, as minutes and seconds: "0:41".
pub fn time_left(until: std::time::SystemTime) -> String {
    mm_ss(
        until
            .duration_since(std::time::SystemTime::now())
            .unwrap_or_default(),
    )
}

/// `left` as minutes and seconds, a part of a second as a whole one.
fn mm_ss(left: std::time::Duration) -> String {
    let secs = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// How long until `until`, which counts by itself with nothing built and
/// nothing else of the window drawn, `before` and `after` round it.
pub(crate) fn counting<'a>(
    until: std::time::SystemTime,
    before: String,
    after: String,
) -> crate::widgets::LiveText<'a> {
    crate::widgets::part_text(std::time::Duration::from_secs(1), move || {
        format!("{before}{}{after}", time_left(until))
    })
    .figures()
    .size(14)
}

/// Send Queue's mark: a clock, how many messages wait and how long until
/// the first goes; the tooltip says why.
fn queue_mark<'a>(
    ctx: crate::ctx::Ctx<'a>,
    count: usize,
    until: std::time::SystemTime,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = theme.muted;
    let queued = backcord_iced_kit::i18n::t(format!("{count} queued"));
    let counts = counting(until, format!("{queued} · "), String::new());
    tooltip(
        row![ctx.look.glyph(Icon::Clock, 14, ink), counts.color(ink),]
            .spacing(4)
            .align_y(Alignment::Center),
        controls::tip(
            theme,
            backcord_iced_kit::i18n::tr(
                "Discord asked BACKCORD to slow down. Queued messages go by themselves, in order.",
            ),
        ),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// When the first slowmode that holds this account back ends, if any does.
pub fn slowed_until(composer: &Composer) -> Option<std::time::Instant> {
    composer.slow_until.iter().map(|(_, until)| *until).min()
}

/// Discord's slowmode mark: a clock and "Slowmode is enabled.", or the
/// countdown until this account may send again, which counts by itself with
/// nothing built (`widgets::part_text`); the tooltip says how often members
/// may send.
pub(crate) fn slowmode<'a>(
    ctx: crate::ctx::Ctx<'a>,
    every: u32,
    left: Option<std::time::Duration>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    // With Send Queue, Enter during the countdown queues the message: the
    // mark says so before it's sent.
    let queue = left.is_some() && backcord_core::extras::send_queue();
    let ink = theme.muted;
    let words: Element<'a, Message> = match left {
        Some(left) => {
            let until = std::time::Instant::now() + left;
            let words = move || {
                // It's over at the message that takes it away: not 0:00 until
                // then.
                let left = until
                    .saturating_duration_since(std::time::Instant::now())
                    .max(std::time::Duration::from_millis(1));
                let time = mm_ss(left);
                if queue {
                    backcord_iced_kit::i18n::t(format!("Enter queues it · {time}"))
                } else {
                    time
                }
            };
            crate::widgets::part_text(std::time::Duration::from_secs(1), words)
                .size(14)
                .color(ink)
                .into()
        }
        None => text(backcord_iced_kit::i18n::tr("Slowmode is enabled."))
            .size(14)
            .color(ink)
            .wrapping(text::Wrapping::None)
            .into(),
    };
    let tip = if queue {
        format!(
            "{} {}",
            slowmode_description(every),
            backcord_iced_kit::i18n::tr(
                "With Send Queue, a message sent now waits and goes by itself when the slowmode ends."
            )
        )
    } else {
        slowmode_description(every)
    };
    tooltip(
        row![ctx.look.glyph(Icon::Clock, 14, ink), words]
            .spacing(4)
            .align_y(Alignment::Center),
        controls::tip(theme, tip),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Discord's description of a channel's slowmode of `every` seconds.
pub fn slowmode_description(every: u32) -> String {
    let (hours, minutes, seconds) = (every / 3600, every / 60 % 60, every % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(plural(hours, "{} hour", "{} hours"));
    }
    if minutes > 0 {
        parts.push(plural(minutes, "{} minute", "{} minutes"));
    }
    if seconds > 0 || parts.is_empty() {
        parts.push(plural(seconds, "{} second", "{} seconds"));
    }
    backcord_iced_kit::i18n::tf(
        "Slowmode is enabled. Members can send one message every {}.",
        &[parts.join(" ")],
    )
}

/// `count` in the table's words for one (`one`) or more (`many`).
fn plural(count: u32, one: &'static str, many: &'static str) -> String {
    backcord_iced_kit::i18n::tf(if count == 1 { one } else { many }, &[count.to_string()])
}

/// Discord's words: `Message @sam` in a DM, `Message #general` in a
/// channel, and a group's or thread's own name; each name as it is, as a
/// channel's ("games") may be a word of the table's.
pub(crate) fn message_to(header: &crate::header::Header) -> String {
    let line = match (header.direct, header.one_to_one, header.thread) {
        (true, true, _) => "Message @{}",
        (false, _, false) => "Message #{}",
        _ => "Message {}",
    };
    backcord_iced_kit::i18n::tf(line, std::slice::from_ref(&header.name))
}

/// The box with the field and its buttons, and the suggestions over it.
fn composer_box<'a>(ctx: crate::ctx::Ctx<'a>, look: &Look) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let header = ctx.header;
    let replying = ctx.state.compose().is_some();
    let placeholder = if replying {
        backcord_iced_kit::i18n::tr("Write a reply").to_owned()
    } else {
        message_to(header)
    };
    let command = crate::commands::command_line(ctx, Writing::Draft);
    let commanding = command.is_some();
    let placeholder =
        crate::commands::command_placeholder(ctx, Writing::Draft).unwrap_or(placeholder);
    // Terminal: the prompt before the field says where it goes.
    let placeholder = if crate::terminal::on(theme) && !replying && !commanding {
        String::new()
    } else {
        placeholder
    };
    // Ctrl+Enter answers a ringing call, unless it's what sends the draft.
    let sends = ctx.layout.prefs.compose_mode.unwrap_or(false) && !ctx.composer.draft.is_empty();
    let passes = crate::shortcuts::field_passes(ctx.state, sends);
    let field = Field::new(
        &ctx.composer.draft,
        Id::new(COMPOSER),
        placeholder,
        |event| Message::Write(Event::Field(Writing::Draft, event)),
        field::Colors {
            ground: iced::Color::TRANSPARENT,
            text: theme.text,
            placeholder: theme.placeholder,
            selection: theme.selection,
        },
    )
    .enabled(look.enabled)
    .markdown()
    .spelling(&ctx.composer.spelling, theme.danger)
    .passes(passes)
    .emoji(field_emoji(ctx, &ctx.composer.draft))
    .pastes()
    .suggesting(crate::suggest::suggesting(ctx, Writing::Draft))
    // Compose Mode, in Plugins: Enter breaks the line, Ctrl+Enter sends.
    .compose_mode(ctx.layout.prefs.compose_mode.unwrap_or(false))
    // Typing Settings' caret.
    .caret_look(crate::look_more::caret(&ctx.layout.prefs));
    let alone = (HEIGHT, Padding::from([PAD, 6.0]));
    let field = crate::commands::with_field(ctx, Writing::Draft, field, command, alone);
    // Terminal: endcord's prompt before the field, `[channel] > `.
    let lead: Element<'a, Message> = if crate::terminal::on(theme) {
        container(crate::terminal::words(
            crate::terminal::prompt(&header.name),
            15.0,
            theme.text,
        ))
        .padding(Padding::ZERO.top(PAD).left(6.0))
        .into()
    } else {
        Space::new().width(0).into()
    };
    let field = row![lead, field];
    // A tab's button is lit while its tab shows, the emoji's also while
    // the emoji picker alone is open over the composer.
    let shown = ctx
        .picker
        .filter(|picker| picker.target == Target::Composer)
        .map(|picker| picker.tab);
    let tint = |tab: Tab| {
        if shown == Some(tab) {
            theme.text
        } else {
            theme.secondary
        }
    };
    let plus = composer_button(
        ctx,
        Icon::Add,
        if look.plus {
            backcord_iced_kit::i18n::tr("More options")
        } else if look.disabled.attachments {
            backcord_iced_kit::i18n::tr(backcord_core::application::Disabled::ATTACHMENTS)
        } else {
            backcord_iced_kit::i18n::tr("Attach files")
        },
        27,
        theme.secondary,
        (look.attach || look.plus).then_some(Message::Write(Event::Plus)),
    );
    // Better Upload Button, in Plugins: a right click opens the menu.
    // Whether there is one (a setting's or plugin's row counts, as in a
    // DM) is asked when it's pressed.
    let plus: Element<'_, Message> = if ctx.layout.prefs.better_upload.unwrap_or(false) {
        iced::widget::mouse_area(plus)
            .on_right_press(Message::Write(Event::PlusMenu))
            .into()
    } else {
        plus
    };
    let opens = |tab: Tab| {
        look.enabled
            .then_some(Message::OpenPicker(Target::Composer, tab))
    };
    // As Discord's: the GIFs, the stickers, then the emoji, in one
    // picker, in a Discord room.
    let mut buttons = row![].spacing(6).align_y(Alignment::End);
    use backcord_core::tweaks::hides_chat_button as hidden;
    if look.enabled && !hidden("format") {
        buttons = buttons.push(lift(crate::format::button(
            ctx,
            crate::format::Target::Writing(Writing::Draft),
        )));
    }
    let state = ctx.state;
    // The GIFs and the stickers share one button: it opens the GIFs (the
    // stickers where there are no GIFs), its picker's tabs move between
    // them, and it's lit, and closes the picker, while either shows.
    let (gifs, stickers) = (state.can_pick_gifs(), state.can_pick_stickers());
    if (gifs || stickers) && !hidden("gifs") {
        let tab = match shown {
            Some(tab @ (Tab::Gifs | Tab::Stickers)) => tab,
            _ if gifs => Tab::Gifs,
            _ => Tab::Stickers,
        };
        let lit = matches!(shown, Some(Tab::Gifs | Tab::Stickers));
        buttons = buttons.push(lift(composer_button(
            ctx,
            if gifs { Icon::Gif } else { Icon::Sticker },
            if gifs && stickers {
                backcord_iced_kit::i18n::tr("Open GIF and sticker picker")
            } else if gifs {
                backcord_iced_kit::i18n::tr("Open GIF picker")
            } else {
                backcord_iced_kit::i18n::tr("Open sticker picker")
            },
            22,
            if lit { theme.text } else { theme.secondary },
            opens(tab),
        )));
    }
    // Stream Proof's button, on the chat bar.
    if crate::stream_proof::location(&ctx.layout.prefs, ctx.own_title_bar)
        == Some(crate::stream_proof::CHAT_BAR)
    {
        buttons = buttons.push(lift(composer_button(
            ctx,
            if ctx.stream_proof {
                Icon::EyeOff
            } else {
                Icon::Eye
            },
            if ctx.stream_proof {
                backcord_iced_kit::i18n::tr("Turn Stream Proof off")
            } else {
                backcord_iced_kit::i18n::tr("Turn Stream Proof on")
            },
            22,
            if ctx.stream_proof {
                theme.accent
            } else {
                theme.secondary
            },
            Some(Message::StreamProof(crate::stream_proof::Event::Toggle)),
        )));
    }
    // Invisible Chat's lock: a secret hidden in what's sent.
    if look.enabled && crate::look_more::invisible_on(&ctx.layout.prefs) {
        buttons = buttons.push(lift(composer_button(
            ctx,
            Icon::Lock,
            backcord_iced_kit::i18n::tr("Hide a Message"),
            22,
            theme.secondary,
            Some(crate::look_more::hide_message()),
        )));
    }
    // Timed Messages' clock: lit, what's sent is deleted after its time.
    if look.enabled && backcord_core::extras::timed_messages().is_some() {
        let lit = ctx.composer.timed;
        buttons = buttons.push(lift(composer_button(
            ctx,
            Icon::Clock,
            if lit {
                backcord_iced_kit::i18n::tr("Stop timing messages")
            } else {
                backcord_iced_kit::i18n::tr("Time messages: they delete themselves")
            },
            22,
            if lit { theme.accent } else { theme.secondary },
            Some(Message::Write(Event::ToggleTimed)),
        )));
    }
    // The App Launcher: the channel's apps' commands and its Activities.
    if look.enabled && crate::app_launcher::offered(ctx) && !hidden("apps") {
        buttons = buttons.push(lift(composer_button(
            ctx,
            Icon::Slash,
            backcord_iced_kit::i18n::tr("Apps"),
            22,
            if ctx.composer.launcher.is_some() {
                theme.text
            } else {
                theme.secondary
            },
            Some(Message::Launcher(crate::app_launcher::Event::Open)),
        )));
    }
    // Silent Message Toggle's bell and Scheduled Messages' calendar.
    for button in crate::composing::composer_buttons(ctx, look.enabled) {
        buttons = buttons.push(lift(button));
    }
    // Send Timestamps' button.
    if let Some(button) = crate::quick_tools::composer_button(ctx, look.enabled) {
        buttons = buttons.push(lift(button));
    }
    if let Some(mic) = crate::voice_note::button(ctx).filter(|_| !hidden("mic")) {
        buttons = buttons.push(lift(mic));
    }
    // Compact Compose: the buttons wait until the field has the keys or a
    // draft, or a picker of theirs is open; under the pointer they stay, as
    // a press on one takes the keys from the field before it's let go.
    let tweak = crate::settings::Tweak::CompactCompose.on(&ctx.layout.prefs);
    let compact = tweak
        && !ctx.composer.focused
        && !ctx.composer.pointed
        && shown.is_none()
        && ctx.composer.draft.text().is_empty();
    let emoji = if compact {
        row![]
    } else if hidden("emoji") {
        buttons
    } else {
        buttons.push(lift(composer_button(
            ctx,
            Icon::Smile,
            backcord_iced_kit::i18n::tr("Add an emoji"),
            22,
            tint(Tab::Emoji),
            opens(Tab::Emoji),
        )))
    };
    let emoji: Element<'a, Message> = if tweak && !compact {
        iced::widget::mouse_area(emoji)
            .on_enter(Message::Write(Event::Pointed(true)))
            .on_exit(Message::Write(Event::Pointed(false)))
            .into()
    } else {
        emoji.into()
    };
    let line: Element<'a, Message> = match crate::voice_note::bar(ctx) {
        Some(bar) => bar,
        None => row![lift(plus), field, emoji]
            .spacing(6)
            .align_y(Alignment::End)
            .padding(Padding::ZERO.left(10).right(8))
            .into(),
    };
    let ground = if look.enabled {
        theme.composer
    } else {
        theme.field
    };
    // Discord's outline: faint, and a notch lighter with the keys.
    let edge = if ctx.composer.focused {
        faded(theme.muted, 0.55)
    } else {
        theme.outline_field
    };
    let radius = if replying {
        corners([0.0, 0.0, 10.0, 10.0])
    } else {
        10.0.into()
    };
    // The files' tray comes and goes over the field: a column of its own,
    // so the field stays the same child and keeps the keys.
    let inside = column![column(crate::uploads::tray(ctx))];
    // The Terminal theme's box is drawn round the whole composer instead.
    let terminal = crate::terminal::on(theme);
    let frame = container(inside.push(line))
        .width(Length::Fill)
        .style(move |_| {
            if terminal {
                iced::widget::container::Style::default()
            } else {
                crate::style::outlined(ground, edge, radius)
            }
        });
    Popover::new(
        frame,
        crate::suggest::suggestions_view(ctx, Writing::Draft)
            .or_else(|| crate::commands::option_bar(ctx, Writing::Draft)),
        Side::Above,
    )
    .into()
}

/// Discord's suggestion over a reply that continues a long chain: a thread
/// would be easier to follow, and its Create Thread.
fn thread_suggestion<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    replies: usize,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    container(
        row![
            ctx.look.glyph(Icon::Thread, 16, theme.muted),
            crate::elide::elide(backcord_iced_kit::i18n::t(format!(
                "Want to make it easier to follow this chain of {replies} replies?"
            )))
            .size(14)
            .color(theme.secondary),
            button(
                text(backcord_iced_kit::i18n::tr("Create Thread"))
                    .size(14)
                    .font(BOLD)
                    .color(theme.accent),
            )
            .padding([4, 8])
            .on_press(Message::Write(Event::ThreadFromReply(item.to_owned())))
            .style(lit_style(None, theme.hover, 6.0))
            .by_keys(backcord_iced_kit::i18n::tr("Create Thread"), theme.text),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::ZERO.left(14).right(4))
    .height(BAR)
    .align_y(Alignment::Center)
    .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
    .into()
}

/// The bar over the field while replying: who to, the mention's toggle,
/// and the cancel.
fn reply_bar<'a>(ctx: crate::ctx::Ctx<'a>, reply: ReplyBar<'a>) -> Element<'a, Message> {
    reply_bar_for(
        ctx,
        reply,
        Message::Write(Event::TogglePing),
        Message::Write(Event::CancelReply),
    )
}

/// A reply's bar over a composer: who to, the mention's toggle
/// (`toggle`) and the cancel (`cancel`).
pub fn reply_bar_for<'a>(
    ctx: crate::ctx::Ctx<'a>,
    reply: ReplyBar<'a>,
    toggle: Message,
    cancel: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let ink = if reply.ping {
        theme.accent
    } else {
        theme.muted
    };
    let toggle = button(
        container(
            text(backcord_iced_kit::i18n::tr(if reply.ping {
                "@ On"
            } else {
                "@ Off"
            }))
            .size(14)
            .font(BOLD)
            .color(ink),
        )
        .center_y(Length::Fill),
    )
    .padding([0, 8])
    .height(28)
    .on_press(toggle)
    .style(lit_style(None, theme.hover, 6.0))
    .by_keys_as(
        backcord_iced_kit::i18n::tr("Mention the person you reply to"),
        crate::widgets::press::Role::Switch(reply.ping),
        theme.text,
        true,
    );
    let toggle = tooltip(
        container(toggle).height(28).align_y(Alignment::Center),
        controls::tip(
            theme,
            backcord_iced_kit::i18n::tr("Mention the person you reply to"),
        ),
        tooltip::Position::Top,
    )
    .gap(6);
    container(
        row![
            ctx.look.glyph(Icon::Reply, 16, theme.muted),
            container(ctx.inline_emoji_line(
                &[
                    backcord_iced_kit::i18n::tr("Replying to "),
                    reply.author,
                    ": "
                ],
                reply.body,
                reply.emoji,
                crate::markdown::Look {
                    size: 14.0,
                    line_height: 20.0,
                    ink: theme.secondary,
                },
                16,
                false,
            ))
            .width(Length::Fill)
            .clip(true),
            toggle,
            ctx.look
                .icon_button(Icon::X, backcord_iced_kit::i18n::tr("Cancel reply"), cancel)
                .size(28.0, 16),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::ZERO.left(14).right(4))
    .height(BAR)
    .clip(true)
    .align_y(Alignment::Center)
    .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
    .into()
}

/// The room over and under a notice in the composer's place.
const STRUT_PAD: f32 = 8.0;

/// Nothing, as tall as the composer: it keeps a notice in its place as tall,
/// and lets one that wraps to more lines grow instead of being cut.
fn strut<'a>() -> Element<'a, Message> {
    Space::new()
        .width(0)
        .height(HEIGHT - 2.0 * STRUT_PAD)
        .into()
}

/// Discord's bar in place of the composer where this account may not
/// write.
fn locked_bar<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.field, theme.outline_field);
    // An announcement channel offers Follow in its place, as Discord's
    // does.
    let announcement = ctx
        .state
        .selected_room()
        .filter(|room| !room.locked && ctx.app.is_announcement(&room.id));
    let thread = ctx
        .state
        .selected
        .as_deref()
        .and_then(|room| thread_words(ctx, room));
    let words = if announcement.is_some() {
        backcord_iced_kit::i18n::tr("Follow to get this channel's updates in your own server.")
    } else if let Some((words, _)) = thread {
        words
    } else {
        backcord_iced_kit::i18n::tr("You do not have permission to send messages in this channel.")
    };
    let mut line = row![
        text(words)
            .size(16)
            .color(theme.muted)
            // Two lines where one is too narrow: the bar has room for them.
            .width(Length::Fill)
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if let Some(room) = announcement {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Follow"),
                controls::Kind::Primary,
                Some(Message::ServerDialog(crate::server_dialogs::Event::Follow(
                    backcord_core::application::FollowAction::Open(room.id.clone()),
                ))),
            )
            .small(),
        );
    }
    container(row![strut(), line].align_y(Alignment::Center))
        .padding([STRUT_PAD, 16.0])
        .width(Length::Fill)
        .style(move |_| crate::style::outlined(ground, edge, 10.0))
        .into()
}

/// Discord's bar in place of a one-to-one DM's composer with someone this
/// account has blocked: why nothing sends, and Unblock.
fn blocked_bar<'a>(ctx: crate::ctx::Ctx<'a>, person: &str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.field, theme.outline_field);
    let unblock = controls::action(
        theme,
        backcord_iced_kit::i18n::tr("Unblock"),
        controls::Kind::Primary,
        Some(Message::Profile(crate::profile::Event::Relate(
            person.to_owned(),
            crate::profile::Relate::Unblock,
        ))),
    )
    .small();
    container(
        row![
            strut(),
            text(backcord_iced_kit::i18n::tr(
                "You cannot send messages to a user you have blocked."
            ))
            .size(16)
            .color(theme.muted)
            .width(Length::Fill),
            unblock
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([STRUT_PAD, 16.0]).left(4))
    .width(Length::Fill)
    .style(move |_| crate::style::outlined(ground, edge, 10.0))
    .into()
}

/// What Discord says of a locked thread or forum post, by its room id: closed
/// and locked, or locked while open; and what a moderator may do about
/// it there, Open or Unlock. None for one that isn't locked.
fn thread_words(
    ctx: crate::ctx::Ctx<'_>,
    room: &str,
) -> Option<(&'static str, Option<backcord_core::application::MenuChoice>)> {
    use backcord_core::application::MenuChoice;
    use backcord_iced_kit::i18n::tr;
    let status = ctx.app.thread_status(room).filter(|status| status.locked)?;
    let words = match (status.archived, status.post) {
        (true, false) => {
            tr("This thread has been closed and locked. Only moderators can reopen it.")
        }
        (true, true) => tr("This post has been closed and locked. Only moderators can reopen it."),
        (false, false) => tr("This thread has been locked. Only moderators can send messages."),
        (false, true) => tr("This post has been locked. Only moderators can send messages."),
    };
    let choice = ctx
        .app
        .thread_state_choices(room)
        .into_iter()
        .find(|choice| match choice {
            MenuChoice::OpenThread(_) => status.archived,
            MenuChoice::UnlockThread(_) => !status.archived,
            _ => false,
        });
    Some((words, choice))
}

/// Discord's notice over a locked thread's composer, by its room id, with
/// Open or Unlock where this account may; none for a thread that isn't
/// locked.
pub fn thread_notice<'a>(ctx: crate::ctx::Ctx<'a>, room: &str) -> Option<Element<'a, Message>> {
    use backcord_core::application::MenuChoice;
    let (words, choice) = thread_words(ctx, room)?;
    let theme = ctx.look.theme;
    let mut line = row![
        ctx.look.glyph(Icon::Lock, 16, theme.muted),
        text(words)
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some(choice) = choice {
        let label = if matches!(choice, MenuChoice::OpenThread(_)) {
            backcord_iced_kit::i18n::tr("Open")
        } else {
            backcord_iced_kit::i18n::tr("Unlock")
        };
        line = line.push(
            controls::action(
                theme,
                label,
                controls::Kind::Primary,
                Some(Message::Write(Event::ChangeThread(room.to_owned(), choice))),
            )
            .small(),
        );
    }
    let ground = theme.panel;
    Some(
        container(line)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
            .into(),
    )
}

/// A message request's answer, or a Matrix invitation's.
fn request_bar<'a>(ctx: crate::ctx::Ctx<'a>, title: &str) -> Element<'a, Message> {
    use backcord_iced_kit::i18n::tr;
    let theme = ctx.look.theme;
    let invited = ctx
        .state
        .selected_room()
        .is_some_and(|room| room.network == Network::Matrix);
    let (about, refuse) = if invited {
        (
            tr("Accept to join. Whoever is in the room can see that you declined."),
            tr("Decline"),
        )
    } else {
        (
            tr("Accept to reply. Ignoring removes it without telling them."),
            tr("Ignore"),
        )
    };
    let ground = theme.field;
    let words = column![
        text(title.to_owned()).size(16).font(BOLD).color(theme.text),
        text(about).size(14).color(theme.secondary),
    ]
    .spacing(2)
    .width(Length::Fill)
    .clip(true);
    container(
        row![
            words,
            controls::action(
                theme,
                refuse,
                controls::Kind::Plain,
                Some(Message::Write(Event::Answer(false)))
            ),
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Accept"),
                controls::Kind::Primary,
                Some(Message::Write(Event::Answer(true)))
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 12.0,
        right: 12.0,
        bottom: 12.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .style(move |_| rounded(ground, 10))
    .into()
}

/// The pictures of the custom emoji `draft` holds that have come, for its
/// field to show.
pub fn field_emoji(
    ctx: crate::ctx::Ctx<'_>,
    draft: &field::Draft,
) -> Vec<(char, iced::advanced::image::Handle)> {
    draft
        .emoji()
        .into_iter()
        .filter_map(|(c, emoji)| {
            let url = field_emoji_url(&emoji);
            Some((c, ctx.sharp_picture(&url, FIELD_EMOJI, false)?))
        })
        .collect()
}

/// A field's emoji, as large as it's drawn.
pub const FIELD_EMOJI: u32 = 22;

/// The address of the picture of an emoji a field holds.
pub fn field_emoji_url(emoji: &backcord_iced_kit::field_emoji::Emoji) -> String {
    backcord_core::backcord_discord::ready::custom_emoji(
        &emoji.id,
        emoji.animated,
        backcord_core::chat::EMOJI_PICTURE_SIZE,
    )
}

/// The draft's or the edit's text field.
pub fn writing<'a>(ctx: crate::ctx::Ctx<'a>, which: Writing) -> &'a field::Draft {
    match which {
        Writing::Draft => &ctx.composer.draft,
        Writing::Edit => &ctx.composer.edit,
        Writing::Aside => &ctx.drafts.aside,
        Writing::NewThread => &ctx.drafts.first,
        Writing::NewPost => &ctx.forum_post.body,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use iced::{Size, window::RedrawRequest};

    use super::*;
    use crate::widgets::parts::rehearsal::Rehearsal;

    /// Send Queue's countdown goes on with no message and nothing else of the
    /// window drawn.
    #[test]
    fn a_queues_countdown_draws_only_its_words() {
        crate::tests::install_fonts();
        let until = SystemTime::now() + Duration::from_secs(90);
        let words = counting(until, "2 queued · ".to_owned(), String::new());
        let words: Element<'static, Message> = words.into();
        let mut window = Rehearsal::default();
        let drawn = window.draws(words, Size::new(200.0, 20.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
        let second = Duration::from_secs(1);
        assert_eq!(drawn.parts, Some(drawn.now + second));
        std::thread::sleep(second + Duration::from_millis(50));
        let now = drawn.now + second;
        let (new, next) = window.frame(now).expect("no whole frame");
        assert_eq!(new.len(), 1, "a second less");
        assert_eq!(next, Some(now + second));
    }
}
