//! Apps' commands in the composer: `/` opens the list of the commands that
//! fit the channel over the composer, by app, with a rail of the apps beside
//! it, or says they're coming or that none match; with a command picked, its
//! name and its options stand on the composer's own line, a pill each, the
//! text in the pill of the one being written, and the list offers the values
//! that option may take. The optional ones wait
//! behind "+N more". Tab, Shift+Tab and the arrows past a value's ends move
//! between the pills, Enter runs
//! the command (or, on a file option without one, picks the file), Escape
//! stops writing it, and Backspace in an empty option goes back to the one
//! before, and from the first puts the command's name back. What they show
//! and do is the core's (`application/slash.rs`): the draft carries the `/`
//! query and each option's text, `Action::Send` runs the command.
//!
//! The channel's composer and the one beside each write a command of their
//! own, in their own room: what's here is told which one it serves. The list
//! shows over the one typed in last ([`crate::suggest::Suggest`]).

use backcord_core::application::{
    Action, AppState, BUILT_IN_SECTION, CommandDraft, CommandRow, FREQUENT_SECTION, SAVED_SECTION,
};
use std::{cell::Cell, collections::BTreeMap, ops::Range, rc::Rc, time::Instant};

use iced::{
    Alignment, Color, Element, Length, Padding, Point, Rectangle, Size, Task,
    widget::{
        button, column, container, mouse_area, operation, row, scrollable::AbsoluteOffset, text,
        tooltip,
    },
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    composer::{Event, Writing},
    controls::lit_style,
    field::{Field, Inline},
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::rounded,
    widgets::{come, motion},
};

/// A row of the list, and how many show at once.
const ROW: f32 = 44.0;
const SHOWN: usize = 8;
/// The list's scrollable, which the arrows move to keep the lit row in
/// view.
const LIST: &str = "command-list";
/// A section's name over its commands, and the one kept over the list, as
/// tall, for one to push the other up; an option's line with no list.
const HEADER: f32 = 28.0;
const HEADING: f32 = HEADER;
const BAR: f32 = 36.0;
/// The rail of apps beside the list: its width, and each one's slot.
const RAIL: &str = "command-rail";
const RAIL_WIDTH: f32 = 44.0;
const RAIL_SLOT: f32 = 40.0;
/// How light the ground of the rail's mark is.
const MARK: f32 = 0.24;
/// How long a scroll to a row or a section is taken to last at most: past
/// it, where the list says it is counts again.
const ON_ITS_WAY: std::time::Duration = std::time::Duration::from_millis(500);
/// How far below its place a pill, or what's over the composer, comes from.
const RISE: f32 = 6.0;
/// A pill's height, its text's size (the field's) and how light its ground
/// is, at rest and while it's written.
pub const PILL: f32 = 26.0;
const INK: u32 = 16;
const REST: f32 = 0.09;
const LIT: f32 = 0.2;
/// The widest a name shows in its pill, and a value that isn't written: the
/// field has it whole.
const NAME_MOST: f32 = 200.0;
const VALUE_MOST: f32 = 240.0;
/// The widest an app's name shows at the end of its command's row.
const SOURCE_MOST: f32 = 160.0;

/// The room of the composer `which`; none for a field that writes no
/// commands.
pub fn room(state: &AppState, which: Writing) -> Option<&str> {
    match which {
        Writing::Draft => state.selected.as_deref(),
        Writing::Aside => state.aside.as_ref().map(|aside| aside.room.as_str()),
        _ => None,
    }
}

/// The command being written in the composer `which`.
pub fn command(state: &AppState, which: Writing) -> Option<&CommandDraft> {
    state.command_draft_in(room(state, which)?)
}

/// Whether the composer `which` has a command, or its `/` list open.
pub fn open_in(state: &AppState, which: Writing) -> bool {
    room(state, which).is_some_and(|room| {
        state.command_draft_in(room).is_some() || state.slash_query_in(room).is_some()
    })
}

/// `action`, one of a command's, for the composer `which`.
pub fn act(app: &mut App, which: Writing, action: Action) {
    app.client.dispatch(match which {
        Writing::Aside => Action::CommandBeside(Box::new(action)),
        _ => action,
    });
}

/// Enter with a command being written: a file option without its file
/// asks for one; otherwise the core runs it (`Action::Send`).
pub fn command_enter(app: &App, which: Writing) -> Option<Task<Message>> {
    let command = command(app.client.state(), which)?;
    let focused = command.focused;
    let option = command.options.get(focused);
    if option.is_some_and(|option| option.is_attachment() && option.file.is_none()) {
        return Some(command_file(app, which, focused));
    }
    None
}

/// Tab or Shift+Tab: the next or the last option.
pub fn command_tab(app: &mut App, which: Writing, back: bool) -> Task<Message> {
    let Some(command) = command(app.client.state(), which) else {
        return Task::none();
    };
    let stops = command.stops();
    let count = stops.len();
    if count == 0 {
        return Task::none();
    }
    let at = stops
        .iter()
        .position(|stop| *stop == command.focused)
        .unwrap_or(0);
    let next = stops[(at + if back { count - 1 } else { 1 }) % count];
    focus_option(app, which, next)
}

/// Left at the start of the option's text, or Right at its end: to the end of
/// the one before, or the start of the next; past the first and the last,
/// nowhere.
pub fn command_past(app: &mut App, which: Writing, back: bool) -> Task<Message> {
    let Some(command) = command(app.client.state(), which) else {
        return Task::none();
    };
    let stops = command.stops();
    let at = stops.iter().position(|stop| *stop == command.focused);
    let next = at.and_then(|at| {
        if back {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        }
    });
    let Some(next) = next.and_then(|next| stops.get(next).copied()) else {
        return Task::none();
    };
    let goes = focus_option(app, which, next);
    let field = crate::composer::writing(app.ctx(), which);
    field.caret_to(if back { usize::MAX } else { 0 });
    goes
}

