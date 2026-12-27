//! The Board tab of the main profile's editor, with what can be changed
//! there: each list of games with an X on every game and a tile that adds
//! one, and what's said of the favourite. Adding opens a window over the
//! editor that finds games by name, or offers Discord's suggestions. What's
//! changed shows at once and is saved with the rest of the profile.

use backcord_core::{
    application::{Action, BoardEdit, COMMENT_LIMIT, ProfileEditor},
    chat::{BOARD_TAGS, BoardList, ProfileGame},
};
use iced::{
    Alignment, Color, Element, Length, Size, Task,
    widget::{Column, Id, Space, button, column, container, opaque, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, action, placed},
    ctx::{Ctx, Cx},
    fonts::SEMIBOLD,
    form,
    pictures::Icon,
    profile::{
        full::{self, cover, widget_card},
        look::Inks,
    },
    style::rounded,
    widgets::{scroll_view, sorted::Sorted},
};

use super::{Editor, message};

const SEARCH: &str = "profile-board-search";
const COMMENT: &str = "profile-board-comment";
const WIDTH: f32 = 480.0;
const HEIGHT: f32 = 560.0;
/// The room the window leaves round it.
const ROOM: f32 = 32.0;
/// How long after the last key a name is looked for.
const TYPED: std::time::Duration = std::time::Duration::from_millis(400);
/// A game's cover on the board and in the window's rows.
const COVER: Size = Size::new(72.0, 96.0);
const FAVORITE: Size = Size::new(96.0, 128.0);
const ROW_COVER: Size = Size::new(36.0, 48.0);

/// What's done on the board.
#[derive(Clone, Debug)]
pub enum Event {
    /// The window that adds to a list opened, or closed.
    Open(Option<BoardList>),
    Query(String),
    /// The typing paused: look for what's written, unless more was.
    Look(u32),
    /// Look again, after a failure.
    Again,
    /// A game in the window clicked: on the list, or off it.
    Toggle(ProfileGame),
    /// Enter in the search: the first game found.
    First,
    Remove(BoardList, String),
    /// One let go at another place in its list.
    Move(BoardList, String, usize),
    Comment(String),
    /// A game's tags show under its list to change, or go.
    Tags(BoardList, String),
    /// One of those tags clicked: on the game, or off it.
    Tag(&'static str),
}

/// The window that adds games to a list.
pub(super) struct Picker {
    list: BoardList,
    query: String,
    /// Counts what's typed, so only the last pause looks.
    typed: u32,
}

/// What adding to a list says, as its tile's tip and the window's title.
fn adding(list: BoardList) -> &'static str {
    let tr = backcord_iced_kit::i18n::tr;
    match list {
        BoardList::Favorite => tr("Choose your favorite game"),
        BoardList::Current => tr("Add a game you're playing"),
        BoardList::Played => tr("Add a game you like"),
        BoardList::WantToPlay => tr("Add a game you want to play"),
    }
}

/// The games found that show in the window, once they've come.
fn found(core: &ProfileEditor) -> &[ProfileGame] {
    match &core.board_games.found {
        Some(Ok(games)) => games,
        _ => &[],
    }
}

fn on_list(core: &ProfileEditor, list: BoardList, id: &str) -> bool {
    core.board_list(list).iter().any(|game| game.id == id)
}

