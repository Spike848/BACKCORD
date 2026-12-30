//! Translating messages, with a service chosen in Settings' Language
//! (`settings/pages/language.rs`): a message's menu offers Translate, and
//! the translation shows under the message's text until Revert
//! Translation; with Translate before sending on, Enter in the composer
//! shows what was written translated in a bar over it, and Enter again or
//! Send translation sends that. The requests are
//! `backcord_discord::translate`'s; nothing goes anywhere until a service
//! is chosen. See "Translating messages" in docs/client/timeline.md.

use std::collections::HashMap;

use backcord_core::backcord_discord::translate::{self as service, Failure, LANGUAGES, Service};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, column, container, row, text},
};

pub use service::Translated;

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    fonts::ITALIC,
    layout::Prefs,
    pictures::Icon,
    style::{corners, rounded},
};

/// The services Settings offers, after None, in order.
pub const SERVICES: [&str; 3] = ["LibreTranslate", "DeepL", "Google Translate"];

/// The service Settings chose, with what it needs written: none until then.
pub fn service(prefs: &Prefs) -> Option<Service> {
    let written = |field: &Option<String>| field.as_deref().unwrap_or_default().trim().to_owned();
    match prefs.translator? {
        1 => {
            let url = written(&prefs.libretranslate_url);
            (!url.is_empty()).then(|| Service::LibreTranslate {
                url,
                key: written(&prefs.libretranslate_key),
            })
        }
        2 => Some(Service::DeepL {
            key: written(&prefs.deepl_key),
        }),
        3 => Some(Service::Google {
            key: written(&prefs.google_translate_key),
        }),
        _ => None,
    }
    .filter(|service| !matches!(service, Service::DeepL { key } | Service::Google { key } if key.is_empty()))
}

/// The language of [`LANGUAGES`] with this code.
fn known(code: Option<&str>) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(known, _)| Some(*known) == code)
        .map(|(known, _)| *known)
}

/// The interface's language, as a code of [`LANGUAGES`].
fn interface(prefs: &Prefs) -> &'static str {
    let code = crate::settings::language(prefs).code();
    LANGUAGES
        .iter()
        .find(|(known, _)| code.starts_with(known))
        .map_or("en", |(known, _)| *known)
}

/// The language messages are translated into: the one chosen, else the
/// interface's.
pub fn target(prefs: &Prefs) -> &'static str {
    known(prefs.translate_to.as_deref()).unwrap_or_else(|| interface(prefs))
}

/// The language what's written goes in, with Translate before sending:
/// English unless chosen.
pub fn sent_target(prefs: &Prefs) -> &'static str {
    known(prefs.translate_sent_to.as_deref()).unwrap_or("en")
}

/// A language's name in itself, or its code for one not listed.
pub fn language_name(code: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or_else(|| code.to_uppercase(), |(_, name)| (*name).to_owned())
}

/// What a failure says, in the window's language.
pub fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::Address => {
            tr("LibreTranslate's address must start with http:// or https://.").to_owned()
        }
        Failure::Unreachable => tr("Couldn't reach the translation service.").to_owned(),
        Failure::TimedOut => tr("The translation service didn't answer in time.").to_owned(),
        Failure::Key => {
            tr("The translation service refused the API key. Check it in Settings, Language.")
                .to_owned()
        }
        Failure::Quota => tr("The translation service's quota is used up.").to_owned(),
        Failure::Busy => tr("Too many translations at once. Try again in a moment.").to_owned(),
        Failure::Refused(status, said) if said.is_empty() => t(format!(
            "The translation service answered with error {status}."
        )),
        Failure::Refused(_, said) => t(format!("The translation service answered: {said}")),
        Failure::Unreadable => tr("The translation service's answer couldn't be read.").to_owned(),
    }
}

/// A translation asked for, as it shows.
#[derive(Clone, Debug)]
pub enum Shown {
    Translating,
    Done(Translated),
    Failed(Failure),
}

