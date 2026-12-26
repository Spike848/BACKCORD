//! Game Mentions, in Plugins (`settings/pages/reply_extras_page.rs`). Discord's
//! client writes a game's mention as `<@$id>`: here it shows as a chip
//! with the game's name, which a click opens the game's profile from
//! (summary, who made it, when, its pages). Mention a Game, in the
//! composer's + menu, searches Discord's games and writes one's mention.
//! The games asked for are kept while BACKCORD runs.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use backcord_core::{
    application::Action,
    chat::{Event as CoreEvent, GameAsk, GameInfo},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Task, widget::text};

use crate::{
    app::{App, Message},
    composer::Writing,
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    markdown::{Body, Run, Shape},
    settings::reply_extras_page::{self as plugins, ReplyExtras},
};

/// A chip's link, before the game's id.
pub const LINK: &str = "backcord:game/";
/// The search's field, for the keys.
pub const FIELD: &str = "mq3-game-search";
/// How a mention starts, before the game's id.
const HEAD: &str = "<@$";
/// The most games asked for at once, as Discord's client asks.
const AT_ONCE: usize = 20;
/// The fewest letters a search takes.
const LEAST: usize = 2;
const WIDTH: f32 = 480.0;

enum Known {
    /// Asked for, not yet answered.
    Asked,
    /// As a search gave it, or (`true`) as its own object did.
    Game(GameInfo, bool),
    /// Discord has no such game.
    Unknown,
}

/// What was searched for, and the ids found or why not, once answered.
type Search = (String, Option<Result<Vec<String>, String>>);

#[derive(Default)]
struct Games {
    /// The plug-in is on, as the last sync saw it.
    on: bool,
    known: HashMap<String, Known>,
    /// Mentioned in a message laid out, and not asked for yet.
    wanted: Vec<String>,
    /// A game came: the messages that mention games are laid out again.
    changed: bool,
    /// The last search, and its answer once it came.
    search: Option<Search>,
}

thread_local! {
    static GAMES: RefCell<Games> = RefCell::default();
}

/// The dialog open: the search, with what's typed, or a game's profile.
pub enum Dialog {
    Search(String),
    Profile(String),
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Mention a Game: the search opens; what's typed; a game picked.
    Search,
    Query(String),
    Pick(String),
    /// A game's mention to the clipboard.
    Copy(String),
}

fn message(event: Event) -> Message {
    Message::ReplyExtras(crate::reply_extras::Event::Game(event))
}

/// The game mentions in `text`: where each is, and its game's id.
pub fn mentions(text: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(HEAD) {
        let start = from + at;
        let digits = &text[start + HEAD.len()..];
        let length = digits.bytes().take_while(u8::is_ascii_digit).count();
        let end = start + HEAD.len() + length;
        if (1..=20).contains(&length) && text[end..].starts_with('>') {
            found.push((start..end + 1, &text[start + HEAD.len()..end]));
            from = end + 1;
        } else {
            from = start + HEAD.len();
        }
    }
    found
}

/// Whether the plug-in is on, as the last sync saw it.
pub fn on() -> bool {
    GAMES.with_borrow(|games| games.on)
}

/// A game's mention, as a message carries it.
pub fn mention(id: &str) -> String {
    [HEAD, id, ">"].concat()
}

/// Whether a run's text may hold a mention: plain text only.
fn plain(run: &Run) -> bool {
    !run.code && run.link.is_none() && run.emoji.is_none() && !run.hidden
}