pub(super) fn update(editor: &mut Editor, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Open(None) => editor.board = None,
        Event::Open(Some(list)) => {
            editor.pop = None;
            editor.editing = None;
            editor.board = Some(Picker {
                list,
                query: String::new(),
                typed: 0,
            });
            cx.dispatch(Action::FindBoardGames(String::new()));
            cx.touch();
            return iced::widget::operation::focus(Id::new(SEARCH));
        }
        Event::Query(query) => {
            let Some(picker) = editor.board.as_mut() else {
                return Task::none();
            };
            picker.query = query;
            picker.typed = picker.typed.wrapping_add(1);
            let typed = picker.typed;
            return Task::perform(tokio::time::sleep(TYPED), move |()| {
                message(super::Event::Board(Event::Look(typed)))
            });
        }
        Event::Look(typed) => {
            let Some(picker) = editor.board.as_ref().filter(|picker| picker.typed == typed) else {
                return Task::none();
            };
            cx.dispatch(Action::FindBoardGames(picker.query.clone()));
        }
        Event::Again => {
            let Some(picker) = editor.board.as_ref() else {
                return Task::none();
            };
            cx.dispatch(Action::FindBoardGames(picker.query.clone()));
        }
        Event::First => {
            let first = editor.board.as_ref().and_then(|picker| {
                let core = cx.state().profile_editor.as_ref()?;
                // What's found is for what was typed before, until it comes.
                (core.board_games.query.as_deref() == Some(picker.query.trim()))
                    .then(|| found(core).first().cloned())
                    .flatten()
            });
            if let Some(game) = first {
                return update(editor, Event::Toggle(game), cx);
            }
            return Task::none();
        }
        Event::Toggle(game) => {
            let Some(list) = editor.board.as_ref().map(|picker| picker.list) else {
                return Task::none();
            };
            let there = cx
                .state()
                .profile_editor
                .as_ref()
                .is_some_and(|core| on_list(core, list, &game.id));
            cx.dispatch(Action::EditBoard(if there {
                BoardEdit::Remove {
                    list,
                    game: game.id,
                }
            } else {
                BoardEdit::Add { list, game }
            }));
            // The favourite is one: choosing it is all there was to do.
            if list.most() == 1 && !there {
                editor.board = None;
            }
        }
        Event::Remove(list, game) => {
            cx.dispatch(Action::EditBoard(BoardEdit::Remove { list, game }));
        }
        Event::Move(list, game, to) => {
            cx.dispatch(Action::EditBoard(BoardEdit::Move { list, game, to }));
        }
        Event::Comment(comment) => {
            cx.dispatch(Action::EditBoard(BoardEdit::Comment(comment)));
        }
        Event::Tags(list, game) => {
            let game = Some((list, game));
            editor.tagging = if editor.tagging == game { None } else { game };
        }
        Event::Tag(tag) => {
            let Some((list, game)) = editor.tagging.clone() else {
                return Task::none();
            };
            cx.dispatch(Action::EditBoard(BoardEdit::Tag { list, game, tag }));
        }
    }
    cx.touch();
    Task::none()
}

/// The pictures of the games the window offers.
pub(super) fn pictures(ctx: Ctx<'_>) -> Vec<String> {
    let Some(core) = ctx.state.profile_editor.as_ref() else {
        return Vec::new();
    };
    found(core)
        .iter()
        .flat_map(|game| [game.cover.clone(), game.icon.clone()])
        .flatten()
        .collect()
}

/// A game on a list being edited: its cover, with an X at its corner.
fn removable<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    list: BoardList,
    game: &'a ProfileGame,
    size: Size,
    inks: &Inks,
    enabled: bool,
) -> Element<'a, Message> {
    let face = cover(ctx, &editor.shown, game, size, inks);
    let remove = crate::widgets::press::key_button(
        format!("{} {}", backcord_iced_kit::i18n::tr("Remove"), game.name),
        ctx.look.theme.text,
        11.0,
        enabled.then(|| message(super::Event::Board(Event::Remove(list, game.id.clone())))),
        button(ctx.look.glyph(Icon::X, 12, Color::WHITE).exact().boxed(22))
            .padding(0)
            .width(22)
            .height(22)
            .on_press_maybe(
                enabled.then(|| message(super::Event::Board(Event::Remove(list, game.id.clone())))),
            )
            .style(controls::lit_style(
                Some(Color {
                    a: 0.7,
                    ..Color::BLACK
                }),
                ctx.look.theme.danger,
                11.0,
            )),
    );
    let remove = iced::widget::tooltip(
        remove,
        controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Remove")),
        iced::widget::tooltip::Position::Top,
    );
    stack![face, placed(remove, size.width - 26.0, 4.0)].into()
}

