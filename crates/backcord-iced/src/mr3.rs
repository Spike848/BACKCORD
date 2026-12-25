//! What the plug-ins of `settings/pages/mr3_plugins.rs` do, with their
//! modules: Animated Background (`mr3_fx.rs`) draws under the window;
//! Messenger Skin (`mr3_msn.rs`) lists buddies, opens their windows and
//! sends and feels nudges; Retro Discord (`mr3_retro.rs`) adds and chooses
//! its theme; Idle Games (`mr3_idle.rs`) and Plugin Playground
//! (`mr3_play.rs`) are this dialog's two panels.

use std::time::Duration;

use backcord_core::application::Action;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Point, Subscription, Task};

use crate::{
    after,
    app::{App, Message},
    ctx::{Cx, Pref as Shown, Request},
    mr3_idle::{self, Progress, Reel, Tab},
    mr3_msn, mr3_play, mr3_retro,
    settings::mr3_plugins::{self as plugins, Mr3},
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
    Play(mr3_play::Act),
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
    pub play: mr3_play::Play,
    pub nudges: mr3_msn::Seen,
    pub(crate) shaking: bool,
}

/// Whether the dialog is open.
pub fn open(state: &State) -> bool {
    state.panel.is_some()
}

/// A switch turned: the grounds let the background through or not; the
/// retro theme chosen or the one before put back.
pub fn switched(cx: &mut Cx<'_>, plugin: Mr3, on: bool) {
    match plugin {
        Mr3::Background => cx.request(Request::Changed(Shown::Theme)),
        Mr3::Retro if on => mr3_retro::turn_on(cx),
        Mr3::Retro => mr3_retro::turn_off(cx),
        Mr3::Messenger | Mr3::IdleGames | Mr3::Playground => {}
    }
}

/// Idle Games' clock while its panel is open.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    mr3_idle::set_root(app.client.root());
    if app.mr3.panel == Some(Panel::Idle) {
        vec![iced::time::every(Duration::from_secs(1)).map(|_| Message::Mr3(Event::Tick))]
    } else {
        Vec::new()
    }
}

/// Changes the progress with `change`, keeps it, and says what it says.
fn idle(app: &mut App, change: impl FnOnce(&mut Progress, u64) -> Option<String>) -> Task<Message> {
    let root = app.client.root().to_owned();
    let progress = app.mr3.idle.get_or_insert_with(|| Progress::read(&root));
    let now = backcord_core::clock::now_ms();
    progress.settle(now);
    let said = change(progress, now);
    progress.keep(&root);
    if let Some(said) = said {
        app.mr3.said = said;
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
                Panel::Idle => Mr3::IdleGames,
                Panel::Playground => Mr3::Playground,
            };
            if !plugins::is_on(&app.layout.prefs, plugin) {
                return Task::none();
            }
            app.mr3.panel = Some(panel);
            match panel {
                Panel::Idle => {
                    app.mr3.idle = Some(Progress::read(app.client.root()));
                    app.mr3.said.clear();
                }
                Panel::Playground => mr3_play::opened(app),
            }
            app.sync()
        }
        Event::Close => {
            if app.mr3.panel == Some(Panel::Playground) {
                mr3_play::closed(app);
            }
            app.mr3.panel = None;
            app.mr3.idle = None;
            app.sync()
        }
        Event::IdleTab(tab) => {
            app.mr3.tab = tab;
            app.mr3.said.clear();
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
            if let Some(progress) = &mut app.mr3.idle
                && progress.settle(now)
            {
                progress.keep(app.client.root());
            }
            Task::none()
        }
        Event::Play(act) => mr3_play::update(app, act),
        Event::Buddy { user, room } => {
            let windows = plugins::text_of(&app.layout.prefs, plugins::MSN_WINDOWS) != "off";
            match room {
                Some(room) if windows && crate::chatwin::offers(app) => {
                    return crate::chatwin::open(app, &room);
                }
                Some(room) => app.client.dispatch(Action::SelectRoom(room)),
                None => app.client.dispatch(Action::MessagePerson(user)),
            }
            app.sync()
        }
        Event::Nudge(room) => {
            if !plugins::is_on(&app.layout.prefs, Mr3::Messenger) {
                return Task::none();
            }
            app.client.dispatch(Action::SelectRoom(room.clone()));
            crate::mq9::send_now(app, mr3_msn::nudge_words(), None);
            // Shaken here too, as the old messengers did, but once.
            let now = backcord_core::clock::now_ms() / 1000;
            app.mr3.nudges.may_shake(&room, now);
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
            let kept = mr3_msn::fold(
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
            app.mr3.shaking = false;
            Task::none()
        }
        Event::Shake(at, origin) => step(app, at, origin),
        Event::RetroApply => {
            if plugins::is_on(&app.layout.prefs, Mr3::Retro) {
                let mut cx = crate::ctx::cx!(app);
                mr3_retro::turn_on(&mut cx);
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
        backcord_core::sounds::play_made(mr3_msn::buzz(), 0.6, None);
    }
    if plugins::text_of(prefs, plugins::MSN_SHAKE) == "off" || app.mr3.shaking || !app.can_shake() {
        return Task::none();
    }
    let Some(id) = app.shell.window else {
        return Task::none();
    };
    app.mr3.shaking = true;
    iced::window::position(id).map(|at| Message::Mr3(Event::ShakeFrom(at)))
}

/// The window at step `at` of a shake from `origin`.
fn step(app: &mut App, at: u8, origin: Point) -> Task<Message> {
    let Some(id) = app.shell.window else {
        app.mr3.shaking = false;
        return Task::none();
    };
    let (x, y) = mr3_msn::shake_offset(at);
    let moved = iced::window::move_to(id, Point::new(origin.x + x, origin.y + y));
    if at + 1 >= mr3_msn::SHAKE_STEPS {
        app.mr3.shaking = false;
        return moved;
    }
    Task::batch([
        moved,
        after(SHAKE_STEP, Message::Mr3(Event::Shake(at + 1, origin))),
    ])
}

/// After each change: a nudge in the conversation shown.
pub fn sync(app: &mut App) -> Task<Message> {
    if mr3_msn::heard(app) {
        shake(app)
    } else {
        Task::none()
    }
}

/// A notification the core raised: a nudge in another conversation.
pub fn alerted(app: &mut App, room: &str, body: &str) -> Task<Message> {
    if mr3_msn::alerted(app, room, body) {
        shake(app)
    } else {
        Task::none()
    }
}

/// The dialog, while a panel is open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let panel = app.mr3.panel?;
    let ctx = app.ctx();
    let close = Message::Mr3(Event::Close);
    let (title, mut body, width) = match panel {
        Panel::Idle => (
            tr("Idle Games"),
            mr3_idle::view(ctx, app.mr3.idle.as_ref()?, app.mr3.tab, &app.mr3.said),
            IDLE_WIDTH,
        ),
        Panel::Playground => (
            tr("Plugin Playground"),
            mr3_play::view(ctx, &app.mr3.play),
            PLAY_WIDTH,
        ),
    };
    body.insert(0, ctx.look.dialog_head(title, close.clone()));
    Some(ctx.look.framed(body, width, close))
}
