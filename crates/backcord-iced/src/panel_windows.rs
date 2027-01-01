//! The member list, the search's results and a DM's profile, each in a
//! window of its own that can go to another screen: a second window of this
//! same BACKCORD, as a video popped out has, drawn from the same state, with
//! no process, connection or copy of its own.
//!
//! While one is out it isn't in the main window, whose chat takes its room;
//! it follows the open channel, and is back beside the chat once its window
//! closes. The menus and the cards opened from it show in its window; dialogs
//! and the full profile open in the main one, which comes forward. Nothing is
//! kept or drawn while none is out ([`Panels`] is empty).
//!
//! What a window's widgets send comes as [`Message::InPanel`], so what it
//! opens knows where it was asked for ([`begins`], [`ends`]).

use backcord_iced_kit::{
    i18n::tr,
    widgets::{ghost, press},
};
use iced::{
    Alignment, Element, Length, Point, Size, Task,
    keyboard::{self, key},
    widget::{Space, column, container, row, stack, text},
    window,
};

use crate::{
    app::{App, Message, focus},
    controls::IconButton,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    video_windows,
};

/// The bar over a panel in its own window: its place's name, and the buttons
/// that take it to another monitor and back.
pub const BAR: f32 = 40.0;

/// The smallest a window goes: a profile's card has room in it.
const LEAST: Size = Size::new(360.0, 480.0);

/// A panel that can go in a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Members,
    Search,
    Profile,
}

impl Panel {
    /// The size its window first opens at.
    fn first(self) -> Size {
        match self {
            Panel::Members | Panel::Profile => Size::new(380.0, 700.0),
            Panel::Search => Size::new(460.0, 760.0),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Panel::Members => tr("Members"),
            Panel::Search => tr("Search results"),
            Panel::Profile => tr("Profile"),
        }
    }

    /// What its window says where the open channel has none.
    fn none(self) -> &'static str {
        match self {
            Panel::Members => tr("This conversation has no member list."),
            Panel::Search => tr("Search in BACKCORD and the results show here."),
            Panel::Profile => tr("Open a direct message to see that person's profile here."),
        }
    }
}

/// What's done with a panel's window.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// Out in its window; one that's out comes to the front.
    Open(Panel),
    /// Back beside the chat.
    Close(Panel),
    /// A right press on the panel's button or its heading: its menu.
    Menu(Panel),
}

/// Which panels are out, for the views of the main window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub members: bool,
    pub profile: bool,
}

/// A window with a panel in it.
pub struct Open {
    pub id: window::Id,
    panel: Panel,
    size: Size,
    /// Its display's scale factor, once told.
    scale: Option<f32>,
    /// Where it was last pressed, in its own places.
    pressed: std::cell::Cell<Point>,
    /// What goes from it as it closes: drawn by its own frames.
    own: ghost::Own,
}

/// The windows with a panel in them.
#[derive(Default)]
pub struct Panels {
    open: Vec<Open>,
    /// The one with the keys.
    focused: Option<window::Id>,
    /// The one the message being taken in came from.
    acting: Option<window::Id>,
    /// Whose the menu open is, and the cards: none for the main window's.
    menu: Option<window::Id>,
    cards: Option<window::Id>,
    /// Those out as App Lock shut, which come back as it opens.
    pub(crate) back: Vec<Panel>,
    /// The account was left: they close at the next sync.
    leaving: bool,
    /// Whoever is dragged now was taken from one of them.
    pub dragged: bool,
}

impl Panels {
    pub fn is_out(&self, panel: Panel) -> bool {
        self.open.iter().any(|open| open.panel == panel)
    }

    pub fn out(&self) -> Out {
        Out {
            members: self.is_out(Panel::Members),
            profile: self.is_out(Panel::Profile),
        }
    }

    pub fn any(&self) -> bool {
        !self.open.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = window::Id> + '_ {
        self.open.iter().map(|open| open.id)
    }

    /// Those out, in the order they opened.
    pub fn shown(&self) -> Vec<Panel> {
        self.open.iter().map(|open| open.panel).collect()
    }

    fn of(&self, id: window::Id) -> Option<&Open> {
        self.open.iter().find(|open| open.id == id)
    }

    fn of_mut(&mut self, id: window::Id) -> Option<&mut Open> {
        self.open.iter_mut().find(|open| open.id == id)
    }

