//! What the plug-ins of `settings/pages/image_extras_page.rs` do in the window:
//! Upload Details times the files a message sends and says how fast they
//! go; Image Lens says how the viewer's lens is set (`image_lens.rs` draws
//! it); Fake Messages and Image Commands read their commands at Enter;
//! GIF Provider tells the core who to ask and gives the picker its
//! button; Image Markup's dialog is `image_markup.rs`.

use std::{cell::RefCell, collections::HashMap, time::Instant};

use backcord_core::application::{Action, Compose, GifView};
use backcord_core::chat::{self, ChatMessage};
use backcord_core::image_extras::GifProvider;
use backcord_iced_kit::i18n::{t, tr};
use iced::Task;

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::image_extras_page::{self as plugins, ImageExtras, Setting};

#[derive(Clone, Debug)]
pub enum Event {
    /// Image Markup's dialog.
    Markup(crate::image_markup::Event),
    /// Image Commands: the room it was asked in, what to say with it,
    /// and the reaction GIF's address or why there's none.
    ImageCame(String, String, Result<String, String>),
    /// GIF Provider's button in the picker: the next provider.
    GifNext,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Image Markup's dialog, while it's open.
    pub markup: Option<crate::image_markup::Shown>,
    /// Image Commands: a reaction GIF is being asked for.
    pub imaging: bool,
}

fn on(prefs: &Prefs, plugin: ImageExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

/// GIF Provider's choice as written: the provider, and its key.
fn provider(prefs: &Prefs) -> Option<(GifProvider, String)> {
    if !on(prefs, ImageExtras::GifProvider) {
        return None;
    }
    let (provider, key) = match plugins::text_of(prefs, plugins::GIF_FROM) {
        "tenor" => (GifProvider::Tenor, plugins::TENOR_KEY),
        "giphy" => (GifProvider::Giphy, plugins::GIPHY_KEY),
        _ => return None,
    };
    let key = plugins::text_of(prefs, key).trim();
    (!key.is_empty()).then(|| (provider, key.to_owned()))
}

/// Tells the core what the switches and settings say, at the start and
/// when one changes.
pub fn apply(prefs: &Prefs) {
    backcord_core::image_extras::set_odd_images(on(prefs, ImageExtras::OddImages));
    backcord_core::image_extras::set_gif_provider(provider(prefs));
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Markup(event) => crate::image_markup::update(app, event),
        Event::ImageCame(room, say, came) => {
            app.image_extras.imaging = false;
            if app.client.state().selected.as_deref() != Some(room.as_str()) {
                return Task::none();
            }
            let text = match came {
                Ok(link) if say.is_empty() => link,
                Ok(link) => format!("{say}\n{link}"),
                Err(why) => {
                    app.client.dispatch(Action::Notice(t(why)));
                    return app.sync();
                }
            };
            // It takes the command's place; what was written since stays
            // before it.
            let draft = app.composer.draft.text();
            let text = if draft.trim().is_empty() || image_asked(&draft).is_some() {
                text
            } else {
                format!("{draft}\n{text}")
            };
            let caret = text.len();
            crate::composer::replace_text(app, crate::composer::Writing::Draft, text, caret);
            app.sync()
        }
        Event::GifNext => {
            let prefs = &app.layout.prefs;
            let keyed = |key| !plugins::text_of(prefs, key).trim().is_empty();
            let now = plugins::text_of(prefs, plugins::GIF_FROM);
            let next = gif_next(now, keyed(plugins::TENOR_KEY), keyed(plugins::GIPHY_KEY));
            let applied = app.settings_apply(crate::settings::Event::Pref(
                crate::settings::Pref::ImageExtras(Setting::Text(
                    plugins::GIF_FROM,
                    next.to_owned(),
                )),
            ));
            // What the picker shows is asked of the new one.
            let picker = &app.client.state().gifs;
            let again = match picker.view {
                _ if !picker.open => None,
                GifView::Search => Some(Action::SearchGifs(picker.query.clone())),
                GifView::Favorites => None,
                view => Some(Action::ShowGifs(view)),
            };
            if let Some(again) = again {
                app.client.dispatch(again);
            }
            Task::batch([applied, app.sync()])
        }
    }
}

