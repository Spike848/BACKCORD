//! What the "text_extras" plug-ins do outside a message's text
//! (`settings/pages/text_extras_page.rs`): Custom Quote's and Edit Messages
//! Locally's rows in a message's menu, External Editor's in the composer's,
//! their dialog, Skip Confirmations' and Confirm First's hold on what the
//! window asks of the core, and Auto-Save Files.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use backcord_core::{
    application::{Action, AppState, PersonAsk},
    chat::{ChatMessage, Command, Event as CoreEvent},
    saved_files::safe_name,
    security::file_warning,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Border, Color, Element, Task,
    widget::{operation, text, text_editor},
};
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    app::{App, Message},
    composer::Writing,
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::text_extras_page::{self as plugins, TextExtras},
    text_extras,
};

const WIDTH: f32 = 520.0;
/// The rows' keys, as `MenuAct::TextExtras` carries them.
const QUOTE: &str = "quote";
const LOCAL: &str = "local";
const EDITOR: &str = "editor";

/// The dialog open, if any.
#[derive(Default)]
pub struct State {
    /// Edit Messages Locally's: the message, and its text as it's written.
    local: Option<(String, text_editor::Content)>,
    /// External Editor's editor is open on a draft.
    pub editing: bool,
    /// The account it was opened for was left meanwhile.
    left: bool,
}

