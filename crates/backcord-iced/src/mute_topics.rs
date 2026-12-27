//! Mute Topics (`settings/pages/mute_topics_page.rs`): "Mute This
//! Conversation" in a message's menu keeps it and the replies under it quiet
//! for some hours, and "Mute Words Here" in a chat's menu keeps the messages
//! there with some words quiet. What's muted is kept in `mt1_text` and handed
//! to Discord's side, which decides what notifies
//! (`backcord_discord::quiet_topics`). Ends are looked at as messages come:
//! no timer waits for them.

use backcord_core::{
    application::{Action, AppState, network_id},
    backcord_discord::{
        kept_secrets::is_sealed,
        quiet_topics::{self, Conversation, QuietTopics},
    },
    chat::ChatMessage,
    clock, discord,
    extras::Keywords,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::{
    app::{App, Message},
    controls::Check,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::mute_topics_page::{self as plugins, MuteTopics},
};

/// A muted conversation, before its room, a bar and its first message's id:
/// when it ends, in Unix milliseconds, a bar and how it began.
pub const TOPIC: &str = "topic:";
/// A chat's muted words, apart by commas, before its room.
pub const WORDS: &str = "words:";
const HOUR: u64 = 3_600_000;
/// The most letters kept of how a conversation began.
const SAID: usize = 80;

/// A muted conversation as kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topic<'p> {
    pub key: &'p str,
    pub room: &'p str,
    pub root: u64,
    pub until: u64,
    pub said: &'p str,
}

fn topic<'p>(key: &'p str, kept: &'p str) -> Option<Topic<'p>> {
    let (room, root) = key.strip_prefix(TOPIC)?.split_once('|')?;
    let (until, said) = kept.split_once('|')?;
    Some(Topic {
        key,
        room,
        root: root.parse().ok()?,
        until: until.parse().ok()?,
        said,
    })
}

/// The conversations still muted at `now`, in Unix milliseconds.
pub fn conversations(prefs: &Prefs, now: u64) -> impl Iterator<Item = Topic<'_>> {
    prefs
        .mt1_text
        .iter()
        .filter_map(|(key, kept)| topic(key, kept))
        .filter(move |topic| quiet_topics::ongoing(topic.until, now))
}

/// Each chat's muted words: their key, its room and the words as written.
pub fn words(prefs: &Prefs) -> impl Iterator<Item = (&str, &str, &str)> {
    prefs.mt1_text.iter().filter_map(|(key, words)| {
        let room = key.strip_prefix(WORDS)?;
        (!is_sealed(words)).then_some((key.as_str(), room, words.as_str()))
    })
}

/// Those kept that don't open on this PC, so mute nothing: their key and
/// room.
pub fn locked(prefs: &Prefs) -> impl Iterator<Item = (&str, &str)> {
    prefs.mt1_text.iter().filter_map(|(key, kept)| {
        let room = match key.strip_prefix(TOPIC) {
            Some(topic) => topic.split_once('|')?.0,
            None => key.strip_prefix(WORDS)?,
        };
        is_sealed(kept).then_some((key.as_str(), room))
    })
}

/// What's muted at `now`: nothing while the plug-in is off.
fn topics(prefs: &Prefs, now: u64) -> QuietTopics {
    if !plugins::is_on(prefs, MuteTopics::Topics) {
        return QuietTopics::default();
    }
    let channel = |room: &str| network_id(room).parse::<u64>().ok();
    QuietTopics {
        conversations: conversations(prefs, now)
            .filter_map(|topic| {
                Some(Conversation {
                    channel: channel(topic.room)?,
                    root: topic.root,
                    until: topic.until,
                })
            })
            .collect(),
        words: words(prefs)
            .filter_map(|(_, room, words)| {
                let (words, _) = Keywords::new(words, "", false);
                (!words.words.is_empty()).then_some((channel(room)?, words))
            })
            .collect(),
        mentions: plugins::mutes_mentions(prefs),
    }
}

/// Hands Discord's side what's muted now.
pub fn apply(prefs: &Prefs) {
    quiet_topics::set(topics(prefs, clock::now_ms()));
}

/// The room and the id of a sent Discord message on screen.
fn place<'s>(state: &'s AppState, item: &str) -> Option<(&'s str, u64)> {
    state.message_link(item)?;
    Some((state.room_of(item)?.as_str(), discord::item_order(item)?))
}