/// A message's body laid out: each game mention in its text becomes a
/// chip with the game's name in `colour`, which opens its profile; a game
/// not known yet is asked for.
pub fn dress(body: &mut Body, colour: u32) {
    GAMES.with_borrow_mut(|games| {
        if !games.on {
            return;
        }
        for part in &mut body.parts {
            if part.shape == Shape::Code
                || part.table.is_some()
                || !part
                    .runs
                    .iter()
                    .any(|run| plain(run) && run.text.contains(HEAD))
            {
                continue;
            }
            let mut runs = Vec::with_capacity(part.runs.len() + 2);
            for run in std::mem::take(&mut part.runs) {
                let found = if plain(&run) {
                    mentions(&run.text)
                } else {
                    Vec::new()
                };
                if found.is_empty() {
                    runs.push(run);
                    continue;
                }
                let mut at = 0;
                for (place, id) in found {
                    if place.start > at {
                        runs.push(Run {
                            text: run.text[at..place.start].to_owned(),
                            ..run.clone()
                        });
                    }
                    let name = match games.known.get(id) {
                        Some(Known::Game(game, _)) => game.name.clone(),
                        Some(Known::Asked | Known::Unknown) => tr("Unknown Game").to_owned(),
                        None => {
                            if games.wanted.iter().all(|wanted| wanted != id) {
                                games.wanted.push(id.to_owned());
                            }
                            tr("Unknown Game").to_owned()
                        }
                    };
                    runs.push(Run {
                        text: format!("@{name}"),
                        link: Some(format!("{LINK}{id}")),
                        color: Some(colour),
                        ..Run::default()
                    });
                    at = place.end;
                }
                if at < run.text.len() {
                    runs.push(Run {
                        text: run.text[at..].to_owned(),
                        ..run
                    });
                }
            }
            part.runs = runs;
        }
    });
}

/// What Discord answered about games, as it comes to the window.
pub fn arrived(event: &CoreEvent) {
    let CoreEvent::Games { ask, games: came } = event else {
        return;
    };
    GAMES.with_borrow_mut(|games| {
        match ask {
            GameAsk::Named(ids) => {
                // Those the answer leaves out, Discord doesn't know; one
                // that failed isn't asked for again. One a search gave
                // meanwhile stays as it gave it.
                for id in ids {
                    if !matches!(games.known.get(id), Some(Known::Game(..))) {
                        games.known.insert(id.clone(), Known::Unknown);
                    }
                }
                for game in came.iter().flatten() {
                    games
                        .known
                        .insert(game.id.clone(), Known::Game(game.clone(), true));
                }
            }
            GameAsk::Search(query) => {
                for game in came.iter().flatten() {
                    if !matches!(games.known.get(&game.id), Some(Known::Game(_, true))) {
                        games
                            .known
                            .insert(game.id.clone(), Known::Game(game.clone(), false));
                    }
                }
                if let Some((asked, answer)) = &mut games.search
                    && asked == query
                {
                    *answer = Some(
                        came.as_ref()
                            .map(|found| found.iter().map(|game| game.id.clone()).collect())
                            .map_err(Clone::clone),
                    );
                }
            }
        }
        games.changed = true;
    });
}

/// After the window took in what changed: the games mentioned and not
/// known are asked for, and once games came, or the plug-in turned on or
/// off, the messages that mention games are laid out again.
pub fn sync(app: &mut App) {
    let on = plugins::is_on(&app.layout.prefs, ReplyExtras::GameMentions);
    let again = GAMES.with_borrow_mut(|games| {
        let flipped = games.on != on;
        games.on = on;
        std::mem::take(&mut games.changed) || flipped
    });
    if again {
        lay_again(app);
    }
    if !on {
        return;
    }
    let ask: Vec<String> = GAMES.with_borrow_mut(|games| {
        let wanted = std::mem::take(&mut games.wanted);
        for id in &wanted {
            games.known.entry(id.clone()).or_insert(Known::Asked);
        }
        wanted
    });
    for ids in ask.chunks(AT_ONCE) {
        app.client
            .dispatch(Action::Games(GameAsk::Named(ids.to_vec())));
    }
}