/// Whether Enter runs the command though the options to add are listed:
/// nothing was typed to find one, nor the light moved to one.
pub fn waits(ctx: crate::ctx::Ctx<'_>, which: Writing) -> bool {
    let suggest = &ctx.composer.suggest;
    command(ctx.state, which).is_some_and(CommandDraft::on_more)
        && typed(ctx.state, which).trim().is_empty()
        && !(suggest.field == which && suggest.moved)
}

/// What the composer `which` holds: its draft, or its command's option's
/// text.
fn typed(state: &AppState, which: Writing) -> &str {
    room(state, which).map_or("", |room| state.composer_text(room))
}

/// The composer writes option `index`, the caret at its text's end.
pub fn focus_option(app: &mut App, which: Writing, index: usize) -> Task<Message> {
    app.composer.suggest.set_index(0);
    act(app, which, Action::FocusCommandOption(index));
    app.sync()
}

/// A file option's file, from the same dialog as the composer's files.
pub fn command_file(app: &App, which: Writing, index: usize) -> Task<Message> {
    let Some(command) = command(app.client.state(), which).map(CommandDraft::id) else {
        return Task::none();
    };
    Task::perform(
        async {
            crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Choose a file"))
                .pick_file()
                .await
                .map(|file| file.path().to_string_lossy().into_owned())
        },
        move |path| match path {
            Some(path) => Message::Write(Event::CommandFileChosen(command, index, path)),
            None => Message::Nothing,
        },
    )
}

/// Escape: the list closes, then the command stops being written. With
/// `back`, Backspace in an empty option: the one before is written, or
/// from the first the command's name goes back in the composer. Whether
/// there was a command or a list.
pub fn close_command(app: &mut App, which: Writing, back: bool) -> bool {
    let state = app.client.state();
    if !open_in(state, which) || (back && command(state, which).is_none()) {
        return false;
    }
    act(app, which, Action::CloseCommand(back));
    true
}

/// The icons of the apps whose commands are being written, on their
/// composers' lines.
pub fn command_icons(app: &App) -> impl Iterator<Item = String> + '_ {
    [Writing::Draft, Writing::Aside]
        .into_iter()
        .filter_map(move |which| {
            let (_, icon) = command(app.client.state(), which)?.app();
            icon.map(str::to_owned)
        })
}

/// The list that shows now, over the composer typed in last.
fn list_shown(app: &App) -> Option<Rc<CommandList>> {
    command_list(app.ctx(), app.composer.suggest.field)
}

/// The pictures the list shows: apps' icons, people's avatars.
pub fn command_pictures(app: &App) -> Vec<String> {
    list_shown(app)
        .map(|list| {
            let icons = list.rows.iter().filter_map(|row| row.icon.as_deref());
            let icons: std::collections::BTreeSet<&str> = icons.collect();
            icons.into_iter().map(str::to_owned).collect()
        })
        .unwrap_or_default()
}

/// Where each row of the list is, down from its top.
struct Places {
    tops: Vec<f32>,
    /// Each section's first row and where its header is: the first section
    /// has none in the list, as the heading over it names it.
    sections: Vec<(usize, f32)>,
    total: f32,
}

impl Places {
    fn of(rows: &[CommandRow]) -> Self {
        let mut places = Self {
            tops: Vec::with_capacity(rows.len()),
            sections: Vec::new(),
            total: 0.0,
        };
        for (index, row) in rows.iter().enumerate() {
            let last = index.checked_sub(1).map(|last| rows[last].section.as_str());
            if !row.section.is_empty() && last != Some(row.section.as_str()) {
                places.sections.push((index, places.total));
                if index > 0 {
                    places.total += HEADER;
                }
            }
            places.tops.push(places.total);
            places.total += ROW;
        }
        places
    }

    /// The list's height in view.
    fn view(&self) -> f32 {
        self.total.min(SHOWN as f32 * ROW)
    }

    /// The furthest down it goes.
    fn most(&self) -> f32 {
        self.total - self.view()
    }

    /// The furthest down a jump to a section goes: a short last one comes to
    /// the top too, over room that's gone as the list scrolls back up.
    fn reach(&self) -> f32 {
        let last = self.sections.iter().skip(1).next_back();
        last.map_or(0.0, |(_, top)| top + HEADER).max(self.most())
    }

    /// The section whose header comes in over the one named over the list
    /// scrolled to `offset`, and how far it has pushed that up.
    fn pushing(&self, offset: f32) -> Option<(usize, f32)> {
        let next = self.current(offset) + 1;
        let (_, top) = self.sections.get(next)?;
        let up = offset - top;
        (up > 0.0).then_some((next, up.min(HEADER)))
    }

    /// The section at the top of the list scrolled to `offset`.
    fn current(&self, offset: f32) -> usize {
        self.sections
            .iter()
            .rposition(|(_, top)| *top > 0.0 && top + HEADER <= offset + 0.5)
            .unwrap_or(0)
    }

    /// The rows from `from` to `to` down the list, those partly in too.
    fn between(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let first = self.tops.partition_point(|top| top + ROW <= from);
        let last = self.tops.partition_point(|top| *top < to);
        first.min(last)..last
    }
}