/// The row of `message`'s menu: for how long to mute its conversation, or to
/// unmute the one it's in.
pub fn message_rows(app: &App, message: &ChatMessage) -> Option<MenuRow> {
    let prefs = &app.layout.prefs;
    if !plugins::is_on(prefs, MuteTopics::Topics) || message.notice.is_some() {
        return None;
    }
    let (room, id) = place(app.client.state(), &message.item)?;
    let channel = network_id(room).parse().ok()?;
    let root = quiet_topics::root_of(channel, id).unwrap_or(id);
    let muted = conversations(prefs, clock::now_ms())
        .find(|topic| topic.room == room && topic.root == root);
    if let Some(topic) = muted {
        let until = crate::place_menus::until(topic.until / 1000, prefs.twelve_hour_clock);
        return Some(MenuRow {
            subtitle: Some(t(format!("Muted until {until}")).into()),
            ..MenuRow::new(
                MenuAct::MuteTopics,
                tr("Unmute This Conversation"),
                Icon::Bell,
            )
            .key(format!("unmute|{}", topic.key))
        });
    }
    let submenu = [1, 8, 24]
        .map(|hours| {
            let label = if hours == 1 {
                tr("For 1 hour").to_owned()
            } else {
                t(format!("For {hours} hours"))
            };
            MenuRow::plain(MenuAct::MuteTopics, label).key(format!("{hours}|{}", message.item))
        })
        .to_vec();
    Some(MenuRow {
        submenu,
        ..MenuRow::new(
            MenuAct::MuteTopics,
            tr("Mute This Conversation"),
            Icon::BellOff,
        )
    })
}

/// The row of the menu of the channel or DM `id`, with its muted words.
pub fn place_row(prefs: &Prefs, id: &str) -> Option<MenuRow> {
    if !plugins::is_on(prefs, MuteTopics::Topics) || discord::parse_room(id).is_none() {
        return None;
    }
    let muted = words(prefs)
        .find(|(_, room, words)| *room == id && !words.trim().is_empty())
        .map(|(_, _, words)| words.to_owned());
    Some(MenuRow {
        check: Check::Box(muted.is_some()),
        subtitle: muted.map(Into::into),
        ..MenuRow::new(MenuAct::MuteTopics, tr("Mute Words Here"), Icon::BellOff)
            .key(format!("words|{id}"))
    })
}

/// The replies, among `messages`, oldest first, under the message `root`.
fn replies_under<'m>(messages: impl Iterator<Item = &'m ChatMessage>, root: u64) -> Vec<u64> {
    let mut found = Vec::new();
    for message in messages {
        let reply = message.reply.as_ref();
        let of = reply.and_then(|reply| reply.item.as_deref());
        if let Some(of) = of.and_then(discord::item_order)
            && (of == root || found.contains(&of))
            && let Some(id) = discord::item_order(&message.item)
        {
            found.push(id);
        }
    }
    found
}

/// How a conversation began, on one line: who wrote and the first words.
fn began(message: &ChatMessage) -> String {
    let words: Vec<&str> = message.body.split_whitespace().collect();
    let words = words.join(" ");
    let whole = if words.is_empty() {
        message.author.clone()
    } else {
        format!("{}: {words}", message.author)
    };
    if whole.chars().count() <= SAID {
        return whole;
    }
    let kept: String = whole.chars().take(SAID).collect();
    format!("{}…", kept.trim_end())
}

/// A row of [`message_rows`] or [`place_row`] was chosen, by its key.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((what, of)) = key.split_once('|') else {
        return focus;
    };
    match what {
        "unmute" => {
            app.layout.prefs.mt1_text.remove(of);
            keep(app);
            focus
        }
        "words" => {
            // One left without words goes as another is opened.
            let kept = &mut app.layout.prefs.mt1_text;
            kept.retain(|key, words| !key.starts_with(WORDS) || !words.trim().is_empty());
            kept.entry(format!("{WORDS}{of}")).or_default();
            open(app)
        }
        hours => {
            if let Ok(hours) = hours.parse() {
                mute(app, of, hours);
            }
            Task::batch([focus, app.sync()])
        }
    }
}

/// Mutes the conversation the message `item` begins for so many `hours`.
fn mute(app: &mut App, item: &str, hours: u64) {
    let state = app.client.state();
    let (Some((room, root)), Some(message)) = (place(state, item), state.message(item)) else {
        return;
    };
    let until = clock::now_ms() + hours * HOUR;
    let (key, kept) = (
        format!("{TOPIC}{room}|{root}"),
        format!("{until}|{}", began(message)),
    );
    let aside = state.aside.iter().flat_map(|aside| aside.messages.iter());
    let shown = state.messages.iter().chain(aside);
    let replies = replies_under(shown.map(|message| &**message), root);
    let there = app.layout.prefs.mt1_text.get_mut(&key);
    if !crate::layout::reads(app.client.root(), &key, there) {
        let why = tr(crate::layout::SEALED).to_owned();
        app.client.dispatch(Action::Notice(why));
        return;
    }
    app.layout.prefs.mt1_text.insert(key, kept);
    keep(app);
    quiet_topics::follow(root, &replies);
}