/// The provider after `now` among Discord's (empty), Tenor and Giphy,
/// leaving out one with no key written.
pub fn gif_next(now: &str, tenor: bool, giphy: bool) -> &'static str {
    let order = ["", "tenor", "giphy"];
    let at = order.iter().position(|known| *known == now).unwrap_or(0);
    (1..=order.len())
        .map(|step| order[(at + step) % order.len()])
        .find(|next| match *next {
            "tenor" => tenor,
            "giphy" => giphy,
            _ => true,
        })
        .unwrap_or("")
}

/// GIF Provider: who the picker's field says it searches, while it's on;
/// Discord's own when none is chosen or its key is missing.
pub fn gif_searched(prefs: &Prefs) -> Option<&'static str> {
    on(prefs, ImageExtras::GifProvider).then(|| match provider(prefs) {
        Some((provider, _)) => provider.name(),
        None => "Klipy",
    })
}

/// Image Lens: how much it enlarges and how large it is, while it's on.
pub fn lens(prefs: &Prefs) -> Option<(f32, f32)> {
    on(prefs, ImageExtras::ImageLens).then(|| {
        (
            crate::image_lens::zoom_of(plugins::text_of(prefs, plugins::LENS_ZOOM)),
            crate::image_lens::size_of(plugins::text_of(prefs, plugins::LENS_SIZE)),
        )
    })
}

/// Image Markup: whether a waiting picture's tile has its brush.
pub fn markup(prefs: &Prefs) -> bool {
    on(prefs, ImageExtras::ImageMarkup)
}

/// A message's files on their way, as Upload Details timed them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Going {
    /// When it was first seen going, and how far it was then.
    since: Instant,
    first: u8,
    percent: u8,
    /// Bytes a second, when the files' sizes are known; seconds left.
    speed: Option<f64>,
    left: Option<u64>,
}

thread_local! {
    /// The messages whose files go now, by item: the window's thread's.
    static GOING: RefCell<HashMap<String, Going>> = RefCell::new(HashMap::new());
}

/// How fast `total` bytes go and how long is left, having gone from
/// `first` to `percent` hundredths in `seconds`.
pub fn pace(first: u8, percent: u8, total: u64, seconds: f64) -> (Option<f64>, Option<u64>) {
    let done = f64::from(percent.saturating_sub(first));
    if done <= 0.0 || seconds < 0.3 {
        return (None, None);
    }
    let left = seconds * f64::from(100 - percent.min(100)) / done;
    let speed = (total > 0).then(|| total as f64 * done / 100.0 / seconds);
    (speed, Some(left.ceil() as u64))
}

/// Seconds as "42 s" or "3 min 5 s".
pub fn time_words(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        _ => format!("{} min {} s", seconds / 60, seconds % 60),
    }
}

/// Upload Details, after each change: the messages whose files go are
/// timed, and those that went are forgotten.
pub fn uploads_sync(app: &App) {
    let going_on = on(&app.layout.prefs, ImageExtras::UploadDetails);
    GOING.with(|going| {
        let mut going = going.borrow_mut();
        if !going_on {
            going.clear();
            return;
        }
        let now = Instant::now();
        let mut seen: Vec<&str> = Vec::new();
        for message in app.client.state().messages.iter().rev().take(50) {
            let Some(chat::UploadStage::Uploading { percent }) = message
                .upload
                .filter(|_| message.delivery == chat::Delivery::Sending)
            else {
                continue;
            };
            seen.push(&message.item);
            let total: u64 = message
                .attachments
                .iter()
                .filter_map(|attachment| attachment.size)
                .sum();
            let entry = going.entry(message.item.clone()).or_insert(Going {
                since: now,
                first: percent,
                percent,
                speed: None,
                left: None,
            });
            entry.percent = percent;
            let (speed, left) = pace(
                entry.first,
                percent,
                total,
                now.duration_since(entry.since).as_secs_f64(),
            );
            if left.is_some() {
                entry.speed = speed;
                entry.left = left;
            }
        }
        if going.len() != seen.len() {
            going.retain(|item, _| seen.contains(&item.as_str()));
        }
    });
}