impl State {
    /// The account was left: neither the message being edited here nor what
    /// Confirm First held is the next one's, nor what the editor still open
    /// leaves.
    pub(crate) fn account_left(&mut self) {
        let Self {
            local,
            editing,
            left,
        } = self;
        *local = None;
        *left = *editing;
        HELD.set(None);
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Edit Messages Locally's text was typed in, is kept, or goes back to
    /// what Discord has.
    Local(text_editor::Action),
    SaveLocal,
    ResetLocal,
    /// Confirm First's answer is yes.
    Yes,
    Close,
    /// External Editor's editor closed: the room the draft was of, the draft
    /// it was given, and what it left, or why there's none.
    Edited(String, String, Result<String, String>),
}

fn message(event: Event) -> Message {
    Message::TextExtras(event)
}

thread_local! {
    /// What Confirm First holds until it's answered, with its question.
    static HELD: RefCell<Option<(Action, &'static str)>> = const { RefCell::new(None) };
    /// An answer is being carried out: nothing is held.
    static ANSWERING: Cell<bool> = const { Cell::new(false) };
    /// Auto-Save Files: the messages looked at, the names of the files being
    /// saved, and when BACKCORD started watching, in seconds.
    static SEEN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static SAVING: Saving = Saving::default();
    static SINCE: Cell<u64> = const { Cell::new(0) };
}

/// The names of the files being saved: the thread that names them adds them,
/// the window's takes them off.
type Saving = Arc<Mutex<Vec<String>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Whether the dialog shows.
pub fn open(state: &State) -> bool {
    state.local.is_some() || HELD.with_borrow(Option::is_some)
}

// ---------------------------------------------------------------------------
// What the window asks of the core

/// What goes to the core in `action`'s place, in order: itself, unless
/// Skip Confirmations answers its question at once or Confirm First holds
/// it until its own is answered.
pub fn guard(state: &AppState, action: Action) -> [Option<Action>; 3] {
    if !matches!(
        action,
        Action::RequestDelete(_)
            | Action::AskPerson { .. }
            | Action::React { .. }
            | Action::SuperReact { .. }
            | Action::RequestJoinVoice(_)
            | Action::JoinAndShow(_)
            | Action::StartVideoCall(_)
    ) || ANSWERING.get()
    {
        return [Some(action), None, None];
    }
    let config = text_extras::config();
    match action {
        Action::RequestDelete(item) if config.skip_delete => {
            [Some(Action::DeleteNow(item)), None, None]
        }
        Action::AskPerson {
            ask: PersonAsk::Block,
            ..
        } if config.skip_block => [
            Some(action),
            Some(Action::AnswerPerson(String::new())),
            None,
        ],
        // Asked even after "don't ask again", which is put back after.
        Action::AskPerson {
            ask: PersonAsk::Call,
            ..
        } if config.confirm_calls && state.skip_call_prompt => [
            Some(Action::SkipCallPrompt(false)),
            Some(action),
            Some(Action::SkipCallPrompt(true)),
        ],
        Action::React { ref item, ref key } | Action::SuperReact { ref item, ref key }
            if config
                .confirm_reaction_days
                .is_some_and(|days| adds_to_old(state, item, key, days)) =>
        {
            HELD.set(Some((
                action,
                "This message is old. Add your reaction to it all the same?",
            )));
            [None, None, None]
        }
        // The header's call buttons, which ask nothing of their own: only
        // a call that starts, ringing the others, not one joined.
        Action::RequestJoinVoice(ref room)
        | Action::JoinAndShow(ref room)
        | Action::StartVideoCall(ref room)
            if config.confirm_calls
                && state
                    .rooms
                    .iter()
                    .any(|each| each.id == *room && each.direct && each.people.is_empty()) =>
        {
            HELD.set(Some((action, "Start a call here? It rings this chat.")));
            [None, None, None]
        }
        action => [Some(action), None, None],
    }
}

/// Whether a reaction with `key` would be a new one of this account's on
/// a message at least `days` days old.
fn adds_to_old(state: &AppState, item: &str, key: &str, days: u64) -> bool {
    state.message(item).is_some_and(|message| {
        let mine = message
            .reactions
            .iter()
            .any(|reaction| reaction.key == key && (reaction.mine || reaction.burst_mine));
        !mine
            && message.timestamp != 0
            && now().saturating_sub(message.timestamp) >= days.saturating_mul(86_400)
    })
}

// ---------------------------------------------------------------------------
// Auto-Save Files

/// Where a file named `name` goes in `folder`: under its name, or with
/// " (2)", " (3)"… before its extension while `taken` says the place is.
fn free_path(folder: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = safe_name(name, "attachment");
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let mut path = folder.join(&name);
    let mut number = 2;
    while taken(&path) {
        path = folder.join(format!("{stem} ({number}){extension}"));
        number += 1;
    }
    path
}

/// The most messages Auto-Save Files remembers it looked at.
const MOST_SEEN: usize = 65_536;

/// Those of `messages` whose files Auto-Save Files saves: other people's,
/// sent since `since` and not looked at before.
fn unseen(
    messages: &[Arc<ChatMessage>],
    since: u64,
    seen: &mut HashSet<String>,
) -> Vec<Arc<ChatMessage>> {
    let mut fresh = Vec::new();
    for message in messages {
        if message.own
            || message.deleted
            || message.attachments.is_empty()
            || message.timestamp < since
            || seen.contains(&message.item)
        {
            continue;
        }
        // A list that only grows would never be let go. What this
        // conversation still shows stays, or it'd be saved again.
        if seen.len() > MOST_SEEN {
            seen.retain(|item| messages.iter().any(|shown| shown.item == *item));
        }
        seen.insert(message.item.clone());
        fresh.push(message.clone());
    }
    fresh
}

/// The files of `messages` Auto-Save Files saves under `folder`, each with
/// its place in its person's folder. A program, a document with macros and a
/// name that hides what it is stay for the person to save.
fn to_save(
    messages: &[Arc<ChatMessage>],
    folder: &Path,
    taken: impl Fn(&Path) -> bool,
) -> Vec<(String, usize, PathBuf)> {
    let mut files: Vec<(String, usize, PathBuf)> = Vec::new();
    for message in messages {
        let person = folder.join(safe_name(&message.author, "_"));
        for (index, attachment) in message.attachments.iter().enumerate() {
            // What runs, or hides what it is, is never saved unasked.
            if attachment.url.is_none() || file_warning(&attachment.name).is_some() {
                continue;
            }
            let path = free_path(&person, &attachment.name, |path| {
                taken(path) || files.iter().any(|(_, _, other)| other == path)
            });
            files.push((message.item.clone(), index, path));
        }
    }
    files
}

/// Messages of a DM or group DM that came with files, for Auto-Save Files.
pub struct Arrived {
    room: String,
    messages: Vec<Arc<ChatMessage>>,
    folder: PathBuf,
    saving: Saving,
}

impl Arrived {
    /// Has `backend` save the files, once each has its place: on a thread of
    /// its own, as the folder may be on a disk that sleeps or a server that
    /// doesn't answer, which the window would wait for.
    pub fn save(self, backend: UnboundedSender<Command>) {
        let started = std::thread::Builder::new()
            .name("backcord-autosave".into())
            .spawn(move || self.place(&backend));
        if let Err(error) = started {
            tracing::warn!(%error, "Auto-Save Files couldn't start");
        }
    }

    fn place(self, backend: &UnboundedSender<Command>) {
        // One at a time, or two would give their files the same name.
        let _placing = lock(&PLACING);
        // One still downloading has its name taken too.
        let taken = |path: &Path| {
            path.exists()
                || lock(&self.saving)
                    .iter()
                    .any(|name| path.file_name().is_some_and(|file| file == name.as_str()))
        };
        for (item, index, path) in to_save(&self.messages, &self.folder, taken) {
            let (Some(person), Some(name)) = (path.parent(), path.file_name()) else {
                continue;
            };
            if let Err(error) = std::fs::create_dir_all(person) {
                tracing::warn!(%error, "Auto-Save Files couldn't make a person's folder");
                continue;
            }
            let name = name.to_string_lossy().into_owned();
            lock(&self.saving).push(name);
            let room = self.room.clone();
            // It fails only as BACKCORD or its account goes.
            backend
                .send(Command::SaveAttachment {
                    room,
                    item,
                    index,
                    path,
                })
                .ok();
        }
    }
}

/// Held while files are given their places.
static PLACING: Mutex<()> = Mutex::new(());

/// Auto-Save Files: the new messages with files `event` brings to a DM or
/// group DM, to be saved once the core has taken it in.
pub fn arrived(state: &AppState, event: &CoreEvent) -> Option<Arrived> {
    let CoreEvent::Timeline { room, messages } = event else {
        return None;
    };
    let config = text_extras::config();
    let folder = config.autosave.as_deref()?;
    if state.preview
        || !state
            .rooms
            .iter()
            .any(|each| each.id == *room && each.direct)
    {
        return None;
    }
    if SINCE.get() == 0 {
        SINCE.set(now());
    }
    let fresh = SEEN.with_borrow_mut(|seen| unseen(messages, SINCE.get(), seen));
    (!fresh.is_empty()).then(|| Arrived {
        room: room.clone(),
        messages: fresh,
        folder: folder.to_owned(),
        saving: SAVING.with(Arc::clone),
    })
}

/// Auto-Save Files starts watching, so that only what comes from now on is
/// saved: as the window starts and as the plug-in is turned on.
pub fn watch() {
    if text_extras::config().autosave.is_none() {
        SINCE.set(0);
    } else if SINCE.get() == 0 {
        SINCE.set(now());
    }
}

/// Whether `event` says one of Auto-Save Files' files was saved, which the
/// window doesn't tell of: a notice for each would bury the chat.
/// A failed one is told of, and leaves the list all the same, so that a
/// later save of the same name by hand is told of too.
pub fn quiet(event: &CoreEvent) -> bool {
    let CoreEvent::Saved { name, result, .. } = event else {
        return false;
    };
    let listed = SAVING.with(|saving| {
        let mut saving = lock(saving);
        let at = saving.iter().position(|saved| saved == name);
        at.map(|at| saving.swap_remove(at)).is_some()
    });
    listed && result.is_ok()
}

// ---------------------------------------------------------------------------
// Menus

fn row(key: &str, label: &'static str, icon: Icon) -> MenuRow {
    MenuRow {
        key: key.to_owned(),
        ..MenuRow::new(MenuAct::TextExtras, tr(label), icon)
    }
}

/// Custom Quote's and Edit Messages Locally's rows in `message`'s menu.
pub fn message_rows(app: &App, message: &ChatMessage) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let mut rows = Vec::new();
    if message.notice.is_some() || message.body.trim().is_empty() {
        return rows;
    }
    if plugins::is_on(prefs, TextExtras::CustomQuote) {
        rows.push(row(QUOTE, "Quote", Icon::Reply));
    }
    if plugins::is_on(prefs, TextExtras::LocalEdit) {
        rows.push(row(LOCAL, "Edit Locally", Icon::SquarePen));
    }
    rows
}

/// External Editor's row in the composer's + menu.
pub fn composer_rows(app: &App) -> Vec<MenuRow> {
    if !plugins::is_on(&app.layout.prefs, TextExtras::ExternalEditor) || app.text_extras.editing {
        return Vec::new();
    }
    vec![row(EDITOR, "Write in External Editor", Icon::Pen)]
}

/// A row of theirs was chosen, for the message `item` if it's a message's.
pub fn menu_act(
    app: &mut App,
    key: &str,
    item: Option<String>,
    focus: Task<Message>,
) -> Task<Message> {
    match (key, item) {
        (QUOTE, Some(item)) => {
            let state = app.client.state();
            let Some(found) = state.message(&item) else {
                return focus;
            };
            let link = state
                .message_link(&item)
                .map(|(link, _)| link)
                .unwrap_or_default();
            let format = plugins::text(&app.layout.prefs, plugins::QUOTE_FORMAT);
            let quoted = text_extras::quote(format, found, &link);
            crate::composer::insert(app, Writing::Draft, &quoted);
            Task::batch([app.sync(), operation::focus(crate::composer::COMPOSER)])
        }
        (LOCAL, Some(item)) => {
            let config = text_extras::config();
            let Some(found) = app.client.state().message(&item) else {
                return focus;
            };
            let written = config.local.get(&item).unwrap_or(&found.body);
            app.text_extras.local = Some((item, text_editor::Content::with_text(written)));
            Task::none()
        }
        (EDITOR, _) => open_editor(app),
        _ => focus,
    }
}

// ---------------------------------------------------------------------------
// External Editor

/// The editor's command: the one written, or `$VISUAL`, `$EDITOR`, or
/// Notepad on Windows.
fn editor_command(written: &str) -> Option<String> {
    let written = written.trim();
    if !written.is_empty() {
        return Some(written.to_owned());
    }
    ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .filter(|set| !set.trim().is_empty())
        })
        .or_else(|| cfg!(windows).then(|| "notepad.exe".to_owned()))
}