/// A message's translation, as it was asked for.
struct Asked {
    /// The [`digest`] of the text it's of: an edited message keeps its
    /// item, and its old text's translation isn't the new one's.
    of: u64,
    /// The [`way`] it was asked for, when that's known.
    by: Option<u64>,
    shown: Shown,
    /// Taken away with Revert Translation: kept, so that Translate has it
    /// back without asking the service again.
    reverted: bool,
}

/// The messages translated, by item, while BACKCORD runs; with Auto Translate,
/// the last [`KEPT`] or so of those no longer loaded.
#[derive(Default)]
pub struct Translations {
    shown: HashMap<String, Asked>,
    /// Auto Translate: the messages already asked for, shown or not, each
    /// with the [`digest`] of the text asked for and the [`way`] it was.
    auto_asked: HashMap<String, (u64, u64)>,
    /// How often each that failed was tried, and how many are asked for
    /// now.
    auto_tries: HashMap<String, u8>,
    auto_waiting: usize,
}

impl Translations {
    /// The translation of `item` as it reads now, `body`.
    pub fn get(&self, item: &str, body: &str) -> Option<&Shown> {
        self.shown
            .get(item)
            .filter(|asked| !asked.reverted && asked.of == digest(body))
            .map(|asked| &asked.shown)
    }

    /// Takes away what shows of `item`, whose text is `body`, when that's
    /// known: whether anything did, of that text. A translation that came is
    /// kept for [`Self::back`].
    fn revert(&mut self, item: &str, body: Option<&str>) -> bool {
        let Some(asked) = self.shown.get_mut(item).filter(|asked| !asked.reverted) else {
            return false;
        };
        let current = body.is_none_or(|body| digest(body) == asked.of);
        if current && asked.by.is_some() && matches!(asked.shown, Shown::Done(_)) {
            asked.reverted = true;
        } else {
            self.shown.remove(item);
        }
        current
    }

    /// Shows again the translation of `item` that was reverted, if it's of
    /// the text `body` and what would be asked for now, `by`.
    fn back(&mut self, item: &str, body: &str, by: u64) -> bool {
        match self.shown.get_mut(item) {
            Some(asked) if asked.reverted && asked.by == Some(by) && asked.of == digest(body) => {
                asked.reverted = false;
                true
            }
            _ => false,
        }
    }

    /// Lets go of the translations reverted, which show nowhere: as the
    /// account is left and as App Lock shuts.
    pub fn forget_reverted(&mut self) {
        self.shown.retain(|_, asked| !asked.reverted);
    }

    /// The text of `item` that `of` is the digest of may be asked for
    /// again; a newer text asked for since stays asked for.
    fn ask_again(&mut self, item: &str, of: u64) {
        if self.auto_asked.get(item).is_some_and(|asked| asked.0 == of) {
            self.auto_asked.remove(item);
        }
    }
}

impl Translations {
    /// Lets go of what's kept of messages that aren't `loaded` any more, once
    /// there's [`KEPT`] more than the `now` loaded: a room left open for days
    /// with Auto Translate on kept the text of each message that passed.
    fn let_go(&mut self, now: usize, loaded: impl Fn(&str) -> bool) {
        if self.auto_asked.len().max(self.shown.len()) <= KEPT + now {
            return;
        }
        self.shown
            .retain(|item, asked| matches!(asked.shown, Shown::Translating) || loaded(item));
        self.auto_asked.retain(|item, _| loaded(item));
        self.auto_tries.retain(|item, _| loaded(item));
    }
}

/// How many messages no longer loaded keep their translations, so a room
/// come back to shows them at once.
const KEPT: usize = 500;

/// A text's digest, to tell whether a message still reads as it did without
/// keeping the text a second time.
fn digest(body: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::hash::DefaultHasher::new();
    body.hash(&mut hasher);
    hasher.finish()
}