    /// The panel in the window `id`, and the window's size.
    pub fn sized(&self, id: window::Id) -> Option<(Panel, Size)> {
        self.of(id).map(|open| (open.panel, open.size))
    }

    /// The window the message being taken in came from, if it's one of these.
    pub fn acting(&self) -> Option<window::Id> {
        self.acting
    }

    pub fn focused(&self) -> Option<window::Id> {
        self.focused
    }

    /// Whether the menu open is the window `id`'s; none asks for the main
    /// one's.
    pub fn menu_in(&self, id: Option<window::Id>) -> bool {
        self.menu == id
    }

    /// The same of the cards open: a profile's, a role's, a server's.
    pub fn cards_in(&self, id: Option<window::Id>) -> bool {
        self.cards == id
    }

    /// Lets go of the window `id`.
    fn drop_window(&mut self, id: window::Id) {
        self.open.retain(|open| open.id != id);
        for held in [&mut self.focused, &mut self.menu, &mut self.cards] {
            if *held == Some(id) {
                *held = None;
            }
        }
    }

    /// The account was switched or signed out: they show its people.
    pub(crate) fn account_left(&mut self) {
        self.leaving = !self.open.is_empty();
        self.back.clear();
    }
}

pub fn is_panel(app: &App, id: window::Id) -> bool {
    app.panels.of(id).is_some()
}

/// Whether the member list shows anywhere: beside the chat, or in a window of
/// its own.
pub fn members_listed(app: &App) -> bool {
    crate::header::members_shown(app)
        || (app.header.members_available && app.panels.is_out(Panel::Members))
}

/// Whether panels go out from here: not from a chat window, which is a
/// window of one conversation already.
pub fn offered() -> bool {
    !crate::chatwin::is_child()
}

/// The button that takes `panel` out; none in its own window.
pub fn button<'a>(ctx: crate::ctx::Ctx<'a>, panel: Panel) -> Option<IconButton<'a, Message>> {
    (offered() && !ctx.open.apart).then(|| {
        ctx.look.icon_button(
            Icon::OwnWindow,
            tr("Open in Its Own Window"),
            Message::PanelWindow(Event::Open(panel)),
        )
    })
}

/// `child`, whose right press opens the menu of `panel`.
pub fn with_menu<'a>(child: Element<'a, Message>, panel: Panel) -> Element<'a, Message> {
    if !offered() {
        return child;
    }
    crate::widgets::RightPress::new(child, move |_| Message::PanelWindow(Event::Menu(panel))).into()
}