/// A command's words: apart by spaces, but inside double quotes.
fn command_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in command.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Writes `draft` to a new file at `path` that only this account reads: the
/// folder for temporary files is everyone's on Linux. One already there, or
/// a link put in its place, is left alone.
fn write_draft(path: &Path, draft: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, draft.as_bytes())
}

/// Writes `draft` to a file of its own, runs `command` on it until it
/// returns, and gives back what the file holds then, without the new line
/// editors end it with.
fn edit_outside(command: &str, draft: &str) -> Result<String, String> {
    let words = command_words(command);
    let (program, arguments) = words.split_first().ok_or_else(|| "no editor".to_owned())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let path =
        std::env::temp_dir().join(format!("backcord-draft-{}-{stamp}.md", std::process::id()));
    write_draft(&path, draft).map_err(|error| error.to_string())?;
    let run = |program: &str| {
        let mut run = std::process::Command::new(program);
        run.args(arguments).arg(&path);
        run
    };
    let ran = run(program).status();
    // Windows finds only an .exe by its bare name, and VS Code's `code` is
    // a .cmd, whose console stays hidden.
    #[cfg(windows)]
    let ran = match ran {
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && Path::new(program).extension().is_none() =>
        {
            use std::os::windows::process::CommandExt as _;
            run(&format!("{program}.cmd"))
                .creation_flags(0x0800_0000)
                .status()
        }
        ran => ran,
    };
    let read = std::fs::read_to_string(&path);
    // What was written stays there if it couldn't be read back.
    if read.is_ok() || ran.is_err() {
        std::fs::remove_file(&path).ok();
    }
    match ran {
        Ok(_) => read
            .map(|text| text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n"))
            .map_err(|error| error.to_string()),
        Err(error) => Err(format!("{program}: {error}")),
    }
}

/// The draft once the editor closed: what was `written` there, after what
/// was typed in the composer meanwhile if `now` isn't `given`, the draft the
/// editor was given.
fn after_editing(given: &str, now: &str, written: String) -> String {
    if now == given {
        written
    } else if written == given {
        now.to_owned()
    } else if now.trim().is_empty() || now == written {
        written
    } else {
        format!("{now}\n{written}")
    }
}

fn open_editor(app: &mut App) -> Task<Message> {
    let Some(room) = app.client.state().selected.clone() else {
        return Task::none();
    };
    let written = plugins::text(&app.layout.prefs, plugins::EDITOR);
    let Some(command) = editor_command(written) else {
        app.client.dispatch(Action::Notice(
            tr("External Editor has no editor: write its command in the plug-in's settings.")
                .to_owned(),
        ));
        return app.sync();
    };
    let draft = app.composer.draft.text();
    app.text_extras.editing = true;
    let given = draft.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || edit_outside(&command, &draft))
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
        },
        move |result| message(Event::Edited(room, given, result)),
    )
}