/// The way a translation is asked for, as a digest: the service, with its
/// address and key, and the language.
fn way(service: &Service, target: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::hash::DefaultHasher::new();
    (service, target).hash(&mut hasher);
    hasher.finish()
}

/// The [`way`] a message would be asked for now, for the answers tests give.
#[cfg(test)]
pub fn way_now(prefs: &Prefs) -> u64 {
    way(&service(prefs).expect("a service"), target(prefs))
}

/// The composer's draft being translated before it's sent: its room, the
/// text it was of, how it is, and whether Send original was chosen.
pub struct Outgoing {
    pub room: String,
    pub original: String,
    pub shown: Shown,
    as_written: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A message's menu's Translate, or Revert Translation.
    Toggle(String),
    /// Revert Translation, or a failure dismissed, under a message.
    Revert(String),
    /// A message's translation came: the message, the text it was of and
    /// the [`way`] it was asked for.
    Translated(String, String, u64, Result<Translated, Failure>),
    /// Auto Translate's translation came: shown unless it was already in
    /// the language wanted.
    AutoTranslated(String, String, Result<Translated, Failure>),
    /// One that failed may be asked for again: the message and the
    /// [`digest`] of the text it was of.
    AutoAgain(String, u64),
    /// The draft's translation came: its room and the text it was of.
    Draft(String, String, Result<Translated, Failure>),
    /// The bar over the composer: send the translation, send what was
    /// written, or neither.
    Send,
    SendOriginal,
    Cancel,
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle(item) => {
            let body = app
                .client
                .state()
                .message(&item)
                .map(|message| message.body.clone());
            let translations = &mut app.timeline.translations;
            // One of the text before an edit doesn't show: there's nothing
            // to revert, and the new text is asked for.
            if translations.revert(&item, body.as_deref()) {
                return Task::none();
            }
            let Some(service) = service(&app.layout.prefs) else {
                return Task::none();
            };
            let Some(body) = body.filter(|body| !body.trim().is_empty()) else {
                return Task::none();
            };
            let target = target(&app.layout.prefs);
            let by = way(&service, target);
            // Reverted and wanted again: it's here.
            if translations.back(&item, &body, by) {
                return Task::none();
            }
            let asked = Asked {
                of: digest(&body),
                by: Some(by),
                shown: Shown::Translating,
                reverted: false,
            };
            translations.shown.insert(item.clone(), asked);
            Task::perform(
                {
                    let body = body.clone();
                    async move { service::translate(&service, &body, target).await }
                },
                move |result| Message::Translate(Event::Translated(item, body, by, result)),
            )
        }
        Event::Revert(item) => {
            app.timeline.translations.revert(&item, None);
            Task::none()
        }
        Event::Translated(item, body, by, result) => {
            // One reverted on its way and asked for again another way since
            // comes late: the present ask waits for its own answer.
            if let Some(asked) = app.timeline.translations.shown.get_mut(&item)
                && asked.of == digest(&body)
                && asked.by == Some(by)
                && matches!(asked.shown, Shown::Translating)
            {
                asked.shown = match result {
                    Ok(translated) => Shown::Done(translated),
                    Err(failure) => Shown::Failed(failure),
                };
            }
            Task::none()
        }
        Event::AutoTranslated(item, body, result) => {
            let of = digest(&body);
            // Edited while it was translated: the new text is asked for.
            let current = app
                .client
                .state()
                .message(&item)
                .is_none_or(|message| message.body == body);
            let translations = &mut app.timeline.translations;
            translations.auto_waiting = translations.auto_waiting.saturating_sub(1);
            let mut again = Task::none();
            if let Ok(translated) = result {
                translations.auto_tries.remove(&item);
                let target = target(&app.layout.prefs);
                let same = translated.from.as_deref() == Some(target)
                    || translated.text.trim() == body.trim();
                if !same && current && translations.get(&item, &body).is_none() {
                    let asked = translations.auto_asked.get(&item);
                    let asked = Asked {
                        of,
                        by: asked.filter(|asked| asked.0 == of).map(|asked| asked.1),
                        shown: Shown::Done(translated),
                        reverted: false,
                    };
                    translations.shown.insert(item, asked);
                }
            } else if current
                && translations
                    .auto_asked
                    .get(&item)
                    .is_some_and(|asked| asked.0 == of)
            {
                let tries = translations.auto_tries.entry(item.clone()).or_default();
                *tries += 1;
                if *tries < AUTO_TRIES {
                    again = Task::perform(tokio::time::sleep(AUTO_AGAIN), move |()| {
                        Message::Translate(Event::AutoAgain(item, of))
                    });
                }
            }
            Task::batch([again, auto(app)])
        }
        Event::AutoAgain(item, of) => {
            app.timeline.translations.ask_again(&item, of);
            auto(app)
        }
        Event::Draft(room, original, result) => {
            if let Some(outgoing) = &mut app.composer.translation
                && outgoing.room == room
                && outgoing.original == original
                && matches!(outgoing.shown, Shown::Translating)
            {
                outgoing.shown = match result {
                    Ok(translated) => Shown::Done(translated),
                    Err(failure) => Shown::Failed(failure),
                };
            }
            Task::none()
        }
        Event::Send => crate::composer::send(app),
        Event::SendOriginal => {
            if let Some(outgoing) = &mut app.composer.translation {
                outgoing.as_written = true;
            }
            crate::composer::send(app)
        }
        Event::Cancel => {
            app.composer.translation = None;
            crate::composer::refocus(app)
        }
    }
}

