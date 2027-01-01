//! What the plug-ins of `settings/pages/fun_extras_page.rs` do, with their
//! modules: Animated Background (`shader_background.rs`) draws under the window;
//! Messenger Skin (`messenger_skin.rs`) lists buddies, opens their windows and
//! sends and feels nudges; Retro Discord (`retro_discord.rs`) adds and chooses
//! its theme; Idle Games (`idle_games.rs`) and Plugin Playground
//! (`plugin_playground.rs`) are this dialog's two panels.

use std::time::Duration;

use backcord_core::application::Action;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Point, Subscription, Task};

use crate::{
    after,
    app::{App, Message},
    ctx::{Cx, Pref as Shown, Request},
    idle_games::{self, Progress, Reel, Tab},
    messenger_skin, plugin_playground, retro_discord,
    settings::fun_extras_page::{self as plugins, FunExtras},
};

/// What a nudge's message starts with, which Messenger Skin looks for.
pub const NUDGE: &str = "📳 **Nudge!**";
/// The panels' widths.
const IDLE_WIDTH: f32 = 640.0;
const PLAY_WIDTH: f32 = 860.0;
/// How long the window takes at each place while it shakes.
const SHAKE_STEP: Duration = Duration::from_millis(30);

/// The dialog's panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Idle,
    Playground,
}

#[derive(Clone, Debug)]
pub enum Event {
    Open(Panel),
    Close,
    /// Idle Games: a game shown; a seed planted, a plot or all picked; the
    /// line cast and reeled in; a log on the fire; the clock.
    IdleTab(Tab),
    Plant(usize, &'static str),
    Harvest(usize),
    HarvestAll,
    Cast,
    Reel,
    AddLog,
    Tick,
    /// Plugin Playground's.
    Play(plugin_playground::Act),
    /// Messenger Skin: a buddy clicked; the buzzer for a DM; the classic
    /// list asked for, or the buddies again.
    Buddy {
        user: String,
        room: Option<String>,
    },
    Nudge(String),
    Classic(bool),
    /// One of its sections, by its key, folded shut or opened.
    Fold(String, bool),
    /// The window's place as a shake starts, and each step of it.
    ShakeFrom(Option<Point>),
    Shake(u8, Point),
    /// Retro Discord's theme chosen again.
    RetroApply,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    pub panel: Option<Panel>,
    idle: Option<Progress>,
    tab: Tab,
    /// What Idle Games said last.
    said: String,
    pub play: plugin_playground::Play,
    pub nudges: messenger_skin::Seen,
    pub(crate) shaking: bool,
}

/// Whether the dialog is open.
pub fn open(state: &State) -> bool {
    state.panel.is_some()
}

/// A switch turned: the grounds let the background through or not; the
/// retro theme chosen or the one before put back.
pub fn switched(cx: &mut Cx<'_>, plugin: FunExtras, on: bool) {
    match plugin {
        FunExtras::Background => cx.request(Request::Changed(Shown::Theme)),
        FunExtras::Retro if on => retro_discord::turn_on(cx),
        FunExtras::Retro => retro_discord::turn_off(cx),
        FunExtras::Messenger | FunExtras::IdleGames | FunExtras::Playground => {}
    }
}

/// Idle Games' clock while its panel shows.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    idle_games::set_root(app.client.root());
    if look(app).is_some() {
        vec![iced::time::every(Duration::from_secs(1)).map(|_| Message::FunExtras(Event::Tick))]
    } else {
        Vec::new()
    }
}

/// How far Idle Games' things got, while the panel shows: they go by the
/// clock, so nothing is missed meanwhile.
pub fn look(app: &App) -> Option<Message> {
    let shows = app.fun_extras.panel == Some(Panel::Idle) && app.window_shows();
    shows.then_some(Message::FunExtras(Event::Tick))
}