// ---------------------------------------------------------------------------
// The dialog

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Local(action) => {
            if let Some((_, content)) = &mut app.text_extras.local {
                content.perform(action);
            }
            Task::none()
        }
        Event::SaveLocal | Event::ResetLocal => {
            let Some((item, content)) = app.text_extras.local.take() else {
                return Task::none();
            };
            let written = content.text();
            let written = written.trim_end_matches('\n');
            let same = app
                .client
                .state()
                .message(&item)
                .is_none_or(|message| message.body == written);
            let mut config = (*text_extras::config()).clone();
            if matches!(event, Event::ResetLocal) || same {
                config.local.remove(&item);
            } else {
                config.local.insert(item, written.to_owned());
            }
            text_extras::set(config);
            app.requests
                .push(crate::ctx::Request::Changed(crate::ctx::Pref::Rows));
            crate::composer::refocus(app)
        }
        Event::Yes => {
            let Some((action, _)) = HELD.take() else {
                return Task::none();
            };
            ANSWERING.set(true);
            app.client.dispatch(action);
            ANSWERING.set(false);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Close => {
            app.text_extras.local = None;
            HELD.set(None);
            crate::composer::refocus(app)
        }
        Event::Edited(room, given, result) => {
            app.text_extras.editing = false;
            let left = std::mem::take(&mut app.text_extras.left);
            match result {
                // Another account's by now, whose chat it may be too: what
                // was written isn't lost, but doesn't go in its draft.
                Ok(written) if left => {
                    app.client.dispatch(Action::Notice(
                        tr("You changed account while the external editor was open: its text is copied.").to_owned(),
                    ));
                    Task::batch([iced::clipboard::write(written), app.sync()])
                }
                // Back in the chat it was written for, the one open or not.
                Ok(written) if app.client.state().selected.as_deref() == Some(room.as_str()) => {
                    let written = after_editing(&given, &app.composer.draft.text(), written);
                    let caret = written.len();
                    crate::composer::replace_text(app, Writing::Draft, written, caret);
                    Task::batch([app.sync(), operation::focus(crate::composer::COMPOSER)])
                }
                Ok(written) => {
                    let body = after_editing(&given, app.client.state().draft_in(&room), written);
                    app.client.dispatch(Action::KeepDraft { room, body });
                    app.sync()
                }
                Err(error) => {
                    app.client.dispatch(Action::Notice(format!(
                        "{} {error}",
                        tr("Could not open the external editor:")
                    )));
                    app.sync()
                }
            }
        }
    }
}