/// The list over the composer, lit at `lit` (none past its end): eight rows
/// in view, the rest a wheel or the arrows away, and the rail of its
/// sections. Only the rows near the view are built, as a server's apps may
/// bring hundreds of commands.
pub fn command_list_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    which: Writing,
    shown: &CommandList,
    lit: usize,
) -> iced::widget::Column<'a, Message> {
    let theme = ctx.look.theme;
    let (rows, places) = (&shown.rows[..], &shown.places);
    let command = command(ctx.state, which);
    let commands = command.is_none();
    // The words of a row in the narrow composer beside keep most of it.
    let source = commands.then_some(match which {
        Writing::Aside => (ctx.aside_width / 4.0).min(SOURCE_MOST),
        _ => SOURCE_MOST,
    });
    let view = places.view();
    let offset = ctx.composer.suggest.command_offset;
    let offset = offset.min(places.reach()).max(0.0);
    let current = places.current(offset);
    let focused = command.and_then(|command| command.options.get(command.focused));
    let named = |at: usize| {
        let (first, _) = places.sections.get(at)?;
        let head = container(section_head(ctx, &rows[*first]))
            .padding([0, 6])
            .height(HEADER)
            .align_y(Alignment::Center);
        Some(head)
    };
    let top: Element<'a, Message> = if let Some(head) = named(current) {
        // The next one's header, coming up under it, pushes it out.
        let mut heads = crate::widgets::Rows::new(HEADING).clipped();
        let pushing = places.pushing(offset);
        let up = pushing.map_or(0.0, |(_, up)| up);
        heads.push(current as u64, -up, HEADER, head);
        if let Some((next, head)) = pushing.and_then(|(next, _)| Some((next, named(next)?))) {
            heads.push(next as u64, HEADER - up, HEADER, head);
        }
        heads.into()
    } else if let Some(option) = focused.filter(|_| !rows.is_empty()) {
        option_head(ctx, option)
    } else {
        text(backcord_iced_kit::i18n::t(shown.heading.as_str()))
            .size(12)
            .font(BOLD)
            .color(theme.muted)
            .into()
    };
    // A section's header has its own room at its sides.
    let sides = if places.sections.is_empty() { 6 } else { 0 };
    let mut list = column![
        container(top)
            .padding([0, sides])
            .height(HEADING)
            .align_y(Alignment::Center)
    ];
    if rows.is_empty() {
        let room = room(ctx.state, which);
        if commands && room.is_some_and(|room| ctx.state.app_commands.loading(room)) {
            list = list.push(skeleton(theme));
        }
        return list.padding(6);
    }
    let margin = crate::sync::MARGIN;
    let mut built = crate::widgets::Rows::new(places.total.max(offset + view));
    for (at, (first, top)) in places.sections.iter().enumerate().skip(1) {
        if top + HEADER > offset - margin
            && *top < offset + view + margin
            && let Some(head) = named(at)
        {
            built.push(u64::MAX - *first as u64, *top, HEADER, head);
        }
    }
    for index in places.between(offset - margin, offset + view + margin) {
        built.push(
            index as u64,
            places.tops[index],
            ROW,
            command_row(ctx, index, &rows[index], source, index == lit),
        );
    }
    // The lit row's ground, which glides to the next one lit; with none, it's
    // there to come from.
    let (ground, top) = match places.tops.get(lit) {
        Some(top) => (theme.active, *top),
        None => (Color::TRANSPARENT, 0.0),
    };
    let built = motion::thumb(
        built,
        move |size: Size| Rectangle::new(Point::new(0.0, top), Size::new(size.width, ROW)),
        lit,
        ground,
        6.0,
        shown.key,
    );
    // The pointer lights the row it moves to. It's told from the list's
    // foot, which stays where it is as the list grows and shrinks.
    let scrolls = mouse_area(
        crate::widgets::scroll_view(built)
            .id(LIST)
            .height(view)
            .on_scroll(|viewport| {
                Message::Write(Event::CommandsScrolled(viewport.absolute_offset().y))
            }),
    )
    .on_move(move |at| Message::Write(Event::CommandPointer(Point::new(at.x, view - at.y))));
    list = list.push(scrolls);
    if places.sections.len() < 2 {
        return list.padding(6);
    }
    // At the list's foot the last sections can't come to its top: the lit
    // row's is marked.
    let of_lit = places
        .sections
        .iter()
        .rposition(|(first, _)| *first <= lit)
        .filter(|_| lit < rows.len() && offset + 0.5 >= places.most())
        .unwrap_or(current);
    let rail = rail(ctx, shown, current.max(of_lit));
    column![row![rail, list.width(Length::Fill)].spacing(6)].padding(6)
}

/// The rail: each section's icon, the one read marked, its name in a
/// tooltip; a click goes there. An icon grows a little under the pointer, and
/// the mark slides from one to the next.
fn rail<'a>(ctx: crate::ctx::Ctx<'a>, shown: &CommandList, current: usize) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (rows, places) = (&shown.rows[..], &shown.places);
    let side = RAIL_SLOT - 4.0;
    let mut icons = column![].spacing(4);
    for (at, (first, _)) in places.sections.iter().enumerate() {
        let hover = if at == current {
            Color::TRANSPARENT
        } else {
            theme.hover
        };
        let name = section_name(&rows[*first]);
        let face = container(section_face(ctx, &rows[*first], 26)).center(side);
        let icon = button(come::swell(face, 1.12))
            .padding(0)
            .on_press(Message::Write(Event::CommandSection(at)))
            .style(lit_style(None, hover, 10.0))
            .by_keys(name.clone(), theme.text);
        icons = icons.push(
            tooltip(
                icon,
                crate::controls::tip(theme, name),
                tooltip::Position::Right,
            )
            .gap(8),
        );
    }
    let icons = motion::thumb(
        icons,
        move |_| {
            let top = current as f32 * RAIL_SLOT;
            Rectangle::new(Point::new(0.0, top), Size::new(side, side))
        },
        current,
        // Clear at a glance: the list's own lit ground was hardly seen.
        theme.wash(MARK),
        10.0,
        shown.key,
    );
    container(
        crate::widgets::scroll_view(icons)
            .id(RAIL)
            .height(HEADING + places.view()),
    )
    .width(RAIL_WIDTH)
    .into()
}