/// Changes the progress with `change`, keeps it, and says what it says.
fn idle(app: &mut App, change: impl FnOnce(&mut Progress, u64) -> Option<String>) -> Task<Message> {
    let root = app.client.root().to_owned();
    let progress = app
        .fun_extras
        .idle
        .get_or_insert_with(|| Progress::read(&root));
    let now = backcord_core::clock::now_ms();
    progress.settle(now);
    let said = change(progress, now);
    progress.keep(&root);
    if let Some(said) = said {
        app.fun_extras.said = said;
    }
    app.sync()
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm for each of the panels' buttons"
)]
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(panel) => {
            let plugin = match panel {
                Panel::Idle => FunExtras::IdleGames,
                Panel::Playground => FunExtras::Playground,
            };
            if !plugins::is_on(&app.layout.prefs, plugin) {
                return Task::none();
            }
            app.fun_extras.panel = Some(panel);
            match panel {
                Panel::Idle => {
                    app.fun_extras.idle = Some(Progress::read(app.client.root()));
                    app.fun_extras.said.clear();
                }
                Panel::Playground => plugin_playground::opened(app),
            }
            app.sync()
        }
        Event::Close => {
            if app.fun_extras.panel == Some(Panel::Playground) {
                plugin_playground::closed(app);
            }
            app.fun_extras.panel = None;
            app.fun_extras.idle = None;
            app.sync()
        }
        Event::IdleTab(tab) => {
            app.fun_extras.tab = tab;
            app.fun_extras.said.clear();
            app.sync()
        }
        Event::Plant(index, key) => idle(app, |progress, now| {
            (!progress.sow(index, key, now))
                .then(|| tr("Not enough coins for that seed.").to_owned())
        }),
        Event::Harvest(index) => idle(app, |progress, now| {
            progress
                .harvest(index, now)
                .map(|coins| t(format!("Sold for {coins} coins.")))
        }),
        Event::HarvestAll => idle(app, |progress, now| {
            Some(match progress.harvest_all(now) {
                0 => tr("Nothing is ready yet.").to_owned(),
                coins => t(format!("Sold for {coins} coins.")),
            })
        }),
        Event::Cast => idle(app, |progress, now| {
            progress.cast(now);
            Some(String::new())
        }),
        Event::Reel => idle(app, |progress, now| {
            Some(match progress.reel(now) {
                Reel::Caught(fish) => t(format!("You caught a {}!", tr(fish.name))),
                Reel::Waiting => tr("Nothing has bitten yet: the line stays in.").to_owned(),
                Reel::Idle => String::new(),
            })
        }),
        Event::AddLog => idle(app, |progress, now| {
            progress.add_log(now);
            None
        }),
        Event::Tick => {
            let now = backcord_core::clock::now_ms();
            if let Some(progress) = &mut app.fun_extras.idle
                && progress.settle(now)
            {
                progress.keep(app.client.root());
            }
            Task::none()
        }
        Event::Play(act) => plugin_playground::update(app, act),
        Event::Buddy { user, room } => {
            let windows = plugins::text_of(&app.layout.prefs, plugins::MSN_WINDOWS) != "off";
            match room {
                Some(room) if windows && crate::chatwin::offers(app) => {
                    return crate::chatwin::open(app, &room);
                }
                Some(room) => app.client.dispatch(Action::Open(room)),
                None => app.client.dispatch(Action::MessagePerson(user)),
            }
            app.sync()
        }
        Event::Nudge(room) => {
            if !plugins::is_on(&app.layout.prefs, FunExtras::Messenger) {
                return Task::none();
            }
            let goes = app.client.state().send_refusal(&room).is_none();
            app.client.dispatch(Action::Open(room.clone()));
            // Its messages may still be on their way, which the composer would
            // wait for. One that can't go says why.
            app.client.dispatch(Action::ReplyFromNotification {
                room: room.clone(),
                text: messenger_skin::nudge_words(),
            });
            if !goes {
                return app.sync();
            }
            // Shaken here too, as the old messengers did, but once.
            let now = backcord_core::clock::now_ms() / 1000;
            app.fun_extras.nudges.may_shake(&room, now);
            let shake = shake(app);
            Task::batch([app.sync(), shake])
        }
        Event::Classic(classic) => {
            app.layout.prefs.mr3_text.insert(
                plugins::MSN_CLASSIC.to_owned(),
                if classic { "on".into() } else { String::new() },
            );
            plugins::keep_text(app.client.root(), &app.layout.prefs);
            app.sync()
        }
        Event::Fold(section, shut) => {
            let kept = messenger_skin::fold(
                plugins::text_of(&app.layout.prefs, plugins::MSN_FOLDS),
                &section,
                shut,
            );
            app.layout
                .prefs
                .mr3_text
                .insert(plugins::MSN_FOLDS.to_owned(), kept);
            plugins::keep_text(app.client.root(), &app.layout.prefs);
            app.sync()
        }
        Event::ShakeFrom(Some(origin)) => step(app, 0, origin),
        Event::ShakeFrom(None) => {
            // The desktop doesn't say where windows are (Wayland).
            app.fun_extras.shaking = false;
            Task::none()
        }
        Event::Shake(at, origin) => step(app, at, origin),
        Event::RetroApply => {
            if plugins::is_on(&app.layout.prefs, FunExtras::Retro) {
                let mut cx = crate::ctx::cx!(app);
                retro_discord::turn_on(&mut cx);
            }
            app.sync()
        }
    }
}