/// Takes out the conversations whose time is up.
pub fn forget_ended(prefs: &mut Prefs) {
    let now = clock::now_ms();
    prefs.mt1_text.retain(|key, kept| {
        topic(key, kept).is_none_or(|topic| quiet_topics::ongoing(topic.until, now))
    });
}

/// Writes what's muted, and hands it over.
fn keep(app: &mut App) {
    forget_ended(&mut app.layout.prefs);
    crate::layout::store(app.client.root(), "mt1_text", &app.layout.prefs.mt1_text);
    apply(&app.layout.prefs);
}

/// Plugins, with what's muted over it.
fn open(app: &mut App) -> Task<Message> {
    use crate::settings::{Event, Extra, Section};
    let opened = app.open_settings(Section::Extras);
    let extra = Extra::MuteTopics(MuteTopics::Topics);
    let shown = app.settings_event(Event::Extra(Some(extra)));
    Task::batch([opened, shown])
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::Reply;

    use super::*;

    fn on() -> Prefs {
        let mut prefs = Prefs::default();
        prefs.mt1_on.insert(MuteTopics::Topics.key().into(), true);
        prefs
    }

    fn said(id: u64, of: Option<u64>) -> ChatMessage {
        ChatMessage {
            item: format!("d:{id}"),
            author: "Ann".into(),
            body: "one\ntwo".into(),
            reply: of.map(|of| Reply {
                item: Some(format!("d:{of}")),
                ..Reply::default()
            }),
            ..ChatMessage::default()
        }
    }

    #[test]
    fn what_is_kept_is_handed_over_until_its_end() {
        let mut prefs = on();
        for (key, kept) in [
            ("topic:discord:10:11|100", "2000|Ann: match | goals"),
            ("topic:discord:10:11|90", "500|Ann: over"),
            ("topic:discord:10:11|80", "bck-sealed-1:xx"),
            ("words:discord:10:14", "bck-sealed-1:yy"),
            ("words:discord:10:12", "Football, "),
            ("words:discord:10:13", " , "),
        ] {
            prefs.mt1_text.insert(key.into(), kept.into());
        }
        let muted = topics(&prefs, 1_000);
        let whole = Conversation {
            channel: 11,
            root: 100,
            until: 2_000,
        };
        assert_eq!(muted.conversations, [whole]);
        assert_eq!(muted.words.len(), 1);
        assert_eq!(muted.words[0].0, 12);
        assert!(muted.words[0].1.found("FOOTBALL!") && !muted.mentions);
        let shown = conversations(&prefs, 1_000).next().expect("one");
        assert_eq!(shown.said, "Ann: match | goals");
        let locked: Vec<_> = locked(&prefs).map(|(_, room)| room).collect();
        assert_eq!(locked, ["discord:10:11", "discord:10:14"]);
        prefs.mt1_on.clear();
        let off = topics(&prefs, 1_000);
        assert!(off.conversations.is_empty() && off.words.is_empty());
    }

    #[test]
    fn one_whose_end_a_clock_put_back_moved_away_goes() {
        let mut prefs = on();
        let now = clock::now_ms();
        for (key, hours) in [("topic:discord:10:11|1", 24), ("topic:discord:10:11|2", 48)] {
            let kept = format!("{}|Ann: hi", now + hours * HOUR);
            prefs.mt1_text.insert(key.into(), kept);
        }
        assert_eq!(topics(&prefs, now).conversations.len(), 1);
        forget_ended(&mut prefs);
        assert_eq!(prefs.mt1_text.len(), 1);
    }

    #[test]
    fn the_replies_on_screen_are_muted_with_it() {
        let messages = [
            said(100, None),
            said(101, Some(100)),
            said(102, None),
            said(103, Some(101)),
            said(104, Some(102)),
        ];
        assert_eq!(replies_under(messages.iter(), 100), [101, 103]);
    }

    #[test]
    fn how_it_began_is_one_short_line() {
        assert_eq!(began(&said(1, None)), "Ann: one two");
        let long = ChatMessage {
            body: "è".repeat(500),
            ..said(1, None)
        };
        assert_eq!(began(&long).chars().count(), SAID + 1);
        let picture = ChatMessage {
            body: String::new(),
            ..said(1, None)
        };
        assert_eq!(began(&picture), "Ann");
    }
}