/// A section's name: "Frequently Used", its app's, "Built-In" or "Saved
/// Replies".
fn section_name(row: &CommandRow) -> String {
    match row.section.as_str() {
        FREQUENT_SECTION => backcord_iced_kit::i18n::tr("Frequently Used").to_owned(),
        BUILT_IN_SECTION => backcord_iced_kit::i18n::tr("Built-In").to_owned(),
        SAVED_SECTION => backcord_iced_kit::i18n::tr("Saved Replies").to_owned(),
        _ => row.app.clone(),
    }
}

/// A section's icon, `size` across.
fn section_face<'a>(ctx: crate::ctx::Ctx<'a>, row: &CommandRow, size: u16) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let icon = match row.section.as_str() {
        FREQUENT_SECTION => Icon::Clock,
        BUILT_IN_SECTION => Icon::Slash,
        SAVED_SECTION => Icon::Bookmark,
        _ => {
            let side = f32::from(size);
            return ctx.avatar(row.icon.as_deref(), &row.app, side, side / 2.0, 1.0);
        }
    };
    if size > 20 {
        ctx.look.glyph(icon, 20, theme.secondary).into()
    } else {
        ctx.look.glyph(icon, 14, theme.secondary).into()
    }
}

/// A section's icon and name, over its commands.
fn section_head<'a>(ctx: crate::ctx::Ctx<'a>, row: &CommandRow) -> Element<'a, Message> {
    row![
        section_face(ctx, row, 16),
        crate::elide::elide(section_name(row))
            .size(12)
            .font(BOLD)
            .color(ctx.look.theme.muted),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// The option being written: its name and what it's for.
fn option_head<'a>(
    ctx: crate::ctx::Ctx<'a>,
    option: &'a backcord_core::application::OptionDraft,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    // The name has the room first, as in a command's row.
    row![
        crate::elide::elide(option.name.as_str())
            .size(13)
            .font(BOLD)
            .color(theme.text),
        crate::elide::elide(option.description.as_str())
            .size(13)
            .color(theme.muted),
    ]
    .spacing(8)
    .width(Length::Shrink)
    .align_y(Alignment::Center)
    .into()
}

/// Over the composer while an option is written with no list to show: what
/// the option is, or that none to add fits what's typed.
pub fn option_bar<'a>(ctx: crate::ctx::Ctx<'a>, which: Writing) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let command = command(ctx.state, which)?;
    let said: Element<'a, Message> = match command.options.get(command.focused) {
        Some(option) => option_head(ctx, option),
        None if command.on_more() && !typed(ctx.state, which).trim().is_empty() => {
            text(backcord_iced_kit::i18n::tr("No options match your search"))
                .size(13)
                .color(theme.muted)
                .into()
        }
        None => return None,
    };
    let (ground, edge) = (theme.raised, theme.edge);
    let said = container(said)
        .padding([0, 12])
        .width(Length::Fill)
        .height(BAR)
        .align_y(Alignment::Center)
        .clip(true);
    Some(over_field(said, ground, edge))
}

/// What shows over a field, a list of suggestions or a line, on its panel: it
/// rises as it comes, and its height goes to each new one. Closing, it goes
/// as a menu does (`Popover`).
pub fn over_field<'a>(
    shown: impl Into<Element<'a, Message>>,
    ground: Color,
    edge: Color,
) -> Element<'a, Message> {
    let panel = container(crate::widgets::unroll::eases(shown))
        .width(Length::Fill)
        .style(move |_| crate::style::panel(ground, edge, 8.0));
    come::appear(panel, come::How::Rise(RISE))
}

/// Rows the shape of commands, while they're on their way.
fn skeleton<'a>(theme: &crate::theme::Theme) -> Element<'a, Message> {
    use crate::widgets::skeleton::face_row;
    let mut rows = column![].padding(Padding::ZERO.left(8));
    for (name, description) in [(72.0, 180.0), (96.0, 140.0), (60.0, 210.0), (84.0, 160.0)] {
        rows = rows.push(
            face_row(theme, 24.0, 12.0, &[(name, 10.0), (description, 8.0)])
                .spacing(10)
                .height(ROW)
                .align_y(Alignment::Center),
        );
    }
    rows.into()
}

/// Where the list goes on its own, from its last report's distance to there,
/// and since when.
#[derive(Clone, Copy, Debug)]
pub struct Going {
    to: f32,
    left: f32,
    since: Instant,
}

impl Going {
    /// The list says it's at `offset`: whether it's still on its way, as it's
    /// nearer than it last was. The rows round where it goes are built, and
    /// the rail's mark is there already.
    fn nearer(&mut self, offset: f32) -> bool {
        let left = (offset - self.to).abs();
        let nearer = left < self.left && self.on_its_way();
        self.left = left;
        nearer
    }

    fn on_its_way(&self) -> bool {
        self.since.elapsed() < ON_ITS_WAY
    }
}