/// How many of the newest messages Auto Translate looks at in a channel.
const AUTO_LATEST: usize = 20;
/// How many it asks for at once, how often it tries one that fails, and how
/// long it waits before trying it again.
const AUTO_AT_ONCE: usize = 4;
const AUTO_TRIES: u8 = 3;
const AUTO_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// Auto Translate: the newest messages of others in the channel open, when
/// it's on for it, each asked for once, and one edited since once more.
pub fn auto(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !prefs.auto_translate.unwrap_or(false) {
        return Task::none();
    }
    let state = app.client.state();
    let Some(room) = state.selected.as_ref() else {
        return Task::none();
    };
    // Auto Translate's people: their messages wherever they write.
    let people =
        backcord_core::message_log::ids(prefs.auto_translate_people.as_deref().unwrap_or_default());
    let whole_room = prefs.auto_translate_rooms.contains(room);
    if !whole_room && people.is_empty() {
        return Task::none();
    }
    let chosen = |sender: &str| {
        let user = backcord_core::discord::sender_user(sender).unwrap_or(sender);
        people.iter().any(|id| id == user)
    };
    let Some(service) = service(prefs) else {
        return Task::none();
    };
    let target = target(prefs);
    let by = way(&service, target);
    app.timeline
        .translations
        .let_go(state.messages.len(), |item| state.message(item).is_some());
    let Translations {
        auto_asked: asked,
        auto_waiting: waiting,
        ..
    } = &mut app.timeline.translations;
    let mut tasks = Vec::new();
    for message in state.messages.iter().rev().take(AUTO_LATEST) {
        if message.own || message.body.trim().is_empty() || !(whole_room || chosen(&message.sender))
        {
            continue;
        }
        let of = digest(&message.body);
        if asked.get(&message.item).is_some_and(|asked| asked.0 == of) {
            continue;
        }
        // The next ones go as these come.
        if *waiting >= AUTO_AT_ONCE {
            break;
        }
        *waiting += 1;
        asked.insert(message.item.clone(), (of, by));
        let (item, body, service) = (message.item.clone(), message.body.clone(), service.clone());
        tasks.push(Task::perform(
            {
                let body = body.clone();
                async move { service::translate(&service, &body, target).await }
            },
            move |result| Message::Translate(Event::AutoTranslated(item, body, result)),
        ));
    }
    Task::batch(tasks)
}

