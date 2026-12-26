//! Plugin Playground's dialog (`settings/pages/fun_extras_page.rs`): an editor
//! for a Luau plug-in, its name and permissions, the made-up events and
//! commands to try it with, and the console of what it did; the sandbox
//! it runs in is `backcord_core::playground_sandbox`.

use backcord_core::playground_sandbox::{
    self as playground, Fake, Kind as LineKind, Line, Sandbox,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, row, text, text_editor},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    fun_extras::Event,
    settings::fun_extras_page::{self as plugins},
};

/// The console's lines kept.
const CONSOLE: usize = 300;

/// The playground as it stands.
pub struct Play {
    pub code: text_editor::Content,
    /// What the event's field holds: a message's words, or a command.
    pub written: String,
    /// The plug-in running, if it loaded.
    sandbox: Option<Sandbox>,
    pub console: Vec<Line>,
    /// The fake events come from this account rather than the friend.
    pub mine: bool,
    /// Install is writing the plug-in, off the window's thread.
    installing: bool,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            code: text_editor::Content::with_text(playground::EXAMPLE),
            written: "!ping".to_owned(),
            sandbox: None,
            console: Vec::new(),
            mine: false,
            installing: false,
        }
    }
}

/// The playground's events.
#[derive(Clone, Debug)]
pub enum Act {
    Edit(text_editor::Action),
    Written(String),
    Name(String),
    Permission(&'static str),
    Mine(bool),
    Run,
    Feed(Fake),
    Command,
    Timers,
    Example,
    Clear,
    Install,
    Installed(Result<String, String>),
}

/// The permissions chosen.
pub fn permissions(app: &App) -> Vec<String> {
    plugins::text_of(&app.layout.prefs, plugins::PLAY_PERMS)
        .split(',')
        .map(str::trim)
        .filter(|word| playground::PERMISSIONS.contains(word))
        .map(str::to_owned)
        .collect()
}

/// As the dialog opens: the code last tried, if any.
pub fn opened(app: &mut App) {
    let kept = plugins::text_of(&app.layout.prefs, plugins::PLAY_CODE);
    if !kept.is_empty() && app.fun_extras.play.code.text() != kept {
        app.fun_extras.play.code = text_editor::Content::with_text(kept);
    }
    if !app.layout.prefs.mr3_text.contains_key(plugins::PLAY_PERMS) {
        app.layout
            .prefs
            .mr3_text
            .insert(plugins::PLAY_PERMS.to_owned(), "read,send".to_owned());
    }
}

fn keep_code(app: &mut App) {
    let code = app.fun_extras.play.code.text();
    app.layout
        .prefs
        .mr3_text
        .insert(plugins::PLAY_CODE.to_owned(), code);
    plugins::keep_text(app.client.root(), &app.layout.prefs);
}

fn note(play: &mut Play, kind: LineKind, words: impl Into<String>) {
    play.console.push(Line {
        kind,
        text: words.into(),
    });
}

fn take(play: &mut Play) {
    if let Some(sandbox) = play.sandbox.as_mut() {
        let lines = sandbox.take_lines();
        play.console.extend(lines);
    }
    let over = play.console.len().saturating_sub(CONSOLE);
    play.console.drain(..over);
}

/// As the dialog closes: the code kept, the plug-in stopped.
pub fn closed(app: &mut App) {
    keep_code(app);
    app.fun_extras.play.sandbox = None;
}

pub fn update(app: &mut App, act: Act) -> Task<Message> {
    match act {
        Act::Edit(edit) => {
            app.fun_extras.play.code.perform(edit);
            return Task::none();
        }
        Act::Written(written) => app.fun_extras.play.written = written,
        Act::Name(name) => {
            app.layout
                .prefs
                .mr3_text
                .insert(plugins::PLAY_NAME.to_owned(), name);
            plugins::keep_text(app.client.root(), &app.layout.prefs);
        }
        Act::Permission(word) => {
            let mut chosen = permissions(app);
            if let Some(at) = chosen.iter().position(|own| own == word) {
                chosen.remove(at);
            } else {
                chosen.push(word.to_owned());
            }
            app.layout
                .prefs
                .mr3_text
                .insert(plugins::PLAY_PERMS.to_owned(), chosen.join(","));
            plugins::keep_text(app.client.root(), &app.layout.prefs);
        }
        Act::Mine(mine) => app.fun_extras.play.mine = mine,
        Act::Run => {
            keep_code(app);
            let permissions = permissions(app);
            let play = &mut app.fun_extras.play;
            play.console.clear();
            match Sandbox::start(&play.code.text(), &permissions) {
                Ok(sandbox) => {
                    play.sandbox = Some(sandbox);
                    note(play, LineKind::Note, tr("Loaded."));
                }
                Err(error) => {
                    play.sandbox = None;
                    note(play, LineKind::Error, error);
                }
            }
            take(play);
        }
        Act::Feed(fake) => {
            let play = &mut app.fun_extras.play;
            match play.sandbox.as_mut() {
                Some(sandbox) => sandbox.feed(fake, &play.written, play.mine),
                None => note(play, LineKind::Error, tr("Run the plug-in first.")),
            }
            take(play);
        }
        Act::Command => {
            let play = &mut app.fun_extras.play;
            match play.sandbox.as_mut() {
                Some(sandbox) => sandbox.command(&play.written),
                None => note(play, LineKind::Error, tr("Run the plug-in first.")),
            }
            take(play);
        }
        Act::Timers => {
            let play = &mut app.fun_extras.play;
            match play.sandbox.as_mut() {
                Some(sandbox) => sandbox.fire_timers(),
                None => note(play, LineKind::Error, tr("Run the plug-in first.")),
            }
            take(play);
        }
        Act::Example => {
            app.fun_extras.play.code = text_editor::Content::with_text(playground::EXAMPLE);
        }
        Act::Clear => app.fun_extras.play.console.clear(),
        Act::Install => {
            if app.fun_extras.play.installing {
                return Task::none();
            }
            keep_code(app);
            let name = plugins::text_of(&app.layout.prefs, plugins::PLAY_NAME).to_owned();
            let permissions = permissions(app);
            let code = app.fun_extras.play.code.text();
            app.fun_extras.play.installing = true;
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        playground::install(&name, &permissions, &code)
                    })
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
                },
                |done| self::act(Act::Installed(done)),
            );
        }
        Act::Installed(done) => {
            app.fun_extras.play.installing = false;
            let said = match done {
                Ok(id) => (
                    LineKind::Note,
                    t(format!(
                        "Installed as {id}: turn it on in Plugins, under the custom plug-ins."
                    )),
                ),
                Err(error) => (LineKind::Error, t(error)),
            };
            note(&mut app.fun_extras.play, said.0, said.1);
        }
    }
    app.sync()
}