/// The tile that adds a game to a list, as large as a cover.
fn add_tile<'a>(ctx: Ctx<'a>, list: BoardList, size: Size, inks: &Inks) -> Element<'a, Message> {
    let tile = crate::widgets::press::key_button(
        adding(list),
        ctx.look.theme.text,
        8.0,
        Some(message(super::Event::Board(Event::Open(Some(list))))),
        button(
            container(ctx.look.glyph(Icon::Plus, 24, inks.ink2))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .padding(0)
        .width(size.width)
        .height(size.height)
        .on_press(message(super::Event::Board(Event::Open(Some(list)))))
        .style(controls::lit_style(
            Some(crate::style::faded(inks.ink, 0.07)),
            crate::style::faded(inks.ink, 0.14),
            8.0,
        )),
    );
    iced::widget::tooltip(
        tile,
        controls::tip(ctx.look.theme, adding(list)),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

/// The tags the game being tagged may have, those it has lit.
fn tag_choices<'a>(
    ctx: Ctx<'a>,
    game: &'a ProfileGame,
    enabled: bool,
    inks: &Inks,
) -> Element<'a, Message> {
    let mut chips = row![].spacing(6);
    for (key, name) in BOARD_TAGS {
        let on = game.tags.iter().any(|tag| tag == key);
        let (ground, ink) = if on {
            (ctx.look.theme.accent, ctx.look.theme.accent_ink())
        } else {
            (crate::style::faded(inks.ink, 0.07), inks.ink)
        };
        chips = chips.push(
            crate::widgets::press::press(
                backcord_iced_kit::i18n::tr(name),
                crate::widgets::press::Role::Switch(on),
                ctx.look.theme.text,
                enabled.then(|| message(super::Event::Board(Event::Tag(key)))),
            )
            .round(12.0, -1.0)
            .wrap(
                button(text(backcord_iced_kit::i18n::tr(name)).size(12).color(ink))
                    .padding([4, 10])
                    .on_press_maybe(enabled.then(|| message(super::Event::Board(Event::Tag(key)))))
                    .style(controls::lit_style(
                        Some(ground),
                        if on {
                            ground
                        } else {
                            crate::style::faded(inks.ink, 0.14)
                        },
                        12.0,
                    )),
            ),
        );
    }
    column![
        crate::elide::elide(crate::profile::full::game_name(&game.name))
            .size(12)
            .font(SEMIBOLD)
            .color(inks.ink2),
        chips.wrap().vertical_spacing(6),
    ]
    .spacing(6)
    .into()
}