/// The rows whose messages mention games get their text laid out again.
fn lay_again(app: &mut App) {
    // Discord's messages keep the tag beside the text, which says `@game`.
    let mentions = |message: &Arc<backcord_core::chat::ChatMessage>| {
        message.body.contains(HEAD)
            || message.mentions.iter().any(|mention| {
                matches!(&mention.target,
                    backcord_core::mention::Target::Tag(tag) if tag.starts_with(HEAD))
            })
    };
    let rows: Vec<usize> = (0..app.timeline.messages.len())
        .filter(|row| mentions(&app.timeline.messages[*row]))
        .collect();
    for row in rows {
        if let Some(body) = crate::timeline::body_for(app, row) {
            app.timeline.looks[row].body = Arc::new(body);
        }
    }
    let beside: Vec<usize> = app.aside.as_ref().map_or_else(Vec::new, |aside| {
        (0..aside.messages.len())
            .filter(|index| mentions(&aside.messages[*index]))
            .collect()
    });
    for index in beside {
        if let Some(body) = crate::timeline::body_for(app, crate::timeline::ASIDE + index)
            && let Some(aside) = app.aside.as_mut()
        {
            aside.looks[index].body = Arc::new(body);
        }
    }
}

/// Mention a Game's row in the composer's + menu.
pub fn composer_rows(app: &App) -> Vec<crate::menus::MenuRow> {
    if !plugins::is_on(&app.layout.prefs, ReplyExtras::GameMentions) {
        return Vec::new();
    }
    vec![crate::menus::MenuRow {
        key: crate::reply_extras::GAME.to_owned(),
        ..crate::menus::MenuRow::new(
            crate::menus::MenuAct::ReplyExtras,
            tr("Mention a Game"),
            crate::pictures::Icon::Gamepad,
        )
    }]
}

/// A chip was clicked: the game's profile opens, and the game itself is
/// asked for unless it came already.
pub fn open_profile(app: &mut App, id: &str) -> Task<Message> {
    if !plugins::is_on(&app.layout.prefs, ReplyExtras::GameMentions) {
        return Task::none();
    }
    let full = GAMES.with_borrow_mut(|games| {
        let full = matches!(
            games.known.get(id),
            Some(Known::Game(_, true) | Known::Unknown)
        );
        if !full && !matches!(games.known.get(id), Some(Known::Game(..))) {
            games.known.insert(id.to_owned(), Known::Asked);
        }
        full
    });
    if !full {
        app.client
            .dispatch(Action::Games(GameAsk::Named(vec![id.to_owned()])));
    }
    app.reply_extras.game = Some(Dialog::Profile(id.to_owned()));
    iced::widget::operation::focus(crate::app::NOBODY)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Search => {
            GAMES.with_borrow_mut(|games| games.search = None);
            app.reply_extras.game = Some(Dialog::Search(String::new()));
            iced::widget::operation::focus(FIELD)
        }
        Event::Query(typed) => {
            let query = typed.trim().to_lowercase();
            app.reply_extras.game = Some(Dialog::Search(typed));
            let asks = GAMES.with_borrow_mut(|games| {
                if query.chars().count() < LEAST {
                    games.search = None;
                    return false;
                }
                if games
                    .search
                    .as_ref()
                    .is_some_and(|(asked, _)| *asked == query)
                {
                    return false;
                }
                games.search = Some((query.clone(), None));
                true
            });
            if asks {
                app.client.dispatch(Action::Games(GameAsk::Search(query)));
            }
            Task::none()
        }
        Event::Pick(id) => {
            app.reply_extras.game = None;
            crate::composer::insert(app, Writing::Draft, &format!("{} ", mention(&id)));
            iced::widget::operation::focus(crate::composer::COMPOSER)
        }
        Event::Copy(id) => iced::clipboard::write(mention(&id)),
    }
}