/// Upload Details: what follows a message's bar while its files go, such
/// as "1.2 MB/s, 14 s left"; none until it's known.
pub fn upload_detail(prefs: &Prefs, message: &ChatMessage) -> Option<String> {
    if !on(prefs, ImageExtras::UploadDetails) {
        return None;
    }
    let going = GOING.with(|going| going.borrow().get(&message.item).copied())?;
    let left = time_words(going.left?);
    Some(match going.speed {
        Some(speed) => t(format!(
            "{}/s, {left} left",
            chat::file_size(speed.round() as u64)
        )),
        None => t(format!("about {left} left")),
    })
}

/// Upload Details: the window's title led by the share sent of the files
/// going, which the taskbar shows with it.
pub fn titled(app: &App, title: String) -> String {
    if !on(&app.layout.prefs, ImageExtras::UploadDetails) {
        return title;
    }
    let percent = GOING.with(|going| {
        let going = going.borrow();
        let count = u32::try_from(going.len()).ok().filter(|count| *count > 0)?;
        Some(
            going
                .values()
                .map(|going| u32::from(going.percent))
                .sum::<u32>()
                / count,
        )
    });
    match percent {
        Some(percent) => format!("↑ {percent}% · {title}"),
        None => title,
    }
}

/// What Fake Messages' commands ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeAsk {
    Message(String),
    System(String),
    React(String, usize),
    Tag(String),
    Clear,
}

/// A command's word and what follows it, when `text` starts with one.
fn command(text: &str) -> Option<(String, &str)> {
    let text = text.trim();
    let rest = text.strip_prefix('/')?;
    let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Some((word.to_ascii_lowercase(), after.trim()))
}

/// Which of Fake Messages' commands `text` is, if one.
pub fn fake_asked(text: &str) -> Option<FakeAsk> {
    let (word, rest) = command(text)?;
    Some(match word.as_str() {
        "fake" if !rest.is_empty() => FakeAsk::Message(rest.to_owned()),
        "fakesystem" if !rest.is_empty() => FakeAsk::System(rest.to_owned()),
        "fakereact" if !rest.is_empty() => {
            let mut parts = rest.split_whitespace();
            let emoji = parts.next()?.to_owned();
            let count = parts.next().map_or(Some(1), |count| count.parse().ok())?;
            FakeAsk::React(emoji, count)
        }
        "faketag" => FakeAsk::Tag(rest.to_owned()),
        "fakeclear" if rest.is_empty() => FakeAsk::Clear,
        _ => return None,
    })
}

/// The reaction GIFs Image Commands asks nekos.best for.
pub const REACTIONS: [&str; 16] = [
    "hug", "pat", "kiss", "cuddle", "poke", "slap", "wave", "highfive", "cry", "dance", "laugh",
    "smile", "blush", "wink", "facepalm", "thumbsup",
];
/// The overlays it asks some-random-api.com for.
pub const OVERLAYS: [&str; 7] = [
    "gay",
    "glass",
    "wasted",
    "passed",
    "jail",
    "comrade",
    "triggered",
];