/// The list goes smoothly to `to`, from no further off than the rows built
/// round it.
fn glide_list(app: &mut App, to: f32) -> Task<Message> {
    let suggest = &mut app.composer.suggest;
    suggest.command_offset = to;
    suggest.going = Some(Going {
        to,
        left: f32::INFINITY,
        since: Instant::now(),
    });
    crate::widgets::glide_to(LIST, to, crate::sync::MARGIN)
}

fn scroll_list(app: &mut App, to: f32) -> Task<Message> {
    app.composer.suggest.command_offset = to;
    app.composer.suggest.going = None;
    operation::scroll_to(
        LIST,
        AbsoluteOffset {
            x: None,
            y: Some(to),
        },
    )
}

/// The rail shows the section at the list's top, in its middle where it
/// can.
fn rail_follows(places: &Places, offset: f32) -> Task<Message> {
    let (count, view) = (places.sections.len() as f32, HEADING + places.view());
    let middle = (places.current(offset) as f32 + 0.5) * RAIL_SLOT - view / 2.0;
    let most = (count * RAIL_SLOT - 4.0 - view).max(0.0);
    crate::widgets::glide_to(RAIL, middle.min(most).max(0.0), f32::INFINITY)
}

/// The list was scrolled: the rail follows it to another section.
pub fn scrolled(app: &mut App, offset: f32) -> Task<Message> {
    let suggest = &mut app.composer.suggest;
    if let Some(going) = &mut suggest.going {
        if going.nearer(offset) {
            return Task::none();
        }
        suggest.going = None;
    }
    let was = std::mem::replace(&mut suggest.command_offset, offset);
    let Some(list) = list_shown(app) else {
        return Task::none();
    };
    let places = &list.places;
    if places.sections.is_empty() || places.current(was) == places.current(offset) {
        return Task::none();
    }
    rail_follows(places, offset)
}

/// A click on the rail: section `at` comes to the list's top, its first
/// command lit.
pub fn to_section(app: &mut App, at: usize) -> Task<Message> {
    let Some(list) = list_shown(app) else {
        return Task::none();
    };
    let places = &list.places;
    let Some(&(first, top)) = places.sections.get(at) else {
        return Task::none();
    };
    app.composer.suggest.set_index(first);
    let to = if at == 0 { 0.0 } else { top + HEADER };
    Task::batch([rail_follows(places, to), glide_list(app, to)])
}

/// The pointer is `at` over the list, up from its foot: the row there is
/// lit, once the pointer moved. A list that opens, or scrolls, under a still
/// one leaves the light where the keys put it.
pub fn pointed(app: &mut App, at: Point) {
    let last = app.composer.suggest.pointer.replace(at);
    let going = app.composer.suggest.going;
    if last.is_none_or(|last| last == at) || going.is_some_and(|going| going.on_its_way()) {
        return;
    }
    let Some(list) = list_shown(app) else {
        return;
    };
    let places = &list.places;
    let suggest = &mut app.composer.suggest;
    let offset = suggest.command_offset.min(places.reach()).max(0.0);
    let down = offset + places.view() - at.y;
    let row = places.between(down, down + 0.1).next();
    if let Some(row) = row.filter(|row| places.tops[*row] <= down) {
        suggest.point_to(row);
    }
}

/// The keys moved the light to `lit`: the list scrolls as little as keeps
/// it in view.
pub fn keep_lit_in_view(app: &mut App, lit: usize) -> Task<Message> {
    let Some(list) = list_shown(app) else {
        return Task::none();
    };
    let places = &list.places;
    let Some(&top) = places.tops.get(lit) else {
        return Task::none();
    };
    let view = places.view();
    let offset = app.composer.suggest.command_offset;
    let offset = offset.min(places.reach()).max(0.0);
    let next = if top < offset {
        top
    } else if top + ROW > offset + view {
        top + ROW - view
    } else {
        return Task::none();
    };
    let goes = glide_list(app, next);
    if places.current(offset) == places.current(next) {
        return goes;
    }
    Task::batch([goes, rail_follows(places, next)])
}

/// The list back at its top, as a command picked gives it over to the
/// values of its options: its rows are built from the top again, and
/// the list itself, still scrolled, is put there with them.
pub fn list_to_top(app: &mut App) -> Task<Message> {
    scroll_list(app, 0.0)
}