/// The dialog's keys: Enter answers Confirm First's question with yes.
pub fn key(app: &mut App, named: Option<iced::keyboard::key::Named>) -> Task<Message> {
    if named == Some(iced::keyboard::key::Named::Enter)
        && app.text_extras.local.is_none()
        && HELD.with_borrow(Option::is_some)
    {
        return update(app, Event::Yes);
    }
    Task::none()
}

/// Confirm First's question, or Edit Messages Locally's text, over
/// everything.
pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    if let Some((_, content)) = &state.local {
        let (ground, ink, selection, accent) =
            (theme.sunken, theme.text, theme.selection, theme.accent);
        let editor = text_editor(content)
            .height(180)
            .size(16)
            .padding([8, 10])
            .on_action(|action| message(Event::Local(action)))
            .style(move |_, status| text_editor::Style {
                background: ground.into(),
                border: Border {
                    color: Color { a: 0.8, ..accent },
                    width: if matches!(status, text_editor::Status::Focused { .. }) {
                        1.0
                    } else {
                        0.0
                    },
                    radius: 6.0.into(),
                },
                placeholder: ink,
                value: ink,
                selection,
            });
        let body: Vec<Element<'a, Message>> = vec![
            ctx.look
                .dialog_head(tr("Edit Locally"), message(Event::Close)),
            form::note(
                theme,
                tr(
                    "Only you see this text, until BACKCORD closes. Discord and everyone else keep the message as it was sent.",
                ),
            ),
            editor.into(),
            buttons(vec![
                action(
                    theme,
                    tr("As Sent"),
                    Kind::Plain,
                    Some(message(Event::ResetLocal)),
                )
                .into(),
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Plain,
                    Some(message(Event::Close)),
                )
                .into(),
                action(
                    theme,
                    tr("Save"),
                    Kind::Primary,
                    Some(message(Event::SaveLocal)),
                )
                .into(),
            ]),
        ];
        return Some(ctx.look.framed(body, WIDTH, message(Event::Close)));
    }
    let question = HELD.with_borrow(|held| held.as_ref().map(|(_, question)| *question))?;
    let body: Vec<Element<'a, Message>> = vec![
        ctx.look
            .dialog_head(tr("Are you sure?"), message(Event::Close)),
        text(tr(question)).size(16).color(theme.secondary).into(),
        buttons(vec![
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                Some(message(Event::Close)),
            )
            .into(),
            action(theme, tr("Yes"), Kind::Primary, Some(message(Event::Yes))).into(),
        ]),
    ];
    Some(ctx.look.framed(body, 420.0, message(Event::Close)))
}