/// The row of a panel's menus that takes it out, or back.
pub fn menu_row(app: &App, panel: Panel) -> Option<MenuRow> {
    offered().then(|| {
        if app.panels.is_out(panel) {
            MenuRow::new(
                MenuAct::PanelWindow(panel, false),
                tr("Return to BACKCORD"),
                Icon::Minimize,
            )
        } else {
            MenuRow::new(
                MenuAct::PanelWindow(panel, true),
                tr("Open in Its Own Window"),
                Icon::OwnWindow,
            )
        }
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(panel) => open(app, panel),
        Event::Close(panel) => close(app, panel),
        Event::Menu(panel) => {
            let Some(row) = menu_row(app, panel) else {
                return Task::none();
            };
            app.win.menu = Some(Menu::new(app.pressed.get(), vec![row]));
            iced::widget::operation::focus(crate::app::NOBODY)
        }
    }
}

/// Opens `panel` in its window; one open comes to the front.
pub fn open(app: &mut App, panel: Panel) -> Task<Message> {
    if !offered() || app.lock.locked || app.shell.window.is_none() {
        return Task::none();
    }
    if let Some(open) = app.panels.open.iter().find(|open| open.panel == panel) {
        return forward(open.id);
    }
    // One hidden beside the chat shows, here and once it's back.
    let shows = match panel {
        Panel::Members if app.roster.hidden => {
            app.roster.hidden = false;
            app.layout.members_hidden = false;
            crate::layout::store(app.client.root(), "members_hidden", false);
            Task::none()
        }
        Panel::Profile if !app.client.state().profile_panel => {
            app.profile_event(crate::profile::Event::TogglePanel)
        }
        _ => Task::none(),
    };
    let mut settings = app.window_settings();
    let kept = app.layout.video_windows.unwrap_or_default().of(panel);
    let kept = video_windows::opens(app, kept, LEAST);
    let (size, at) = kept.map_or((panel.first(), None), |(size, at)| (size, Some(at)));
    settings.size = size;
    settings.min_size = Some(LEAST);
    // With a place it shows once it's there, and softly once its place is
    // covered.
    settings.visible = video_windows::made_visible(at);
    settings.decorations = true;
    settings.transparent = false;
    settings.position = window::Position::Centered;
    let (id, opened) = window::open(settings);
    app.panels.open.push(Open {
        id,
        panel,
        size,
        scale: None,
        pressed: Default::default(),
        own: Default::default(),
    });
    let opened = app
        .hide_opened(opened)
        .chain(video_windows::shows(id, at))
        .chain(App::read_scale(id));
    let moved = moved(app, panel, size.height);
    Task::batch([
        shows,
        opened.chain(moved).chain(video_windows::settles(id, false)),
        app.sync(),
        app.ask(),
    ])
}

/// `panel` goes to another window, `height` tall: its list, made anew there
/// at its top, goes back to where it was read, once the window is there.
fn moved(app: &mut App, panel: Panel, height: f32) -> Task<Message> {
    if panel != Panel::Members {
        return Task::none();
    }
    let read = app.roster.scroll.offset;
    app.roster.scroll = crate::sync::Scroll::new(height);
    crate::members::to(read)
}

/// The window `id` in front, minimized or behind others.
fn forward(id: window::Id) -> Task<Message> {
    Task::batch([window::minimize(id, false), window::gain_focus(id)])
}

/// Closes the window of `panel`, which is beside the chat again.
pub fn close(app: &mut App, panel: Panel) -> Task<Message> {
    let Some(id) = app
        .panels
        .open
        .iter()
        .find(|open| open.panel == panel)
        .map(|open| open.id)
    else {
        return Task::none();
    };
    let back = closed(app, id);
    Task::batch([video_windows::goes(id), back])
}

/// The window `id` is gone, closed here or by the desktop.
pub fn closed(app: &mut App, id: window::Id) -> Task<Message> {
    let Some((panel, _)) = app.panels.sized(id) else {
        return Task::none();
    };
    let shut = shut_open(app, id);
    app.panels.drop_window(id);
    let height = app.window.height;
    let moved = moved(app, panel, height);
    Task::batch([shut, app.sync(), app.ask(), moved])
}

/// Closes them all with the main window, or as nothing they show may be
/// seen.
pub fn close_all(app: &mut App) -> Task<Message> {
    app.panels.leaving = false;
    app.panels.back.clear();
    let ids: Vec<window::Id> = app.panels.ids().collect();
    if ids.is_empty() {
        return Task::none();
    }
    let mut tasks = Vec::new();
    for id in ids {
        tasks.push(shut_open(app, id));
        app.panels.drop_window(id);
        tasks.push(window::close(id));
    }
    let height = app.window.height;
    let moved = moved(app, Panel::Members, height);
    tasks.push(moved);
    Task::batch(tasks)
}

/// App Lock shut: they close, to come back as it opens.
pub fn lock(app: &mut App) -> Task<Message> {
    // Shut again while shut, those it closed first still come back.
    let mut back = std::mem::take(&mut app.panels.back);
    back.extend(app.panels.shown());
    let closed = close_all(app);
    app.panels.back = back;
    closed
}

/// App Lock opened: those it closed are back where they were.
pub fn unlock(app: &mut App) -> Task<Message> {
    let back = std::mem::take(&mut app.panels.back);
    Task::batch(back.into_iter().map(|panel| open(app, panel)))
}

/// After the core changed: with the account that had them left, or nobody
/// signed in, they close.
pub fn sync(app: &mut App) -> Task<Message> {
    if app.panels.any() && (app.panels.leaving || !crate::signin::workspace(app)) {
        return close_all(app);
    }
    app.panels.leaving = false;
    Task::none()
}

/// It took another size: more of its list may show.
pub fn resized(app: &mut App, id: window::Id, size: Size) -> Task<Message> {
    // Minimized, it has none.
    if size.width < 1.0 || size.height < 1.0 {
        return Task::none();
    }
    match app.panels.of_mut(id) {
        Some(open) if open.size != size => {
            open.size = size;
            app.ask()
        }
        _ => Task::none(),
    }
}

/// It opened on a display of this scale factor, or moved to one.
pub fn rescaled(app: &mut App, id: window::Id, scale: f32) {
    if let Some(open) = app.panels.of_mut(id) {
        open.scale = Some(scale);
    }
}

/// One of them took the keys or lost them: the menu open in another window
/// closes, as a press outside it does.
pub fn focused(app: &mut App, id: window::Id, focused: bool) -> Task<Message> {
    if focused {
        app.panels.focused = Some(id);
        return entered(app, Some(id));
    }
    if app.panels.focused == Some(id) {
        app.panels.focused = None;
    }
    Task::none()
}

/// The window `id` took the keys, none being the main one: what's open from
/// another closes.
pub fn entered(app: &mut App, id: Option<window::Id>) -> Task<Message> {
    if !app.panels.any() {
        return Task::none();
    }
    let mut tasks = Vec::new();
    if app.win.menu.is_some() && !app.panels.menu_in(id) {
        tasks.push(app.update(Message::Menu(crate::menus::Event::Close)));
    }
    if !app.panels.cards_in(id) {
        tasks.push(app.shut_cards());
    }
    Task::batch(tasks)
}

/// Closes the menu and the cards the window `id` shows.
fn shut_open(app: &mut App, id: window::Id) -> Task<Message> {
    if app.panels.menu == Some(id) {
        app.win.menu = None;
    }
    if app.panels.cards == Some(id) {
        return app.shut_cards();
    }
    Task::none()
}

/// Whether the button is still down for whoever is dragged from one of these
/// windows. One let go over another program is told to nobody: without this
/// the next click in the main window would move them.
pub fn still_held(app: &App) -> bool {
    !app.panels.dragged
        || app.sidebar.moving_person.is_none()
        || crate::desktop::desktop().mouse_held()
}

/// Where the menu and each card open are, by which one opened is told.
#[derive(Default, PartialEq)]
struct Floats {
    menu: Option<Point>,
    cards: [Option<Point>; 5],
}

impl Floats {
    fn of(app: &App) -> Self {
        let role = app.client.state().role.is_some();
        Self {
            menu: app.win.menu.as_ref().map(|menu| menu.at),
            cards: [
                app.profiles.card.as_ref().map(|card| card.at),
                app.cards.role_at.filter(|_| role),
                app.cards.server.as_ref().map(|(_, at)| *at),
                app.cards.expression.as_ref().map(|(_, on)| on.position()),
                app.win.tag_card.get().map(|card| card.at()),
            ],
        }
    }
}

/// How it was before a message: what was open, whether something in the main
/// window had the keys, which window acted; and the window that alone shows
/// what the message changes.
pub struct Began {
    floats: Floats,
    held: bool,
    outer: Option<window::Id>,
    only: Option<window::Id>,
}

/// Whether something that shows only in the main window wants to be seen.
fn holds_main(app: &App) -> bool {
    app.dialog_holds_keys()
        || app.win.picker.is_open()
        || app
            .profiles
            .shown
            .as_ref()
            .is_some_and(|shown| shown.look.view.large)
}

/// The window that alone shows what `message` changes: the pointer over a
/// list out in its window, the list scrolled, the window moved or resized.
fn shown_in(app: &App, message: &Message) -> Option<window::Id> {
    use crate::{members, shell};
    let id = match message {
        Message::InPanel(id, message) => match &**message {
            Message::Members(members::Event::Point(..) | members::Event::Scrolled(_))
            | Message::Nothing => *id,
            _ => return None,
        },
        Message::Shell(
            shell::Event::ResizedIn(id, _)
            | shell::Event::At(id, _)
            | shell::Event::Placed(id)
            | shell::Event::MonitorScaled(id, _),
        ) => *id,
        _ => return None,
    };
    (is_panel(app, id) && !app.dirty).then_some(id)
}

/// A message is about to be taken in. Nothing is noted with no panel out.
pub fn begins(app: &mut App, message: &Message) -> Option<Began> {
    if !app.panels.any() {
        return None;
    }
    let outer = app.panels.acting;
    let began = Began {
        floats: Floats::of(app),
        held: holds_main(app),
        outer,
        only: shown_in(app, message),
    };
    if let Message::InPanel(id, _) = message
        && let Some(open) = app.panels.of(*id)
    {
        // What opens at the press opens at this window's.
        app.pressed.set(open.pressed.get());
        app.panels.acting = Some(*id);
    }
    Some(began)
}

/// It was taken in: a menu or a card it opened is its window's, and a dialog
/// has the main window come forward.
pub fn ends(app: &mut App, began: Option<Began>, task: Task<Message>) -> Task<Message> {
    let Some(began) = began else {
        return task;
    };
    let acting = std::mem::replace(&mut app.panels.acting, began.outer);
    let now = Floats::of(app);
    if now.menu != began.floats.menu {
        app.panels.menu = acting.filter(|_| now.menu.is_some());
    }
    let opened = now
        .cards
        .iter()
        .zip(&began.floats.cards)
        .any(|(now, before)| now.is_some() && now != before);
    // Closed, one may still be drawn going, in its own window.
    if opened {
        app.panels.cards = acting;
    }
    if let Some(id) = began.only.filter(|_| !app.dirty) {
        iced_runtime::pictures::only(id);
    }
    let from_here = acting.or(app.panels.focused).is_some();
    if from_here
        && !began.held
        && holds_main(app)
        && let Some(main) = app.shell.window
    {
        return Task::batch([task, forward(main)]);
    }
    task
}

/// A key nothing in the window took, with the keys in one of these windows:
/// what's open from it has them first, Escape closes that, then the window;
/// Tab goes round its controls and the arrows through its rows. Discord's
/// shortcuts work as in the main window; typing goes nowhere, as the composer
/// isn't here. None with the keys in another window.
pub fn key(
    app: &mut App,
    pressed: &keyboard::Key,
    named: Option<key::Named>,
    modifiers: keyboard::Modifiers,
) -> Option<Task<Message>> {
    let id = app.panels.focused?;
    let (panel, _) = app.panels.sized(id)?;
    if app.win.menu.is_some() && app.panels.menu_in(Some(id)) {
        return Some(crate::menus::menu_key(app, named));
    }
    let plain = modifiers.is_empty();
    let shifted = modifiers == keyboard::Modifiers::SHIFT;
    let held = press::held();
    let task = match named {
        Some(key::Named::Escape) if app.panels.cards_in(Some(id)) => {
            app.shut_top_card().unwrap_or_else(|| close(app, panel))
        }
        Some(key::Named::Escape) => close(app, panel),
        Some(key::Named::Tab) if plain || shifted => focus::step(plain),
        Some(key::Named::ContextMenu) if plain => focus::menu(),
        Some(key::Named::F10) if shifted => focus::menu(),
        Some(key::Named::Enter | key::Named::Space) if plain && held == Some(press::Role::Link) => {
            focus::follow()
        }
        Some(way @ (key::Named::ArrowDown | key::Named::ArrowUp)) if plain => {
            let down = way == key::Named::ArrowDown;
            match held {
                Some(press::Role::Row { list, .. }) => focus::step_list(list, down),
                Some(role) if role.arrows() => focus::step_rows(down),
                None if panel == Panel::Members => focus::step_list(press::Listed::Members, down),
                _ => focus::step(down),
            }
        }
        Some(way @ (key::Named::Home | key::Named::End)) if plain => match held {
            Some(press::Role::Row { list, .. }) => focus::list_end(list, way == key::Named::End),
            _ => Task::none(),
        },
        _ => crate::shortcuts::of(pressed, modifiers)
            .map_or_else(Task::none, |shortcut| app.shortcut(shortcut)),
    };
    Some(task)
}

pub fn title(app: &App, id: window::Id) -> Option<String> {
    let (panel, _) = app.panels.sized(id)?;
    Some(format!("{} - BACKCORD", panel.name()))
}

/// The window `id`: its bar, its panel, and what's open from it.
pub fn view(app: &App, id: window::Id) -> Element<'_, Message> {
    let Some(open) = app.panels.of(id) else {
        return Space::new().into();
    };
    // Its ground is its own: nothing see-through, as over the background.
    let solid = app.solid_look.replace(true);
    let drawn = open.own.build(|| drawn(app, open));
    app.solid_look.set(solid);
    drawn.map(move |message| Message::InPanel(id, Box::new(message)))
}