/// A command, its app's name at most `source` wide, or, with none, a value of
/// the focused option, in the list.
fn command_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    choice: &CommandRow,
    source: Option<f32>,
    on: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let commands = source.is_some();
    let source_most = source.unwrap_or(SOURCE_MOST);
    let mut face = row![]
        .spacing(10)
        .align_y(Alignment::Center)
        .height(Length::Fill);
    if commands && (choice.built_in || choice.saved) {
        let ground = theme.wash(REST);
        let icon = if choice.saved {
            Icon::Bookmark
        } else {
            Icon::Slash
        };
        face = face.push(
            container(ctx.look.glyph(icon, 14, theme.muted))
                .center(24)
                .style(move |_| rounded(ground, 12)),
        );
    } else if commands {
        // The app's icon or, without one, its letter, as in the rail.
        face = face.push(ctx.avatar(choice.icon.as_deref(), &choice.app, 24.0, 12.0, 1.0));
    } else if let Some(icon) = &choice.icon {
        face = face.push(ctx.avatar(Some(icon), &choice.name, 24.0, 12.0, 1.0));
    }
    let name = crate::elide::elide(format!(
        "{}{}",
        if commands { "/" } else { "" },
        choice.name
    ))
    .size(14)
    .font(SEMIBOLD)
    .color(theme.text);
    let takes = if on {
        options_of(choice)
    } else {
        String::new()
    };
    let mut words = if takes.is_empty() {
        column![name]
    } else {
        // The lit one says what it takes, after its name, which has the room
        // first: as wide as its parts, the row lays them out in order.
        let takes = crate::elide::elide(takes).size(12).color(theme.muted);
        column![
            row![name, takes]
                .spacing(8)
                .width(Length::Shrink)
                .align_y(Alignment::Center)
        ]
    };
    if !choice.description.is_empty() {
        // A built-in command's is Discord's, in the window's language.
        let description = if choice.built_in {
            backcord_iced_kit::i18n::t(&choice.description)
        } else {
            choice.description.clone()
        };
        words = words.push(crate::elide::elide(description).size(12).color(theme.muted));
    }
    face = face.push(container(words).width(Length::Fill).clip(true));
    // Where it comes from: its app, Discord's "Built-In", or the person's.
    let source = if choice.built_in {
        backcord_iced_kit::i18n::tr("Built-In").to_owned()
    } else if choice.saved {
        backcord_iced_kit::i18n::tr("Saved Replies").to_owned()
    } else {
        choice.app.clone()
    };
    if !source.is_empty() {
        face = face.push(
            container(
                crate::elide::elide(source)
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.muted),
            )
            .width(Length::Shrink)
            .max_width(source_most)
            .clip(true),
        );
    }
    // The lit one's ground is the list's, gliding under it.
    let hover = if on { Color::TRANSPARENT } else { theme.hover };
    button(face)
        .padding(Padding::ZERO.left(8).right(10))
        .width(Length::Fill)
        .height(ROW)
        .on_press(Message::Write(Event::Suggestion(index)))
        .style(lit_style(None, hover, 6.0))
        .into()
}

/// What a command takes: its required options' names, and how many more.
fn options_of(choice: &CommandRow) -> String {
    let mut takes = choice.required.join("  ");
    if choice.optional > 0 {
        if !takes.is_empty() {
            takes.push_str("  ");
        }
        takes += &*backcord_iced_kit::i18n::tf("+{} optional", &[choice.optional.to_string()]);
    }
    takes
}

/// The list over the composer as it's worked out: its rows, what it says
/// over them, where each is, and a number for what it was asked, the same
/// while only its light and place change.
pub struct CommandList {
    pub rows: Vec<CommandRow>,
    pub heading: String,
    places: Places,
    key: u64,
}

/// What the list comes from: the room, the `/` query or the option being
/// written and its text, and whether the commands are on their way.
#[derive(PartialEq)]
struct Asked {
    room: String,
    query: Option<String>,
    option: Option<(u64, usize, String)>,
    loading: bool,
    failed: Option<String>,
}

impl Asked {
    fn of(state: &AppState, room: &str) -> Self {
        let written = |command: &CommandDraft| {
            let typed = state.composer_text(room).to_owned();
            (command.serial, command.focused, typed)
        };
        Self {
            room: room.to_owned(),
            query: state.slash_query_in(room).map(str::to_owned),
            option: state.command_draft_in(room).map(written),
            loading: state.app_commands.loading(room),
            failed: state.app_commands.error(room).map(str::to_owned),
        }
    }

    fn key(&self) -> u64 {
        motion::key(&(&self.room, &self.query, &self.option))
    }
}

/// The list last worked out, and what for: a server's apps may bring
/// thousands of commands, which every view, key and move of the pointer
/// would go through again. Each sync lets go of it
/// ([`crate::suggest::mentions_sync`]).
#[derive(Default)]
pub struct Listed(std::cell::RefCell<Option<(Asked, Option<Rc<CommandList>>)>>);

impl Listed {
    pub fn forget(&mut self) {
        *self.0.get_mut() = None;
    }
}

/// What the window keeps of a composer's command: its list as last worked
/// out, and its pills.
#[derive(Default)]
pub struct Kept {
    pub listed: Listed,
    pub pills: Pills,
}

/// The rows and heading of the list over the composer `which`, while it's
/// open: the commands of the `/` picker (perhaps none, with why), or the
/// focused option's values.
pub fn command_list(ctx: crate::ctx::Ctx<'_>, which: Writing) -> Option<Rc<CommandList>> {
    let state = ctx.state;
    let room = room(state, which).filter(|_| open_in(state, which))?;
    let asked = Asked::of(state, room);
    let kept = &ctx.composer.suggest.kept(which).listed.0;
    if let Some((known, list)) = &*kept.borrow()
        && *known == asked
    {
        return list.clone();
    }
    let list = work_out(ctx, room, asked.key()).map(Rc::new);
    kept.replace(Some((asked, list.clone())));
    list
}

fn work_out(ctx: crate::ctx::Ctx<'_>, room: &str, key: u64) -> Option<CommandList> {
    let rows = ctx.app.command_rows_in(room);
    // The app was asked and has nothing for what's typed: said, rather than
    // a list that silently isn't there.
    let heading = if rows.is_empty() && ctx.state.no_options_match_in(room) {
        backcord_iced_kit::i18n::tr("No options match your search").to_owned()
    } else {
        let heading = ctx.app.command_heading_in(room, &rows);
        let open = if ctx.state.command_draft_in(room).is_some() {
            !rows.is_empty()
        } else {
            !heading.is_empty()
        };
        if !open {
            return None;
        }
        heading
    };
    Some(CommandList {
        places: Places::of(&rows),
        rows,
        heading,
        key,
    })
}

/// Since when each pill of the command being written is there, by its option
/// ("+N more" past the last), for it to ease in once.
#[derive(Default)]
pub struct Pills {
    command: u64,
    since: BTreeMap<usize, Cell<Option<Instant>>>,
}