/// The search, or a game's profile, over everything.
pub fn view<'a>(dialog: &'a Dialog, ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let close = || Message::ReplyExtras(crate::reply_extras::Event::Close);
    let small = |words: String| -> Element<'a, Message> {
        text(words).size(14).color(theme.secondary).into()
    };
    let mut body: Vec<Element<'a, Message>> = Vec::new();
    match dialog {
        Dialog::Search(typed) => {
            body.push(ctx.look.dialog_head(tr("Mention a Game"), close()));
            body.push(
                form::field(theme, FIELD, tr("A game's name"), typed)
                    .on_input(|typed| message(Event::Query(typed)))
                    .into(),
            );
            GAMES.with_borrow(|games| match &games.search {
                None => body.push(small(
                    tr("Write two letters or more of the game's name.").to_owned(),
                )),
                Some((_, None)) => body.push(small(tr("Searching...").to_owned())),
                Some((_, Some(Err(error)))) => body.push(small(t(error.clone()))),
                Some((_, Some(Ok(found)))) if found.is_empty() => {
                    body.push(small(tr("No games found.").to_owned()));
                }
                Some((_, Some(Ok(found)))) => {
                    for id in found {
                        let Some(Known::Game(game, _)) = games.known.get(id) else {
                            continue;
                        };
                        body.push(
                            action(
                                theme,
                                game.name.clone(),
                                Kind::Plain,
                                Some(message(Event::Pick(id.clone()))),
                            )
                            .into(),
                        );
                    }
                }
            });
        }
        Dialog::Profile(id) => GAMES.with_borrow(|games| match games.known.get(id) {
            Some(Known::Game(game, full)) => {
                body.push(ctx.look.dialog_head(game.name.clone(), close()));
                if !game.summary.is_empty() {
                    body.push(text(game.summary.clone()).size(15).color(theme.text).into());
                } else if !*full {
                    body.push(small(tr("Loading...").to_owned()));
                }
                let line = |label: &'static str, names: &[String]| {
                    (!names.is_empty())
                        .then(|| small(format!("{}: {}", tr(label), names.join(", "))))
                };
                body.extend(line("Publisher", &game.publishers));
                body.extend(line("Developer", &game.developers));
                if let Some(released) = &game.released {
                    body.push(small(format!("{}: {released}", tr("Released"))));
                }
                if !game.links.is_empty() {
                    body.push(form::heading(theme, tr("LINKS")));
                    for link in &game.links {
                        let shown = link
                            .trim_start_matches("https://")
                            .trim_start_matches("http://")
                            .trim_end_matches('/')
                            .to_owned();
                        body.push(
                            action(
                                theme,
                                shown,
                                Kind::Plain,
                                Some(Message::Link(link.clone(), iced::Point::ORIGIN)),
                            )
                            .into(),
                        );
                    }
                }
                body.push(buttons(vec![
                    action(
                        theme,
                        tr("Copy Mention"),
                        Kind::Plain,
                        Some(message(Event::Copy(id.clone()))),
                    )
                    .into(),
                    action(theme, tr("Close"), Kind::Primary, Some(close())).into(),
                ]));
            }
            Some(Known::Asked) | None => {
                body.push(ctx.look.dialog_head(tr("Game"), close()));
                body.push(small(tr("Loading...").to_owned()));
            }
            Some(Known::Unknown) => {
                body.push(ctx.look.dialog_head(tr("Unknown Game"), close()));
                body.push(small(tr("Game could not be found.").to_owned()));
            }
        }),
    }
    ctx.look.framed(body, WIDTH, close())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mentions_are_found_in_text() {
        let text = "play <@$1402418696126992445> or <@$7>? not <@$>, <@$12x>, <@7> or <@$123456789012345678901>";
        let found: Vec<&str> = mentions(text).into_iter().map(|(_, id)| id).collect();
        assert_eq!(found, ["1402418696126992445", "7"]);
        let (place, _) = mentions(text).remove(0);
        assert_eq!(&text[place], "<@$1402418696126992445>");
        assert_eq!(mention("7"), "<@$7>");
    }

    /// A game a search gave stays known when asking for it by id fails.
    #[test]
    fn a_failed_ask_by_id_keeps_a_game_a_search_gave() {
        let game = GameInfo {
            id: "7".into(),
            name: "Starfall Tactics".into(),
            ..GameInfo::default()
        };
        arrived(&CoreEvent::Games {
            ask: GameAsk::Search("star".into()),
            games: Ok(vec![game]),
        });
        arrived(&CoreEvent::Games {
            ask: GameAsk::Named(vec!["7".into(), "8".into()]),
            games: Err("offline".into()),
        });
        GAMES.with_borrow(|games| {
            assert!(matches!(games.known.get("7"), Some(Known::Game(game, false)) if game.name == "Starfall Tactics"));
            assert!(matches!(games.known.get("8"), Some(Known::Unknown)));
        });
    }
}