/// Enter in the composer on `text`, with Translate before sending on:
/// the first Enter translates it and shows the translation over the
/// composer, returning what waits for it; the next, the translation shown
/// for the same text, puts it in `text` to send. None lets it go.
pub fn held(app: &mut App, text: &mut String) -> Option<Task<Message>> {
    let prefs = &app.layout.prefs;
    let service = prefs
        .translate_sent
        .then(|| service(prefs))
        .flatten()
        .filter(|_| !text.trim().is_empty());
    let room = app.client.state().selected.clone();
    let (Some(service), Some(room)) = (service, room) else {
        app.composer.translation = None;
        return None;
    };
    if let Some(outgoing) = app
        .composer
        .translation
        .take_if(|outgoing| outgoing.room == room && outgoing.original == *text)
    {
        match outgoing.shown {
            _ if outgoing.as_written => return None,
            Shown::Done(translated) => {
                *text = translated.text;
                return None;
            }
            Shown::Translating => {
                app.composer.translation = Some(outgoing);
                return Some(Task::none());
            }
            // Asked again after it failed.
            Shown::Failed(_) => {}
        }
    }
    let target = sent_target(&app.layout.prefs);
    let original = text.clone();
    app.composer.translation = Some(Outgoing {
        room: room.clone(),
        original: original.clone(),
        shown: Shown::Translating,
        as_written: false,
    });
    Some(Task::perform(
        {
            let original = original.clone();
            async move { service::translate(&service, &original, target).await }
        },
        move |result| Message::Translate(Event::Draft(room, original, result)),
    ))
}

/// A small button of words in the link's colour.
fn word_button<'a>(ctx: Ctx<'a>, label: &'a str, size: f32, event: Event) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    button(text(label).size(size))
        .padding(0)
        .on_press(Message::Translate(event))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(label, theme.text)
}