/// What Image Commands' command asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageAsk {
    /// A reaction GIF of this kind, and what to say with it.
    Reaction(&'static str, String),
    /// A template's meme: the template, its top and bottom lines.
    Meme(String, String, String),
    /// The picture replied to, with a top and a bottom line.
    Caption(String, String),
    Overlay(&'static str),
    /// `/img` with nothing it knows after it.
    Unknown,
}

/// Which of Image Commands' commands `text` is, if one.
pub fn image_asked(text: &str) -> Option<ImageAsk> {
    let (word, rest) = command(text)?;
    if word != "img" {
        return None;
    }
    let (kind, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let kind = kind.to_ascii_lowercase();
    let lines = |rest: &str| -> Vec<String> {
        rest.split('|').map(|line| line.trim().to_owned()).collect()
    };
    Some(match kind.as_str() {
        "meme" => {
            let (template, rest) = rest
                .trim()
                .split_once(|c: char| c == '|' || c.is_whitespace())
                .unwrap_or((rest.trim(), ""));
            let lines = lines(rest.trim_start().trim_start_matches('|'));
            let template: String = template
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
                .collect();
            if template.is_empty() {
                return Some(ImageAsk::Unknown);
            }
            ImageAsk::Meme(
                template.to_ascii_lowercase(),
                lines.first().cloned().unwrap_or_default(),
                lines.get(1).cloned().unwrap_or_default(),
            )
        }
        "caption" => {
            let lines = lines(rest);
            ImageAsk::Caption(
                lines.first().cloned().unwrap_or_default(),
                lines.get(1).cloned().unwrap_or_default(),
            )
        }
        "overlay" => {
            let asked = rest.trim().to_ascii_lowercase();
            match OVERLAYS.iter().find(|known| **known == asked) {
                Some(known) => ImageAsk::Overlay(known),
                None => ImageAsk::Unknown,
            }
        }
        _ => match REACTIONS.iter().find(|known| **known == kind) {
            Some(known) => ImageAsk::Reaction(known, rest.trim().to_owned()),
            None => ImageAsk::Unknown,
        },
    })
}

/// A meme's line as memegen.link's addresses write it: an underscore for
/// a space and its escapes for the characters an address can't hold.
pub fn meme_line(line: &str) -> String {
    if line.trim().is_empty() {
        return "_".to_owned();
    }
    let mut written = String::new();
    for c in line.trim().chars() {
        match c {
            ' ' => written.push('_'),
            '_' => written.push_str("__"),
            '-' => written.push_str("--"),
            '?' => written.push_str("~q"),
            '&' => written.push_str("~a"),
            '%' => written.push_str("~p"),
            '#' => written.push_str("~h"),
            '/' => written.push_str("~s"),
            '\\' => written.push_str("~b"),
            '<' => written.push_str("~l"),
            '>' => written.push_str("~g"),
            '"' => written.push_str("''"),
            '\n' => written.push_str("~n"),
            c if c.is_ascii_alphanumeric() || "!'()*,.:;=@$+~".contains(c) => written.push(c),
            c => written.push_str(&crate::browser::url_part(c.encode_utf8(&mut [0; 4]))),
        }
    }
    written
}

/// A template's meme, as a picture's address.
pub fn meme_link(template: &str, top: &str, bottom: &str) -> String {
    format!(
        "https://api.memegen.link/images/{template}/{}/{}.png",
        meme_line(top),
        meme_line(bottom)
    )
}

/// The picture at `picture` with the lines on it, as a picture's address.
pub fn caption_link(picture: &str, top: &str, bottom: &str) -> String {
    format!(
        "https://api.memegen.link/images/custom/{}/{}.png?background={}",
        meme_line(top),
        meme_line(bottom),
        crate::browser::url_part(picture)
    )
}

/// An avatar under an overlay, as a picture's address; the avatar goes as
/// a PNG, which the site reads.
pub fn overlay_link(kind: &str, avatar: &str) -> String {
    let avatar = avatar.replacen(".webp", ".png", 1);
    format!(
        "https://some-random-api.com/canvas/overlay/{kind}?avatar={}",
        crate::browser::url_part(&avatar)
    )
}

/// The GIF's address in nekos.best's answer.
pub fn reaction_link(answer: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    answer["results"][0]["url"]
        .as_str()
        .filter(|link| link.starts_with("https://"))
        .map(str::to_owned)
}

/// The message the composer replies to, if it does.
fn replied(app: &App) -> Option<&ChatMessage> {
    let state = app.client.state();
    match state.compose()? {
        Compose::Reply { item, .. } => state.message(item),
    }
}

/// The draft is let go, as after a message sent.
fn written(app: &mut App) -> Task<Message> {
    app.composer.draft.reset("");
    app.client.dispatch(Action::SetDraft(String::new()));
    app.composer.suggest.clear(&mut app.client);
    app.sync()
}

/// Fake Messages' command done: nothing goes to Discord.
fn fake(app: &mut App, ask: FakeAsk) -> Task<Message> {
    let state = app.client.state();
    let Some(room) = state.selected.clone() else {
        return Task::none();
    };
    let real = |message: &&std::sync::Arc<ChatMessage>| {
        !backcord_core::image_extras::is_fake(&message.item)
    };
    let last = state
        .messages
        .iter()
        .rev()
        .find(real)
        .map(|last| last.item.clone());
    // Whoever's replied to, or else this account as its last message
    // shows it, or as its card does.
    let like = replied(app).cloned().unwrap_or_else(|| {
        state
            .messages
            .iter()
            .rev()
            .filter(real)
            .find(|message| message.own)
            .map_or_else(
                || ChatMessage {
                    author: state.account_name.clone().unwrap_or_default(),
                    avatar: state.account_avatar.clone(),
                    own: true,
                    ..ChatMessage::default()
                },
                |own| ChatMessage::clone(own),
            )
    });
    match ask {
        FakeAsk::Message(body) => {
            backcord_core::image_extras::add_fake_message(
                &room,
                last.as_deref(),
                &like,
                &body,
                false,
            );
        }
        FakeAsk::System(body) => {
            backcord_core::image_extras::add_fake_message(
                &room,
                last.as_deref(),
                &like,
                &body,
                true,
            );
        }
        FakeAsk::React(emoji, count) => {
            let item = replied(app).map(|message| message.item.clone()).or(last);
            if let Some(item) = item {
                backcord_core::image_extras::set_fake_reaction(&item, &emoji, count);
            }
        }
        FakeAsk::Tag(text) => {
            if !like.sender.is_empty() {
                backcord_core::image_extras::set_fake_tag(&like.sender, &text);
            }
        }
        FakeAsk::Clear => {
            backcord_core::image_extras::clear_fakes();
        }
    }
    app.client.dispatch(Action::CancelCompose);
    app.client.dispatch(Action::RefilterHidden);
    written(app)
}

/// Enter in a Discord conversation's composer: Fake Messages' command is
/// done here and nothing goes; Image Commands' becomes a picture's link,
/// which goes as the message, or waits for nekos.best's answer, which
/// comes into the composer. None when `text` is neither, or their
/// plug-in is off.
pub fn enter(app: &mut App, text: &mut String) -> Option<Task<Message>> {
    if !text.trim_start().starts_with('/') {
        return None;
    }
    let prefs = &app.layout.prefs;
    if on(prefs, ImageExtras::FakeMessages)
        && let Some(ask) = fake_asked(text)
    {
        return Some(fake(app, ask));
    }
    if !on(prefs, ImageExtras::ImageCommands) {
        return None;
    }
    let refuse = |app: &mut App, why: &'static str| {
        app.client.dispatch(Action::Notice(tr(why).to_owned()));
        Some(app.sync())
    };
    match image_asked(text)? {
        ImageAsk::Meme(template, top, bottom) => {
            *text = meme_link(&template, &top, &bottom);
            None
        }
        ImageAsk::Caption(top, bottom) => {
            let picture = replied(app).and_then(|message| {
                message
                    .attachments
                    .iter()
                    .find(|attachment| attachment.image)
                    .and_then(|attachment| attachment.url.clone())
            });
            match picture {
                Some(picture) => {
                    *text = caption_link(&picture, &top, &bottom);
                    None
                }
                None => refuse(app, "Reply to a message with a picture to caption it."),
            }
        }
        ImageAsk::Overlay(kind) => {
            let avatar = replied(app)
                .map(|message| message.avatar.clone())
                .unwrap_or_else(|| app.client.state().account_avatar.clone())
                .filter(|avatar| avatar.starts_with("https://"));
            match avatar {
                Some(avatar) => {
                    *text = overlay_link(kind, &avatar);
                    None
                }
                None => refuse(app, "There's no avatar to put the overlay on."),
            }
        }
        ImageAsk::Reaction(kind, say) => {
            let room = app.client.state().selected.clone()?;
            if app.image_extras.imaging {
                return Some(Task::none());
            }
            app.image_extras.imaging = true;
            Some(Task::perform(
                async move {
                    let address = format!("https://nekos.best/api/v2/{kind}");
                    let answer =
                        backcord_core::backcord_discord::plugin_fetch::get(address).await?;
                    reaction_link(&answer).ok_or_else(|| "nekos.best sent no GIF.".to_owned())
                },
                move |came| Message::ImageExtras(Event::ImageCame(room.clone(), say, came)),
            ))
        }
        ImageAsk::Unknown => refuse(
            app,
            "Image Commands: /img hug, /img meme TEMPLATE | TOP | BOTTOM, /img caption TOP | BOTTOM or /img overlay KIND. Its gear in Plugins lists them all.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_are_paced_once_they_move() {
        assert_eq!(pace(10, 10, 1000, 5.0), (None, None), "nothing went yet");
        assert_eq!(pace(0, 50, 1000, 0.1), (None, None), "too soon to tell");
        let (speed, left) = pace(0, 50, 2_000_000, 2.0);
        assert_eq!(speed, Some(500_000.0));
        assert_eq!(left, Some(2));
        assert_eq!(pace(20, 60, 0, 4.0), (None, Some(4)), "sizes unknown");
        assert_eq!(time_words(42), "42 s");
        assert_eq!(time_words(185), "3 min 5 s");
    }

    #[test]
    fn fake_commands_are_read() {
        assert_eq!(
            fake_asked("/fake hi there"),
            Some(FakeAsk::Message("hi there".into()))
        );
        assert_eq!(
            fake_asked(" /FakeSystem left the group."),
            Some(FakeAsk::System("left the group.".into()))
        );
        assert_eq!(
            fake_asked("/fakereact 👍 12"),
            Some(FakeAsk::React("👍".into(), 12))
        );
        assert_eq!(
            fake_asked("/fakereact 👍"),
            Some(FakeAsk::React("👍".into(), 1))
        );
        assert_eq!(fake_asked("/fakereact 👍 many"), None);
        assert_eq!(fake_asked("/faketag"), Some(FakeAsk::Tag(String::new())));
        assert_eq!(
            fake_asked("/faketag BOSS"),
            Some(FakeAsk::Tag("BOSS".into()))
        );
        assert_eq!(fake_asked("/fakeclear"), Some(FakeAsk::Clear));
        assert_eq!(fake_asked("/fake"), None);
        assert_eq!(fake_asked("/faker hello"), None);
        assert_eq!(fake_asked("fake hello"), None);
    }

    #[test]
    fn image_commands_are_read_and_written_as_links() {
        assert_eq!(
            image_asked("/img hug you two"),
            Some(ImageAsk::Reaction("hug", "you two".into()))
        );
        assert_eq!(
            image_asked("/img meme Drake | tabs | spaces"),
            Some(ImageAsk::Meme(
                "drake".into(),
                "tabs".into(),
                "spaces".into()
            ))
        );
        assert_eq!(
            image_asked("/img caption top line"),
            Some(ImageAsk::Caption("top line".into(), String::new()))
        );
        assert_eq!(
            image_asked("/img overlay Wasted"),
            Some(ImageAsk::Overlay("wasted"))
        );
        assert_eq!(
            image_asked("/img meme drake  | tabs | spaces"),
            Some(ImageAsk::Meme(
                "drake".into(),
                "tabs".into(),
                "spaces".into()
            ))
        );
        assert_eq!(image_asked("/img overlay nope"), Some(ImageAsk::Unknown));
        assert_eq!(image_asked("/img"), Some(ImageAsk::Unknown));
        assert_eq!(image_asked("/image hug"), None);
        assert_eq!(
            meme_link("drake", "is it done?", "50% of it"),
            "https://api.memegen.link/images/drake/is_it_done~q/50~p_of_it.png"
        );
        assert_eq!(
            caption_link(
                "https://cdn.discordapp.com/a/b.png?ex=1&is=2",
                "",
                "so true"
            ),
            "https://api.memegen.link/images/custom/_/so_true.png?background=https%3A%2F%2Fcdn.discordapp.com%2Fa%2Fb.png%3Fex%3D1%26is%3D2"
        );
        assert_eq!(
            overlay_link(
                "jail",
                "https://cdn.discordapp.com/avatars/1/a.webp?size=80"
            ),
            "https://some-random-api.com/canvas/overlay/jail?avatar=https%3A%2F%2Fcdn.discordapp.com%2Favatars%2F1%2Fa.png%3Fsize%3D80"
        );
        assert_eq!(
            reaction_link(
                br#"{"results":[{"anime_name":"x","url":"https://nekos.best/api/v2/hug/1.gif"}]}"#
            ),
            Some("https://nekos.best/api/v2/hug/1.gif".into())
        );
        assert_eq!(
            reaction_link(br#"{"results":[{"url":"http://x/1.gif"}]}"#),
            None
        );
    }

    #[test]
    fn the_picker_button_steps_through_the_providers_with_a_key() {
        assert_eq!(gif_next("", true, true), "tenor");
        assert_eq!(gif_next("tenor", true, true), "giphy");
        assert_eq!(gif_next("giphy", true, true), "");
        assert_eq!(gif_next("", false, true), "giphy");
        assert_eq!(gif_next("tenor", true, false), "");
        assert_eq!(gif_next("", false, false), "");
    }
}