/// One of the board's lists, with what changes it.
fn list_card<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    list: BoardList,
    inks: &Inks,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let games = core.board_list(list);
    let enabled = core.may_edit_board();
    let mut head = row![
        text(backcord_iced_kit::i18n::tr(list.title()))
            .size(14)
            .font(SEMIBOLD)
            .color(inks.ink)
            .width(Length::Fill)
    ]
    .align_y(Alignment::Center);
    if list.most() > 1 {
        head = head.push(
            text(format!("{}/{}", games.len(), list.most()))
                .size(12)
                .color(inks.ink3),
        );
    }
    let mut card = column![head].spacing(10);
    if let (BoardList::Favorite, Some(game)) = (list, games.first()) {
        let mut comment = form::field(
            theme,
            COMMENT,
            backcord_iced_kit::i18n::tr("What do you like about it?"),
            game.comment.as_deref().unwrap_or_default(),
        )
        .size(14)
        .padding(7);
        if enabled {
            comment = comment.on_input(|words| message(super::Event::Board(Event::Comment(words))));
        }
        let written = game
            .comment
            .as_deref()
            .map_or(0, |comment| comment.chars().count());
        let mut words = column![
            crate::elide::elide(crate::profile::full::game_name(&game.name))
                .size(14)
                .font(SEMIBOLD)
                .color(inks.ink),
            comment,
            row![
                Space::new().width(Length::Fill),
                text(format!("{written}/{COMMENT_LIMIT}"))
                    .size(12)
                    .color(inks.ink3),
            ],
            row![
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Change"),
                    Kind::Plain,
                    enabled.then(|| message(super::Event::Board(Event::Open(Some(list))))),
                )
                .small(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Edit Tags"),
                    Kind::Plain,
                    enabled.then(|| {
                        message(super::Event::Board(Event::Tags(list, game.id.clone())))
                    }),
                )
                .small(),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .width(Length::Fill);
        if let Some(tags) = full::tags(&game.tags, inks) {
            words = words.push(tags);
        }
        card = card.push(
            row![
                removable(ctx, editor, list, game, FAVORITE, inks, enabled),
                words
            ]
            .spacing(12),
        );
    } else {
        let mut tiles: Vec<Element<'a, Message>> = games
            .iter()
            .map(|game| {
                let face = removable(ctx, editor, list, game, COVER, inks, enabled);
                // Its tags, where Discord shows them.
                let face = if enabled && list.detailed() {
                    // Pressed and let go on it: a drag isn't a click.
                    iced::widget::button(face)
                        .padding(0)
                        .style(|_, _| iced::widget::button::Style::default())
                        .on_press(message(super::Event::Board(Event::Tags(
                            list,
                            game.id.clone(),
                        ))))
                        .by_keys(crate::profile::full::game_name(&game.name), theme.text)
                } else {
                    face
                };
                iced::widget::tooltip(
                    face,
                    controls::tip(theme, crate::profile::full::game_name(&game.name)),
                    iced::widget::tooltip::Position::Bottom,
                )
                .into()
            })
            .collect();
        if enabled && games.len() < list.most() {
            tiles.push(add_tile(ctx, list, COVER, inks));
        }
        let mut covers = Sorted::new(full::COVERS, tiles.len());
        if enabled {
            covers = covers.on_move(games.len(), move |from, to| {
                games.get(from).map_or(Message::Nothing, |game| {
                    message(super::Event::Board(Event::Move(list, game.id.clone(), to)))
                })
            });
        }
        for (index, tile) in tiles.into_iter().enumerate() {
            let id = games.get(index).map_or("add", |game| game.id.as_str());
            covers.push(crate::app::key(id), index, tile);
        }
        card = card.push(covers);
        if list.detailed() && !games.is_empty() {
            card = card.push(
                text(backcord_iced_kit::i18n::tr(
                    "Click a game to edit its tags.",
                ))
                .size(12)
                .color(inks.ink3),
            );
        }
    }
    if let Some(game) = editor
        .tagging
        .as_ref()
        .filter(|(tagged, _)| *tagged == list)
        .and_then(|(_, id)| games.iter().find(|game| &game.id == id))
    {
        card = card.push(tag_choices(ctx, game, enabled, inks));
    }
    let tile = inks.tile;
    container(card)
        .padding(14)
        .width(Length::Fill)
        .style(move |_| rounded(tile, 12))
        .into()
}

/// The board's cards under `page`: each list with what changes it, then
/// what shows only in Discord's client, as it is.
pub(in crate::profile) fn cards<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &Inks,
    mut page: Column<'a, Message>,
) -> Column<'a, Message> {
    for list in BoardList::ALL {
        page = page.push(list_card(ctx, editor, core, list, inks));
    }
    for widget in core
        .board()
        .iter()
        .filter(|widget| BoardList::of(widget).is_none())
    {
        page = page.push(widget_card(ctx, &editor.shown, inks, widget, false));
    }
    page
}

/// A game the window offers: ticked once it's on the list.
fn game_row<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    game: &'a ProfileGame,
    chosen: bool,
    enabled: bool,
    inks: &Inks,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let content = row![
        cover(ctx, &editor.shown, game, ROW_COVER, inks),
        container(
            crate::elide::elide(game.name.as_str())
                .size(16)
                .font(SEMIBOLD)
                .color(if enabled { theme.text } else { theme.faint })
        )
        .width(Length::Fill),
        ctx.look.checkbox(chosen, false),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    crate::widgets::press::key_row(
        game.name.as_str(),
        crate::widgets::press::Role::Switch(chosen),
        theme.text,
        enabled.then(|| message(super::Event::Board(Event::Toggle(game.clone())))),
        button(content)
            .padding([6, 8])
            .width(Length::Fill)
            .on_press_maybe(
                enabled.then(|| message(super::Event::Board(Event::Toggle(game.clone())))),
            )
            .style(controls::lit_style(None, theme.hover, 6.0)),
    )
}