/// What shows under a message's text, `body`, for its translation, if one
/// was asked for.
pub fn under<'a>(ctx: Ctx<'a>, item: &str, body: &str) -> Option<Element<'a, Message>> {
    let shown = ctx.lanes.timeline.translations.get(item, body)?;
    let theme = ctx.look.theme;
    let size = crate::message::text_size(ctx);
    let item = item.to_owned();
    let element: Element<'a, Message> = match shown {
        Shown::Translating => text(tr("Translating..."))
            .size(14)
            .font(ITALIC)
            .color(theme.muted)
            .into(),
        Shown::Done(translated) => {
            let from = match &translated.from {
                Some(from) => t(format!("Translated from {}", language_name(from))),
                None => tr("Translated").to_owned(),
            };
            column![
                text(translated.text.clone())
                    .size(size)
                    .color(theme.text)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
                row![
                    ctx.look.glyph(Icon::Globe, 12, theme.muted),
                    text(from).size(12).color(theme.muted),
                    word_button(ctx, tr("Revert Translation"), 12.0, Event::Revert(item)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(2)
            .into()
        }
        Shown::Failed(failure) => row![
            text(failure_text(failure))
                .size(14)
                .color(theme.danger_text),
            word_button(ctx, tr("Dismiss"), 14.0, Event::Revert(item)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        // A long reason leaves Dismiss a line of its own, not no room.
        .wrap()
        .into(),
    };
    Some(container(element).padding(Padding::ZERO.top(4)).into())
}

/// The bar over the composer while its draft is translated before it's
/// sent: its translation, or why it didn't come, with what may be done.
pub fn bar<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let outgoing = ctx.composer.translation.as_ref()?;
    if ctx.state.selected.as_deref() != Some(outgoing.room.as_str())
        || ctx.state.draft() != outgoing.original
    {
        return None;
    }
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let target = language_name(sent_target(&ctx.layout.prefs));
    let mut body = column![].spacing(2).width(Length::Fill);
    let mut buttons = row![].spacing(12).align_y(Alignment::Center);
    match &outgoing.shown {
        Shown::Translating => {
            body = body.push(
                text(tr("Translating..."))
                    .size(14)
                    .font(ITALIC)
                    .color(theme.muted),
            );
        }
        Shown::Done(translated) => {
            body = body
                .push(
                    text(t(format!(
                        "Translated into {target}. Enter sends the translation."
                    )))
                    .size(12)
                    .color(theme.muted),
                )
                .push(
                    text(translated.text.clone())
                        .size(14)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            buttons = buttons.push(word_button(ctx, tr("Send translation"), 14.0, Event::Send));
            buttons = buttons.push(word_button(
                ctx,
                tr("Send original"),
                14.0,
                Event::SendOriginal,
            ));
        }
        Shown::Failed(failure) => {
            body = body.push(
                text(failure_text(failure))
                    .size(14)
                    .color(theme.danger_text),
            );
            buttons = buttons.push(word_button(
                ctx,
                tr("Send original"),
                14.0,
                Event::SendOriginal,
            ));
        }
    }
    let close = ctx
        .look
        .icon_button(
            Icon::X,
            tr("Cancel translation"),
            Message::Translate(Event::Cancel),
        )
        .size(28.0, 16);
    Some(
        container(
            row![
                ctx.look.glyph(Icon::Globe, 16, theme.muted),
                body,
                buttons,
                close
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::ZERO.left(14).right(4).top(6).bottom(6))
        .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(shown: Shown) -> Asked {
        Asked {
            of: 1,
            by: Some(2),
            shown,
            reverted: false,
        }
    }

    /// Another service, key or language is another translation.
    #[test]
    fn each_way_of_asking_is_its_own() {
        let deepl = |key: &str| Service::DeepL { key: key.into() };
        let google = Service::Google { key: "k".into() };
        assert_eq!(way(&deepl("k"), "it"), way(&deepl("k"), "it"));
        assert_ne!(way(&deepl("k"), "it"), way(&deepl("k"), "en"));
        assert_ne!(way(&deepl("k"), "it"), way(&deepl("other"), "it"));
        assert_ne!(way(&deepl("k"), "it"), way(&google, "it"));
    }

    #[test]
    fn a_room_open_for_days_keeps_the_translations_of_what_is_loaded() {
        let mut translations = Translations::default();
        let loaded = |item: &str| item.parse::<usize>().is_ok_and(|item| item >= KEPT);
        for item in 0..KEPT + 10 {
            translations.auto_asked.insert(item.to_string(), (1, 2));
            translations.auto_tries.insert(item.to_string(), 1);
            let failed = asked(Shown::Failed(Failure::Busy));
            translations.shown.insert(item.to_string(), failed);
        }
        translations
            .shown
            .insert("0".into(), asked(Shown::Translating));
        translations.let_go(10, loaded);
        assert_eq!(translations.shown.len(), KEPT + 10, "not too many yet");

        translations.auto_asked.insert("more".into(), (1, 2));
        translations.let_go(10, loaded);
        assert_eq!(translations.auto_asked.len(), 10);
        assert_eq!(translations.auto_tries.len(), 10);
        assert_eq!(translations.shown.len(), 11, "and the one on its way");
        assert!(translations.shown.contains_key("0"));
    }

    #[test]
    fn a_retry_of_an_edited_messages_old_text_doesnt_ask_for_the_new_one_twice() {
        let mut translations = Translations::default();
        translations
            .auto_asked
            .insert("item".into(), (digest("the new text"), 1));
        translations.ask_again("item", digest("the old text"));
        assert_eq!(
            translations.auto_asked.get("item"),
            Some(&(digest("the new text"), 1)),
            "still asked for"
        );
        translations.ask_again("item", digest("the new text"));
        assert!(translations.auto_asked.is_empty());
    }
}