fn drawn<'a>(app: &'a App, open: &'a Open) -> Element<'a, Message> {
    let focused = app.panels.focused == Some(open.id);
    let prefs = &app.layout.prefs;
    let mut ctx = app.ctx();
    ctx.look.theme = &app.theme_solid;
    ctx.look.window = open.size;
    ctx.scale = app.scale_in(open.scale);
    ctx.above = 0.0;
    ctx.pressed = &open.pressed;
    // As in the main window, which may be minimized while this one shows.
    ctx.plays = crate::when_animated::everywhere(
        prefs.animate,
        prefs.reduce_motion == Some(true),
        false,
        focused || app.shell.focused,
    );
    ctx.open.apart = true;
    let theme = ctx.look.theme;
    let shown = match open.panel {
        Panel::Members => app
            .header
            .members_available
            .then(|| crate::members::view(&app.roster, ctx)),
        Panel::Search => crate::search::view(&app.searching, ctx),
        Panel::Profile => app
            .header
            .profile_available
            .then(|| crate::profile::profile_panel_view(ctx))
            .flatten()
            .map(|panel| container(panel).center_x(Length::Fill).into()),
    };
    let shown = shown.unwrap_or_else(|| {
        container(
            text(open.panel.none())
                .size(14)
                .color(theme.muted)
                .align_x(Alignment::Center),
        )
        .padding(24)
        .center(Length::Fill)
        .into()
    });
    let other = video_windows::to_other(open.id).map(|other| {
        ctx.look
            .icon_button(Icon::Monitor, tr("Move to other monitor"), other)
            .below()
    });
    let bar = container(
        row![
            container(
                crate::elide::elide(app.header.name.as_str())
                    .size(14)
                    .font(crate::fonts::MEDIUM)
                    .color(theme.text),
            )
            .width(Length::Fill),
        ]
        .push(other)
        .push(
            ctx.look
                .icon_button(
                    Icon::Minimize,
                    tr("Return to BACKCORD"),
                    Message::PanelWindow(Event::Close(open.panel)),
                )
                .below(),
        )
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(iced::Padding::ZERO.left(16).right(10))
    .height(BAR)
    .align_y(Alignment::Center);
    let ground = theme.sidebar;
    let whole = container(column![bar, shown])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(ground));
    let layers = stack![whole]
        .extend(app.layers_beside(open.id, ctx))
        .width(Length::Fill)
        .height(Length::Fill);
    let content = crate::widgets::RightPress::spot(layers, &open.pressed).hears(focused);
    let content = crate::widgets::near::Near::new(content);
    let content = ghost::host(content, false);
    // Its controls are gone among with the keys here, and are none of the
    // main window's.
    let scope = if focused { focus::START } else { focus::APART };
    let content = stack![
        container(content).id(iced::widget::Id::new(scope)),
        container(Space::new()).id(iced::widget::Id::new(focus::END)),
    ];
    ghost::apart(content, &open.own)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message only its own window shows draws that one alone again.
    #[test]
    fn a_lists_scrolling_is_its_own_windows() {
        let (mut app, _folder) = crate::tests::preview();
        let point = || Message::Members(crate::members::Event::Point("1".into(), true));
        let _ = open(&mut app, Panel::Members);
        let id = app.panels.ids().next().expect("out");
        app.dirty = false;
        let inside = Message::InPanel(id, Box::new(point()));
        assert_eq!(shown_in(&app, &inside), Some(id));
        assert_eq!(shown_in(&app, &point()), None, "the main window's");
        let main = app.shell.window.expect("open");
        let at = |id| Message::Shell(crate::shell::Event::At(id, None));
        assert_eq!(shown_in(&app, &at(id)), Some(id));
        assert_eq!(shown_in(&app, &at(main)), None);
        let opens = Message::InPanel(id, Box::new(Message::PersonMenu("1".into(), Point::ORIGIN)));
        assert_eq!(
            shown_in(&app, &opens),
            None,
            "what it opens may be anywhere"
        );
        app.dirty = true;
        assert_eq!(shown_in(&app, &inside), None, "with the core changed");
    }

    #[test]
    fn a_drag_begun_in_the_main_window_is_never_asked_about() {
        let (app, _folder) = crate::tests::preview();
        assert!(!app.panels.dragged && still_held(&app));
    }
}