impl Pills {
    /// Whose there are now, for the tests.
    #[cfg(test)]
    pub fn shown(&self) -> Vec<usize> {
        self.since.keys().copied().collect()
    }

    /// Takes in which show now: those new to it come in as they're drawn.
    pub fn follow(&mut self, command: Option<&CommandDraft>) {
        let Some(command) = command else {
            self.since.clear();
            return;
        };
        if self.command != command.serial {
            self.command = command.serial;
            self.since.clear();
        }
        let more = command.options.len();
        let shows = |index: usize| {
            if index == more {
                command.more() > 0
            } else {
                command.shows(index)
            }
        };
        self.since
            .retain(|index, _| *index <= more && shows(*index));
        for index in (0..=more).filter(|index| shows(*index)) {
            self.since.entry(index).or_default();
        }
    }
}

/// `pill`, option `index`'s, easing in when it's new.
fn eased<'a>(
    ctx: crate::ctx::Ctx<'a>,
    which: Writing,
    index: usize,
    pill: Element<'a, Message>,
) -> Element<'a, Message> {
    let since = ctx.composer.suggest.kept(which).pills.since.get(&index);
    come::enters(pill, since, come::How::Rise(RISE))
}

/// What stands on the composer's line with its field while a command is
/// written: the parts, the one the field comes before, and the parts in one
/// pill with it with that pill's ground.
pub struct Line<'a> {
    pub parts: Vec<Element<'a, Message>>,
    pub at: usize,
    pub pill: Option<(Range<usize>, Color)>,
}

/// The app's icon, the command's name and its options, each a pill of its
/// name and its value: the field is the value of the one being written. With
/// none written it ends the line, after "+N more". None without a command.
pub fn command_line<'a>(ctx: crate::ctx::Ctx<'a>, which: Writing) -> Option<Line<'a>> {
    let state = ctx.state;
    let command = command(state, which)?;
    let theme = ctx.look.theme;
    let (app, icon) = command.app();
    // Cut to the line: with its subcommands' a name may be longer.
    let name = crate::elide::elide(format!("/{}", command.name))
        .size(INK)
        .font(BOLD)
        .color(theme.text);
    let name = container(name).width(Length::Shrink);
    let on_line = |part: Element<'a, Message>| -> Element<'a, Message> {
        container(part)
            .height(PILL)
            .align_y(Alignment::Center)
            .into()
    };
    let mut line = Line {
        parts: vec![
            on_line(ctx.avatar(icon, app, 20.0, 10.0, 1.0)),
            on_line(name.into()),
        ],
        at: 0,
        pill: None,
    };
    let errors = state.option_errors(command);
    for (index, (option, error)) in command.options.iter().zip(errors).enumerate() {
        if !command.shows(index) {
            continue;
        }
        let value = option.shown();
        let press = Message::Write(if option.is_attachment() {
            Event::CommandFile(which, index)
        } else {
            Event::CommandOption(which, index)
        });
        // A file chosen by mistake goes with its X.
        let takes_off = option.file.as_ref().map(|_| {
            button(ctx.look.glyph(Icon::X, 12, theme.muted).exact())
                .padding(2)
                .on_press(Message::Write(Event::CommandFileChosen(
                    command.id(),
                    index,
                    String::new(),
                )))
                .style(lit_style(None, theme.hover, 4.0))
                .by_keys(backcord_iced_kit::i18n::tr("Remove attachment"), theme.text)
        });
        if index == command.focused {
            let first = line.parts.len();
            let name = button(option_name(ctx, option, false, 1.0))
                .padding(0)
                .on_press(press)
                .style(lit_style(None, Color::TRANSPARENT, 4.0))
                .by_keys(option.name.as_str(), theme.text);
            line.parts.push(eased(ctx, which, index, name));
            // What's typed is the field's; a file's name shows before it.
            if option.file.is_some() {
                line.parts.push(on_line(option_value(ctx, &value)));
            }
            line.at = line.parts.len();
            if let Some(takes_off) = takes_off {
                line.parts.push(on_line(takes_off));
            }
            line.pill = Some((first..line.parts.len(), theme.wash(LIT)));
        } else {
            let faint = !option.required && value.is_empty();
            let alpha = if faint { 0.6 } else { 1.0 };
            let mut face =
                row![option_name(ctx, option, value.is_empty(), alpha)].align_y(Alignment::Center);
            if !value.is_empty() {
                face = face.push(option_value(ctx, &value));
            }
            if let Some(takes_off) = takes_off {
                face = face.push(container(takes_off).padding(Padding::ZERO.right(4)));
            }
            let pill = pill_button(theme, face, press, theme.wash(REST * alpha));
            let pill = pill.by_keys(option.name.as_str(), theme.text);
            line.parts.push(eased(ctx, which, index, pill));
        }
        if let Some(error) = &error {
            let error = text(backcord_iced_kit::i18n::t(error))
                .size(12)
                .color(theme.danger_text);
            // As tall as a pill on one line, and taller where it wraps.
            line.parts.push(container(error).padding([5, 0]).into());
        }
    }
    if command.more() > 0 {
        let on = command.on_more();
        let (ground, ink) = if on {
            (LIT, theme.text)
        } else {
            (REST, theme.muted)
        };
        let more = backcord_iced_kit::i18n::tf("+{} more", &[command.more().to_string()]);
        let face = container(text(more.clone()).size(14).color(ink)).padding([0, 8]);
        let press = Message::Write(Event::CommandOption(which, command.options.len()));
        let pill = pill_button(theme, face, press, theme.wash(ground)).by_keys(more, theme.text);
        line.parts
            .push(eased(ctx, which, command.options.len(), pill));
    }
    if line.pill.is_none() {
        line.at = line.parts.len();
    }
    Some(line)
}