/// A nudge felt: the buzz, and the window shaken, as the skin's switches
/// and [`App::can_shake`] allow.
fn shake(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if plugins::text_of(prefs, plugins::MSN_SOUND) != "off" {
        backcord_core::sounds::play_made(messenger_skin::buzz(), 0.6, None);
    }
    if plugins::text_of(prefs, plugins::MSN_SHAKE) == "off"
        || app.fun_extras.shaking
        || !app.can_shake()
    {
        return Task::none();
    }
    let Some(id) = app.shell.window else {
        return Task::none();
    };
    app.fun_extras.shaking = true;
    iced::window::position(id).map(|at| Message::FunExtras(Event::ShakeFrom(at)))
}

/// The window at step `at` of a shake from `origin`.
fn step(app: &mut App, at: u8, origin: Point) -> Task<Message> {
    let Some(id) = app.shell.window else {
        app.fun_extras.shaking = false;
        return Task::none();
    };
    let (x, y) = messenger_skin::shake_offset(at);
    let moved = iced::window::move_to(id, Point::new(origin.x + x, origin.y + y));
    if at + 1 >= messenger_skin::SHAKE_STEPS {
        app.fun_extras.shaking = false;
        return moved;
    }
    Task::batch([
        moved,
        after(SHAKE_STEP, Message::FunExtras(Event::Shake(at + 1, origin))),
    ])
}

/// After each change: a nudge in the conversation shown.
pub fn sync(app: &mut App) -> Task<Message> {
    if messenger_skin::heard(app) {
        shake(app)
    } else {
        Task::none()
    }
}

/// A notification the core raised: a nudge in another conversation.
pub fn alerted(app: &mut App, room: &str, body: &str) -> Task<Message> {
    if messenger_skin::alerted(app, room, body) {
        shake(app)
    } else {
        Task::none()
    }
}

/// The dialog, while a panel is open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let panel = app.fun_extras.panel?;
    let ctx = app.ctx();
    let close = Message::FunExtras(Event::Close);
    let (title, mut body, width) = match panel {
        Panel::Idle => (
            tr("Idle Games"),
            idle_games::view(
                ctx,
                app.fun_extras.idle.as_ref()?,
                app.fun_extras.tab,
                &app.fun_extras.said,
            ),
            IDLE_WIDTH,
        ),
        Panel::Playground => (
            tr("Plugin Playground"),
            plugin_playground::view(ctx, &app.fun_extras.play),
            PLAY_WIDTH,
        ),
    };
    body.insert(0, ctx.look.dialog_head(title, close.clone()));
    Some(ctx.look.framed(body, width, close))
}