/// Bridge Names' badge after a relayed message's author, in APP's place.
pub fn origin_tag<'a>(badge: String) -> Element<'a, Message> {
    let fill = crate::style::hex(0x5865f2);
    iced::widget::container(
        text(badge)
            .size(10)
            .font(crate::fonts::BOLD)
            .color(Color::WHITE),
    )
    .padding([0, 4])
    .height(16)
    .align_y(iced::Alignment::Center)
    .style(move |_| crate::style::rounded(fill, 4))
    .into()
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::Attachment;

    use super::*;

    #[test]
    fn a_failed_auto_save_leaves_the_list_and_a_later_save_is_told_of() {
        let saved = |result| CoreEvent::Saved {
            room: "r".into(),
            name: "cat.png".into(),
            result,
        };
        SAVING.with(|saving| lock(saving).push("cat.png".into()));
        assert!(!quiet(&saved(Err("Disk full"))), "the failure is told of");
        assert!(!quiet(&saved(Ok(()))), "a save by hand is told of");
        SAVING.with(|saving| lock(saving).push("cat.png".into()));
        assert!(quiet(&saved(Ok(()))), "an auto-save isn't");
    }

    #[test]
    fn a_command_comes_apart_into_its_words() {
        assert_eq!(command_words("code --wait"), ["code", "--wait"]);
        assert_eq!(
            command_words(r#""C:\Program Files\Editor\ed.exe"  -w"#),
            [r"C:\Program Files\Editor\ed.exe", "-w"]
        );
        assert!(command_words("   ").is_empty());
        assert_eq!(editor_command(" kate -b ").as_deref(), Some("kate -b"));
    }

    #[cfg(unix)]
    #[test]
    fn the_editor_gets_the_draft_and_gives_back_what_it_left() {
        // An "editor" that adds a line to the file it's given.
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("ed.sh");
        std::fs::write(&script, "#!/bin/sh\nprintf 'more\\n' >> \"$1\"\n").unwrap();
        let command = format!("sh \"{}\"", script.display());
        assert_eq!(
            edit_outside(&command, "draft\n").as_deref(),
            Ok("draft\nmore")
        );
        assert!(edit_outside("/no/such/editor-here", "x").is_err());
    }

    #[test]
    fn a_draft_edited_outside_is_nobody_elses_to_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("draft.md");
        write_draft(&path, "a secret").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a secret");
        assert!(write_draft(&path, "another").is_err(), "never written over");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a secret");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn only_new_files_of_other_people_are_saved_each_in_its_persons_folder() {
        let file = |name: &str| Attachment {
            name: name.into(),
            size: None,
            image: false,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Default::default(),
            spoiler: false,
            video: false,
            gif: None,
            url: Some(Arc::from("https://cdn.discordapp.com/x")),
            description: None,
            ..Default::default()
        };
        let message =
            |item: &str, author: &str, timestamp: u64, own: bool, files: Vec<Attachment>| {
                Arc::new(ChatMessage {
                    item: item.into(),
                    author: author.into(),
                    timestamp,
                    own,
                    attachments: files,
                    ..ChatMessage::default()
                })
            };
        let messages = vec![
            message("1", "Ann", 50, false, vec![file("old.png")]),
            message(
                "2",
                "Ann/Bob:?",
                150,
                false,
                vec![
                    file("a.png"),
                    file("photo.jpg.exe"),
                    file("cat\u{202e}gnp.scr"),
                    file("a.png"),
                ],
            ),
            message("3", "Me", 150, true, vec![file("mine.png")]),
            message("4", "Carl", 150, false, vec![]),
        ];
        let mut seen = HashSet::new();
        let folder = Path::new("/base");
        let fresh = unseen(&messages, 100, &mut seen);
        let files = to_save(&fresh, folder, |path| {
            path == Path::new("/base/Ann_Bob__/a (2).png")
        });
        let person = folder.join("Ann_Bob__");
        assert_eq!(
            files,
            [
                ("2".to_owned(), 0, person.join("a.png")),
                ("2".to_owned(), 3, person.join("a (3).png")),
            ]
        );
        // The same messages again, as a timeline comes again: nothing more.
        assert!(unseen(&messages, 100, &mut seen).is_empty());
    }

    /// The window looked for a free name and made the person's folder
    /// itself: with the folder on a disk that slept or a server that was
    /// gone, it froze as a file came.
    #[test]
    fn a_folder_that_doesnt_answer_never_holds_the_window() {
        let folder = tempfile::tempdir().unwrap();
        let file = Attachment {
            name: "cat.png".into(),
            url: Some(Arc::from("https://cdn.discordapp.com/x")),
            ..Default::default()
        };
        let saving = Saving::default();
        let arrived = |item: &str| Arrived {
            room: "discord:@me:5".into(),
            messages: vec![Arc::new(ChatMessage {
                item: item.into(),
                author: "Ann".into(),
                attachments: vec![file.clone()],
                ..ChatMessage::default()
            })],
            folder: folder.path().to_owned(),
            saving: saving.clone(),
        };
        let (backend, mut asked) = tokio::sync::mpsc::unbounded_channel();
        // The folder doesn't answer.
        let waiting = lock(&PLACING);
        arrived("1").save(backend.clone());
        arrived("2").save(backend);
        assert!(asked.try_recv().is_err(), "it came back before that");
        drop(waiting);
        let mut names = Vec::new();
        while let Some(command) = asked.blocking_recv() {
            let Command::SaveAttachment { room, path, .. } = command else {
                panic!("not a save");
            };
            assert_eq!(room, "discord:@me:5");
            assert_eq!(path.parent(), Some(folder.path().join("Ann").as_path()));
            assert!(folder.path().join("Ann").is_dir());
            names.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
        assert_eq!(names, ["cat.png", "cat (2).png"]);
        assert_eq!(*lock(&saving), names);
    }
}