/// `field` on the line of the composer `which`, `tall` as it is with one line
/// of text: among the pills of `command`, or alone with `pad` round its
/// text. Always in the same widget, so the field keeps its state (the keys)
/// as a command comes and goes, whichever of its pills it's in.
pub fn with_field<'a>(
    ctx: crate::ctx::Ctx<'a>,
    which: Writing,
    field: Field<'a, Message>,
    command: Option<Line<'a>>,
    (tall, pad): (f32, Padding),
) -> Inline<'a, Message> {
    let field = field
        .tabs(command.is_some() || crate::saved_replies::filling(ctx, which))
        .enter_sends(waits(ctx, which) || crate::saved_replies::sends(ctx, which));
    match command {
        Some(line) => {
            // As tall as a pill, a line of 24 px in it.
            let field = field.padding(Padding::from([(PILL - 24.0) / 2.0, 6.0]));
            let round = Padding::from([(tall - PILL) / 2.0, 6.0]);
            Inline::among(field, line.parts, line.at, line.pill, round)
        }
        None => Inline::alone(field.padding(pad)),
    }
}

/// A pill of the composer's line, on `ground`, a little lighter under the
/// pointer.
fn pill_button<'a>(
    theme: &crate::theme::Theme,
    face: impl Into<Element<'a, Message>>,
    press: Message,
    ground: Color,
) -> button::Button<'a, Message> {
    let face = container(face)
        .height(Length::Fill)
        .align_y(Alignment::Center);
    button(face)
        .padding(0)
        .height(PILL)
        .on_press(press)
        .style(lit_style(Some(ground), theme.wash(LIT), 4.0))
}

/// An option's name, the darker part of its pill: all of it while it has
/// no value.
fn option_name<'a>(
    ctx: crate::ctx::Ctx<'a>,
    option: &'a backcord_core::application::OptionDraft,
    whole: bool,
    alpha: f32,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut face = row![].spacing(4).align_y(Alignment::Center);
    if option.is_attachment() {
        face = face.push(ctx.look.glyph(Icon::File, 14, theme.secondary));
    }
    let name = text(option.name.as_str())
        .size(INK)
        .color(crate::style::faded(theme.secondary, alpha))
        .wrapping(text::Wrapping::None);
    face = face.push(container(name).max_width(NAME_MOST).clip(true));
    let ground = Color {
        a: if theme.dark { 0.3 } else { 0.1 },
        ..Color::BLACK
    };
    let corners = if whole {
        iced::border::radius(4)
    } else {
        iced::border::left(4)
    };
    container(face)
        .padding([0, 6])
        .height(PILL)
        .align_y(Alignment::Center)
        .style(move |_| rounded(ground, corners))
        .into()
}

/// An option's value on one line, cut short: a long text ran past the
/// composer.
fn option_value<'a>(ctx: crate::ctx::Ctx<'a>, value: &str) -> Element<'a, Message> {
    let line: String = value
        .chars()
        .take(200)
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .collect();
    let long = line
        .chars()
        .map(|letter| if letter.is_ascii() { 8.0 } else { 16.0 })
        .sum::<f32>()
        > VALUE_MOST;
    let line = crate::elide::elide(line)
        .size(INK)
        .color(ctx.look.theme.text);
    let line = if long {
        container(line).width(VALUE_MOST)
    } else {
        container(line.shrink())
    };
    line.padding([0, 6]).into()
}

/// What the empty field says while a command is written: nothing in an
/// option's pill, as what it's for shows over the composer, but how to
/// choose a file.
pub fn command_placeholder(ctx: crate::ctx::Ctx<'_>, which: Writing) -> Option<String> {
    let command = command(ctx.state, which)?;
    Some(match command.options.get(command.focused) {
        None => backcord_iced_kit::i18n::t(format!("Press Enter to run /{}", command.name)),
        Some(option) if option.is_attachment() && option.file.is_none() => {
            backcord_iced_kit::i18n::t(format!("Press Enter to choose a file for {}", option.name))
        }
        Some(_) => String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sections of ten, one and two commands.
    fn places() -> Places {
        let row = |section: &str| CommandRow {
            app: section.to_owned(),
            icon: None,
            name: "command".to_owned(),
            description: String::new(),
            built_in: false,
            saved: false,
            section: section.to_owned(),
            required: Vec::new(),
            optional: 0,
        };
        let mut rows: Vec<CommandRow> = (0..10).map(|_| row("first")).collect();
        rows.extend([row("second"), row("third"), row("third")]);
        Places::of(&rows)
    }

    /// The next section's header pushes up the one over the list as it comes
    /// under it, and takes its place.
    #[test]
    fn a_sections_header_pushes_the_one_before_up() {
        let places = places();
        let second = 10.0 * ROW;
        assert_eq!(places.pushing(0.0), None);
        assert_eq!(places.pushing(second), None, "right under it");
        assert_eq!(places.current(second + 10.0), 0);
        assert_eq!(places.pushing(second + 10.0), Some((1, 10.0)));
        assert_eq!(places.current(second + HEADER), 1);
        assert_eq!(places.pushing(second + HEADER), None);
    }

    /// A jump to a last section too short to fill the list still puts it at
    /// the top, so the header and the rail's mark are its.
    #[test]
    fn a_short_last_section_comes_to_the_top() {
        let places = places();
        assert!(places.reach() > places.most());
        assert_eq!(places.current(places.reach()), 2);
        assert_eq!(places.pushing(places.reach()), None);
        assert_eq!(places.tops[11], places.reach(), "its first command");
    }
}