/// The window that adds games to a list, over the editor.
pub(super) fn view<'a>(
    ctx: Ctx<'a>,
    editor: &'a Editor,
    picker: &'a Picker,
    core: &'a ProfileEditor,
    inks: &Inks,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let close = || message(super::Event::Board(Event::Open(None)));
    let games = core.board_list(picker.list);
    let most = picker.list.most();
    let full = most > 1 && games.len() >= most;
    let note = |words: &'static str| -> Element<'a, Message> {
        container(text(words).size(14).color(theme.muted))
            .padding(8)
            .into()
    };
    let mut rows = column![].spacing(2);
    match &core.board_games.found {
        None => {
            rows = rows.push(container(form::coming(theme, tr("Loading..."))).padding(8));
        }
        Some(Err(error)) => {
            rows = rows.push(
                column![
                    text(backcord_iced_kit::i18n::t(error))
                        .size(14)
                        .color(theme.danger_text),
                    action(
                        theme,
                        tr("Try Again"),
                        Kind::Plain,
                        Some(message(super::Event::Board(Event::Again))),
                    )
                    .small(),
                ]
                .spacing(8)
                .padding(8),
            );
        }
        Some(Ok(found)) => {
            let searched = core
                .board_games
                .query
                .as_deref()
                .is_some_and(|query| !query.is_empty());
            if found.is_empty() {
                rows = rows.push(note(if searched {
                    tr("No games by that name.")
                } else {
                    tr("Type a game's name to find it.")
                }));
            } else if !searched {
                rows = rows.push(note(tr("Suggested for you")));
            }
            for game in found {
                let chosen = on_list(core, picker.list, &game.id);
                let enabled = core.may_edit_board() && (chosen || !full);
                rows = rows.push(game_row(ctx, editor, game, chosen, enabled, inks));
            }
        }
    }
    let search = form::field(theme, SEARCH, tr("Search for a game"), &picker.query)
        .on_input(|query| message(super::Event::Board(Event::Query(query))))
        .on_submit(message(super::Event::Board(Event::First)));
    let mut foot = row![].align_y(Alignment::Center);
    foot = foot.push(
        container(
            text(if full {
                tr("This list is full: remove a game to add another.").to_owned()
            } else if most > 1 {
                format!("{}/{most}", games.len())
            } else {
                String::new()
            })
            .size(14)
            .color(theme.muted),
        )
        .width(Length::Fill),
    );
    foot = foot.push(action(theme, tr("Done"), Kind::Primary, Some(close())));
    let width = WIDTH.min(ctx.look.window.width - ROOM);
    let height = HEIGHT.min(ctx.look.window.height - ROOM);
    let ground = theme.sidebar;
    let card = container(
        column![
            text(adding(picker.list))
                .size(18)
                .font(SEMIBOLD)
                .color(theme.text),
            search,
            scroll_view(rows).height(Length::Fill),
            foot,
        ]
        .spacing(12)
        .padding(20),
    )
    .width(width)
    .height(height)
    .clip(true)
    .style(move |_| rounded(ground, 16).shadow(crate::style::window_shadow()));
    let card = backcord_iced_kit::widgets::frost::Frost::new([16.0; 4], card);
    let shut = ctx
        .look
        .icon_button(Icon::X, tr("Close"), close())
        .size(32.0, 20)
        .below();
    let card = stack![card, placed(shut, width - 32.0 - 12.0, 12.0)];
    opaque(stack![
        controls::dimmed(close(), controls::DIM),
        container(crate::widgets::motion::grow(opaque(card))).center(Length::Fill)
    ])
}