fn act(act: Act) -> Message {
    Message::FunExtras(Event::Play(act))
}

/// The dialog's body.
pub fn view<'a>(ctx: Ctx<'a>, play: &'a Play) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let chosen = plugins::text_of(prefs, plugins::PLAY_PERMS);
    let has = |word: &str| chosen.split(',').any(|own| own.trim() == word);
    let mut perms = row![text(tr("Permissions:")).size(13).color(theme.secondary)]
        .spacing(6)
        .align_y(Alignment::Center);
    for word in playground::PERMISSIONS {
        perms = perms.push(action(
            theme,
            word,
            if has(word) {
                Kind::Primary
            } else {
                Kind::Plain
            },
            Some(act(Act::Permission(word))),
        ));
    }
    let name = crate::form::field(
        theme,
        plugins::PLAY_NAME,
        tr("Plug-in name"),
        plugins::text_of(prefs, plugins::PLAY_NAME),
    )
    .on_input(|typed| act(Act::Name(typed)));
    let editor = text_editor(&play.code)
        .on_action(|edit| act(Act::Edit(edit)))
        .font(iced::Font::MONOSPACE)
        .size(13)
        .height(260);
    let field = crate::form::field(
        theme,
        "mr3-play-written",
        tr("Message words, or /command args"),
        &play.written,
    )
    .on_input(|typed| act(Act::Written(typed)))
    .on_submit(act(Act::Feed(Fake::Message)));
    let mut fakes = row![].spacing(6).align_y(Alignment::Center);
    for fake in Fake::ALL {
        let label = match fake {
            Fake::Message => tr("Message"),
            Fake::Edit => tr("Edit"),
            Fake::Delete => tr("Delete"),
            Fake::Reaction => tr("Reaction"),
            Fake::Typing => tr("Typing"),
            Fake::Voice => tr("Voice"),
        };
        fakes = fakes.push(action(
            theme,
            label,
            Kind::Plain,
            Some(act(Act::Feed(fake))),
        ));
    }
    fakes = fakes
        .push(action(
            theme,
            tr("Run as Command"),
            Kind::Plain,
            Some(act(Act::Command)),
        ))
        .push(action(
            theme,
            tr("Fire Timers"),
            Kind::Plain,
            Some(act(Act::Timers)),
        ));
    let who = crate::form::switch(
        tr("Sent by me rather than by Ann"),
        play.mine,
        Some(act(Act::Mine(!play.mine))),
    )
    .view(ctx.look);
    let mut console = column![].spacing(2);
    for line in &play.console {
        let colour = match line.kind {
            LineKind::Log => theme.text,
            LineKind::Did => theme.link,
            LineKind::Error => theme.danger_text,
            LineKind::Note => theme.secondary,
        };
        console = console.push(
            text(line.text.clone())
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(colour),
        );
    }
    let mut state = Vec::new();
    if let Some(sandbox) = &play.sandbox {
        let listening = sandbox.listening();
        let commands: Vec<String> = sandbox
            .commands()
            .into_iter()
            .map(|(name, _)| format!("/{name}"))
            .collect();
        state.push(
            text(t(format!(
                "Listening: {}   Commands: {}   Timers: {}",
                if listening.is_empty() {
                    "—".to_owned()
                } else {
                    listening.join(", ")
                },
                if commands.is_empty() {
                    "—".to_owned()
                } else {
                    commands.join(" ")
                },
                sandbox.timers()
            )))
            .size(12)
            .color(theme.secondary)
            .into(),
        );
    }
    let ground = theme.sunken;
    let mut body: Vec<Element<'a, Message>> = vec![
        row![name.width(Length::FillPortion(2)), perms]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        editor.into(),
        row![
            action(theme, tr("Run"), Kind::Primary, Some(act(Act::Run))),
            action(theme, tr("Example"), Kind::Plain, Some(act(Act::Example))),
            action(
                theme,
                tr("Clear Console"),
                Kind::Plain,
                Some(act(Act::Clear))
            ),
            iced::widget::Space::new().width(Length::Fill),
            action(
                theme,
                if play.installing {
                    tr("Installing the plugin...")
                } else {
                    tr("Install")
                },
                Kind::Primary,
                (!play.installing).then(|| act(Act::Install)),
            ),
        ]
        .spacing(8)
        .into(),
        field.into(),
        fakes.wrap().into(),
        who,
    ];
    body.extend(state);
    body.push(
        container(
            crate::widgets::scroll_view(console)
                .width(Length::Fill)
                .anchor_bottom(),
        )
        .height(170)
        .padding(8)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: iced::Border::default().rounded(6.0),
            ..Default::default()
        })
        .into(),
    );
    body
}
