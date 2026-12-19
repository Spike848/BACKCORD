//! Discord's Custom Typing Indicator window (a Nitro perk), opened from
//! the editor's tile: in place of "is typing...", three emojis that move
//! in one of three ways and a word from Discord's list ("is yapping..."),
//! which everyone in the chat sees while its owner is the only one typing.
//!
//! The emojis are written in a field, up to three: Unicode ones typed or
//! pasted, Discord's `:shortcode:`s, and custom ones by their `:name:` or
//! as Discord writes them (`<:name:id>`). The animation takes all three,
//! as Discord's editor does. Apply hands the style to the core
//! (`Action::ChooseTypingStyle`), which keeps it with the profile's other
//! edits until they're saved; Reset goes back to Discord's own line.

use backcord_core::{
    application::Action,
    chat::CustomEmoji,
    chat::typing_style::{EMOJIS, SUGGESTIONS, TypingAnimation, TypingEmoji, TypingStyle},
};
use iced::{
    Alignment, Border, Color, Element, Length, Task,
    widget::{Space, button, column, container, mouse_area, opaque, row, stack, text},
};

use super::{Event as ProfileEvent, Shown, editor::Event as EditorEvent};
use crate::{
    app::Message,
    controls::{self, Kind, action, lights, placed},
    ctx::Cx,
    fonts::{BOLD, SEMIBOLD},
    form,
    pictures::Icon,
    style::{faded, rounded},
    widgets::Pic,
};

/// The window's most, and the room kept round it in a smaller one.
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 720.0;
const ROOM: f32 = 32.0;
/// The emojis' field.
const FIELD: &str = "typing-style-emojis";
/// An emoji's slot, and its picture in it and in the preview.
const SLOT: f32 = 56.0;
const SLOT_EMOJI: u32 = 32;
const PREVIEW_EMOJI: u32 = 20;
/// The emojis Surprise Me draws from.
const SURPRISE: [&str; 16] = [
    "🔥", "✨", "💬", "⌨️", "🐱", "🐶", "🌸", "🎉", "💜", "🌈", "⭐", "🍕", "👀", "💭", "🎵", "🦋",
];

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    /// The emojis' field as written.
    Emojis(String),
    /// An emoji the expression picker gave, as the composer writes it,
    /// added to the field.
    Picked(String),
    Animation(TypingAnimation),
    /// A word of Discord's list, by its place.
    Word(u16),
    Surprise,
    /// Back to Discord's own "is typing...".
    Reset,
    Apply,
}

/// An emoji the expression picker gave for the window.
pub(crate) fn picked(emoji: String) -> Message {
    message(Event::Picked(emoji))
}

fn message(event: Event) -> Message {
    Message::Profile(ProfileEvent::Editor(EditorEvent::Typing(event)))
}

/// One of the emojis chosen: as Discord keeps it, as the field writes it,
/// and a custom one's picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub emoji: TypingEmoji,
    pub label: String,
    picture: Option<String>,
}

/// The window while it's open: the style as chosen, and how it opened.
pub struct Window {
    start: Option<TypingStyle>,
    /// The emojis' field as written, and the emojis read from it.
    pub field: String,
    pub emojis: Vec<Chosen>,
    pub animation: TypingAnimation,
    /// An index into Discord's words; 0 is its plain "typing".
    pub suggestion: u16,
}

impl Window {
    /// On the style as it stands, its custom emojis named as `custom` has
    /// them.
    pub fn new(style: Option<TypingStyle>, custom: &[CustomEmoji]) -> Self {
        // An animation without the three emojis shows none, so it starts as
        // none and opening the window changes nothing.
        let start = style.filter(|style| !style.is_empty()).map(|mut style| {
            style.emojis.truncate(EMOJIS);
            style.animation = style.shown_animation();
            style
        });
        let emojis: Vec<Chosen> = start
            .iter()
            .flat_map(|style| &style.emojis)
            .map(|emoji| chosen(emoji, custom))
            .collect();
        Self {
            field: written(&emojis),
            emojis,
            animation: start
                .as_ref()
                .map_or(TypingAnimation::None, |style| style.animation),
            suggestion: start.as_ref().map_or(0, |style| style.suggestion),
            start,
        }
    }

    /// The style as chosen: none when it says nothing, Discord's own line.
    /// The emojis move only when all three are there.
    pub fn style(&self) -> Option<TypingStyle> {
        let style = TypingStyle {
            emojis: self
                .emojis
                .iter()
                .map(|chosen| chosen.emoji.clone())
                .collect(),
            animation: if self.animates() {
                self.animation
            } else {
                TypingAnimation::None
            },
            suggestion: self.suggestion,
        };
        (!style.is_empty()).then_some(style)
    }

    /// Whether Apply would change anything.
    pub fn changed(&self) -> bool {
        self.style() != self.start
    }

    /// The emojis may move: all three are chosen.
    pub fn animates(&self) -> bool {
        self.emojis.len() == EMOJIS
    }

    /// The word shown: "typing" for a number Discord added since.
    pub fn word(&self) -> &'static str {
        SUGGESTIONS
            .get(usize::from(self.suggestion))
            .copied()
            .unwrap_or(SUGGESTIONS[0])
    }

    fn update(&mut self, event: Event, custom: &[CustomEmoji]) {
        match event {
            Event::Emojis(field) => {
                self.emojis = read_emojis(&field, custom);
                self.field = field;
            }
            Event::Picked(emoji) => {
                let field = format!("{}{emoji}", self.field);
                self.update(Event::Emojis(field), custom);
            }
            Event::Animation(animation) => self.animation = animation,
            Event::Word(word) => {
                if usize::from(word) < SUGGESTIONS.len() {
                    self.suggestion = word;
                }
            }
            Event::Surprise => {
                let tick = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as usize);
                // Three of the set, none twice.
                let count = SURPRISE.len();
                let first = tick % count;
                let second = (first + 1 + (tick / 7) % (count - 1)) % count;
                let mut third = (tick / 53) % count;
                while third == first || third == second {
                    third = (third + 1) % count;
                }
                self.emojis = [first, second, third]
                    .map(|at| chosen(&TypingEmoji::Unicode(SURPRISE[at].to_owned()), custom))
                    .to_vec();
                self.field = written(&self.emojis);
                self.animation = TypingAnimation::ALL[1 + (tick / 11) % 3];
                self.suggestion = (1 + (tick / 13) % (SUGGESTIONS.len() - 1)) as u16;
            }
            Event::Reset => {
                self.emojis.clear();
                self.field.clear();
                self.animation = TypingAnimation::None;
                self.suggestion = 0;
            }
            Event::Open | Event::Close | Event::Apply => {}
        }
    }
}

/// An emoji as the window shows it: a custom one by its `:name:` when
/// `custom` knows it, else as Discord writes it.
fn chosen(emoji: &TypingEmoji, custom: &[CustomEmoji]) -> Chosen {
    match emoji {
        TypingEmoji::Unicode(text) => Chosen {
            emoji: emoji.clone(),
            label: text.clone(),
            picture: None,
        },
        TypingEmoji::Custom { id, animated } => {
            let known = custom.iter().find(|known| known.id == *id);
            Chosen {
                emoji: emoji.clone(),
                label: known.map_or_else(
                    || format!("<{}:emoji:{id}>", if *animated { "a" } else { "" }),
                    |known| known.text.clone(),
                ),
                picture: known
                    .map(|known| known.picture.clone())
                    .filter(|picture| !picture.is_empty())
                    .or_else(|| backcord_core::discord::emoji_picture(id)),
            }
        }
    }
}

/// The emojis as the field writes them, a space between.
fn written(emojis: &[Chosen]) -> String {
    emojis
        .iter()
        .map(|chosen| chosen.label.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first three emojis written in `text`: Unicode ones, Discord's
/// `:shortcode:`s, custom ones by their `:name:` as `custom` has them or
/// as Discord writes them (`<:name:id>`, `<a:name:id>`). What's none of
/// them is passed over.
pub fn read_emojis(text: &str, custom: &[CustomEmoji]) -> Vec<Chosen> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if found.len() == EMOJIS {
            break;
        }
        match discord_form(rest)
            .or_else(|| named(rest, custom))
            .or_else(|| unicode(rest))
        {
            Some((emoji, used)) => {
                found.push(chosen(&emoji, custom));
                rest = &rest[used..];
            }
            None => rest = &rest[first.len_utf8()..],
        }
    }
    found
}

/// A custom emoji as Discord writes it, and how much of `text` it took.
fn discord_form(text: &str) -> Option<(TypingEmoji, usize)> {
    let body = text.strip_prefix('<')?;
    let close = body.find('>')?;
    let inner = &body[..close];
    let (animated, inner) = match inner.strip_prefix("a:") {
        Some(inner) => (true, inner),
        None => (false, inner.strip_prefix(':')?),
    };
    let (_, id) = inner.split_once(':')?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((
        TypingEmoji::Custom {
            id: id.to_owned(),
            animated,
        },
        close + 2,
    ))
}

/// A `:name:`: a custom emoji `custom` has, else Discord's shortcode of a
/// Unicode one.
fn named(text: &str, custom: &[CustomEmoji]) -> Option<(TypingEmoji, usize)> {
    let body = text.strip_prefix(':')?;
    let close = body.find(':')?;
    let name = &body[..close];
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let used = close + 2;
    let key = format!(":{name}:");
    if let Some(known) = custom.iter().find(|known| known.text == key) {
        return Some((
            TypingEmoji::Custom {
                id: known.id.clone(),
                animated: known.animated,
            },
            used,
        ));
    }
    let emoji = emojis::get_by_shortcode(name)?;
    Some((TypingEmoji::Unicode(emoji.as_str().to_owned()), used))
}

/// The longest Unicode emoji `text` starts with: a sequence joined or
/// toned whole.
fn unicode(text: &str) -> Option<(TypingEmoji, usize)> {
    // The longest first: the 16th letter's end, then back towards one.
    let last = text
        .char_indices()
        .nth(15)
        .map_or(text.len(), |(at, letter)| at + letter.len_utf8());
    text[..last]
        .char_indices()
        .map(|(at, letter)| at + letter.len_utf8())
        .rev()
        .find_map(|end| {
            emojis::get(&text[..end])
                .map(|emoji| (TypingEmoji::Unicode(emoji.as_str().to_owned()), end))
        })
}

/// What's done in the window, which opens over `editor`.
pub(super) fn update(
    editor: &mut super::editor::Editor,
    event: Event,
    cx: &mut Cx<'_>,
) -> Task<Message> {
    // An emoji picked joins what the field has.
    let event = match event {
        Event::Picked(emoji) => match &editor.typing {
            Some(window) => Event::Emojis(format!("{}{emoji}", window.field)),
            None => return Task::none(),
        },
        event => event,
    };
    // The custom emoji to name, only where they're read.
    let custom: Vec<CustomEmoji> = match event {
        Event::Open | Event::Emojis(_) | Event::Surprise => cx
            .client
            .app
            .emoji_sets()
            .into_iter()
            .flat_map(|set| set.emoji)
            .collect(),
        _ => Vec::new(),
    };
    match event {
        Event::Open => {
            let Some(start) = cx
                .state()
                .profile_editor
                .as_ref()
                .filter(|core| core.may_style_typing())
                .map(|core| core.typing_style.clone())
            else {
                return Task::none();
            };
            editor.stop_editing();
            editor.typing = Some(Window::new(start, &custom));
            return iced::widget::operation::focus(crate::app::NOBODY);
        }
        Event::Close => editor.typing = None,
        Event::Apply => {
            if let Some(window) = editor.typing.take() {
                cx.dispatch(Action::ChooseTypingStyle(window.style()));
            }
        }
        event => {
            if let Some(window) = &mut editor.typing {
                window.update(event, &custom);
            }
        }
    }
    Task::none()
}

/// Escape closes the window. Whether it took the key.
pub(super) fn escape(editor: &mut super::editor::Editor) -> bool {
    editor.typing.take().is_some()
}

/// The editor's tile: the line as the chat shows it, Discord's own
/// "is typing..." without a style.
pub(super) fn tile_face<'a>(
    ctx: crate::ctx::Ctx<'a>,
    style: Option<&TypingStyle>,
    name: &str,
) -> Element<'a, Message> {
    let mut line = row![]
        .spacing(4)
        .padding([0, 10])
        .align_y(Alignment::Center);
    if let Some(style) = style {
        let shown: Vec<Chosen> = style
            .shown_emojis()
            .iter()
            .map(|emoji| chosen(emoji, &[]))
            .collect();
        line = line.push(emoji_line(ctx, &shown, style.shown_animation()));
    }
    let word = style.map_or(SUGGESTIONS[0], TypingStyle::word);
    line.push(
        text(said(name, word))
            .size(14)
            .color(ctx.look.theme.text)
            .wrapping(text::Wrapping::None),
    )
    .into()
}

/// The three emojis moving as the chat will show them, once all three have
/// pictures; until then each as it stands, a custom one by its name.
fn emoji_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    emojis: &[Chosen],
    animation: TypingAnimation,
) -> Element<'a, Message> {
    let pictures: Option<Vec<_>> = emojis
        .iter()
        .map(|chosen| emoji_handle(ctx, chosen, PREVIEW_EMOJI * 2))
        .collect();
    match pictures {
        Some(pictures) if !pictures.is_empty() => {
            crate::typing::Emojis::animated(pictures, animation, ctx.plays)
        }
        _ => row(emojis
            .iter()
            .map(|chosen| emoji_face(ctx, chosen, PREVIEW_EMOJI)))
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
    }
}

/// An animation's name as Discord's picker gives it. "Wave" alone is
/// already a greeting's in the table ("Saluta"), so the motion's has a key
/// of its own, shown as "Wave" where nothing translates it.
fn animation_name(animation: TypingAnimation) -> &'static str {
    use backcord_iced_kit::i18n::tr;
    match animation {
        TypingAnimation::None => tr("None"),
        TypingAnimation::Pulse => tr("Pulse"),
        TypingAnimation::Ring => tr("Ring"),
        TypingAnimation::Wave => match tr("Wave (animation)") {
            "Wave (animation)" => "Wave",
            italian => italian,
        },
    }
}

/// "Alice is yapping...", in the words Discord's client has for each, as
/// the chat's typing line says it; Italian's differ more than by the word
/// ("si sta sfogando"), so the whole line is translated.
fn said(name: &str, word: &str) -> String {
    backcord_iced_kit::i18n::t(format!("{name} is {word}..."))
}

/// An emoji's picture at `size`: Twemoji's, or a custom one's once it has
/// come.
fn emoji_handle(
    ctx: crate::ctx::Ctx<'_>,
    chosen: &Chosen,
    size: u32,
) -> Option<iced::advanced::image::Handle> {
    match &chosen.emoji {
        TypingEmoji::Unicode(key) => {
            emojis::get(key).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), size))
        }
        TypingEmoji::Custom { .. } => chosen
            .picture
            .as_deref()
            .and_then(|url| ctx.picture(url, size, size, false)),
    }
}

/// An emoji's picture at `size`: Twemoji's, or a custom one's once it has
/// come; else its text.
fn emoji_face<'a>(ctx: crate::ctx::Ctx<'a>, chosen: &Chosen, size: u32) -> Element<'a, Message> {
    match emoji_handle(ctx, chosen, size) {
        Some(handle) => Pic::square(handle, size as f32).into(),
        None => text(chosen.label.clone())
            .size(size as f32 * 0.8)
            .color(ctx.look.theme.text)
            .wrapping(text::Wrapping::None)
            .into(),
    }
}

/// A choice of the animation's or the words': raised, lit under the
/// pointer, the chosen one in the accent's wash and edge; greyed without
/// a message.
fn chip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: impl text::IntoFragment<'a>,
    chosen: bool,
    pressed: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (raised, hover, accent) = (theme.raised, theme.hover, theme.accent);
    let enabled = pressed.is_some();
    let ink = if enabled { theme.text } else { theme.muted };
    button(
        text(label)
            .size(14)
            .color(ink)
            .wrapping(text::Wrapping::None),
    )
    .padding([6, 12])
    .on_press_maybe(pressed)
    .style(move |_, status| button::Style {
        background: Some(
            if chosen {
                faded(accent, 0.16)
            } else if enabled && lights(status) {
                hover
            } else {
                raised
            }
            .into(),
        ),
        border: Border {
            color: accent,
            width: if chosen { 2.0 } else { 0.0 },
            radius: 12.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// The window over the editor dimmed by half; a click on the dim
/// closes it.
pub(super) fn typing_style_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    window: &'a Window,
    shown: &'a Shown,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let width = WIDTH.min(ctx.look.window.width - ROOM);
    let height = HEIGHT.min(ctx.look.window.height - ROOM);
    let label = |words: &'static str| text(words).size(14).font(SEMIBOLD).color(theme.secondary);
    let note = |words: &'static str| text(words).size(12).color(theme.muted);
    // The line as the chat shows it: the emojis, then "Alice is yapping...".
    let name = shown.look.profile().name.clone();
    let mut line = row![].spacing(4).align_y(Alignment::Center);
    if window.animates() {
        line = line.push(emoji_line(ctx, &window.emojis, window.animation));
    }
    line = line.push(text(said(&name, window.word())).size(14).color(theme.text));
    let sunken = theme.sunken;
    let preview = container(line)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| rounded(sunken, 8));
    // The three slots, filled from the left.
    let line_colour = theme.line;
    let slots = row((0..EMOJIS).map(|at| -> Element<'a, Message> {
        let face = window.emojis.get(at).map_or_else(
            || Space::new().into(),
            |chosen| emoji_face(ctx, chosen, SLOT_EMOJI),
        );
        container(face)
            .center(SLOT)
            .style(move |_| crate::style::outlined(sunken, line_colour, 12.0))
            .into()
    }))
    .spacing(8);
    let field = form::field(
        theme,
        FIELD,
        backcord_iced_kit::i18n::tr("Up to 3 emojis, or a custom one's :name:"),
        &window.field,
    )
    .on_input(|field| message(Event::Emojis(field)));
    // Discord's expression picker beside it, as the bio's has.
    let pick = crate::composer::composer_button(
        ctx,
        crate::pictures::Icon::Smile,
        backcord_iced_kit::i18n::tr("Add an emoji"),
        20,
        theme.secondary,
        Some(Message::Format(crate::format::Event::TypingEmoji)),
    );
    let field = row![field, pick].spacing(8).align_y(Alignment::Center);
    let animations = row(
        TypingAnimation::ALL.map(|animation| -> Element<'a, Message> {
            chip(
                ctx,
                animation_name(animation),
                window.animation == animation && window.animates(),
                window
                    .animates()
                    .then(|| message(Event::Animation(animation))),
            )
        }),
    )
    .spacing(8);
    // Discord's texts, "is typing..." first, as its picker words them,
    // wrapped to the window: Italian's run longer.
    let chips = SUGGESTIONS.into_iter().enumerate().map(|(at, word)| {
        chip(
            ctx,
            backcord_iced_kit::i18n::t(format!("is {word}...")),
            usize::from(window.suggestion) == at,
            Some(message(Event::Word(at as u16))),
        )
    });
    let words = row(chips).spacing(8).wrap().vertical_spacing(8);
    let mut body = column![
        text(backcord_iced_kit::i18n::tr("Typing Indicator"))
            .size(20)
            .font(BOLD)
            .color(theme.text),
        note(backcord_iced_kit::i18n::tr(
            "When you're typing, others will see this instead of the default typing indicator."
        )),
        preview,
        label(backcord_iced_kit::i18n::tr("Emojis")),
        note(backcord_iced_kit::i18n::tr(
            "Select 3 emojis to replace the dots."
        )),
        slots,
        field,
        label(backcord_iced_kit::i18n::tr("Animation")),
        animations,
    ]
    .spacing(12);
    body = body
        .push(label(backcord_iced_kit::i18n::tr("Text")))
        .push(note(backcord_iced_kit::i18n::tr(
            "Pick an option that shows after your name instead of \"is typing...\".",
        )))
        .push(words);
    let body = crate::widgets::scroll_view(body.padding(24))
        .height(Length::Fill)
        .style(crate::style::scrollbar(theme));
    let foot = row![
        action(
            theme,
            backcord_iced_kit::i18n::tr("Reset"),
            Kind::Plain,
            window.style().is_some().then(|| message(Event::Reset))
        ),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Surprise Me"),
            Kind::Plain,
            Some(message(Event::Surprise))
        ),
        Space::new().width(Length::Fill),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close))
        ),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Apply"),
            Kind::Primary,
            window.changed().then(|| message(Event::Apply))
        ),
    ]
    .spacing(8)
    .padding(16);
    let ground = theme.sidebar;
    let card = container(column![
        body,
        controls::bar(theme.line, Length::Fill, 1.0),
        foot
    ])
    .width(width)
    .height(height)
    .clip(true)
    .style(move |_| rounded(ground, 16).shadow(crate::style::window_shadow()));
    let close = ctx
        .look
        .icon_button(
            Icon::X,
            backcord_iced_kit::i18n::tr("Close"),
            message(Event::Close),
        )
        .size(32.0, 20)
        .below();
    let card = stack![card, placed(close, width - 32.0 - 12.0, 12.0)];
    let dim = Color {
        a: 0.5,
        ..Color::BLACK
    };
    let backdrop = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(dim)),
    )
    .on_press(message(Event::Close));
    opaque(stack![
        opaque(backdrop),
        container(opaque(card)).center(Length::Fill)
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> Vec<CustomEmoji> {
        vec![CustomEmoji {
            text: ":blob:".into(),
            id: "1400000000000000001".into(),
            animated: true,
            usable: true,
            picture: String::new(),
        }]
    }

    #[test]
    fn the_field_reads_unicode_shortcodes_and_custom_emojis_three_at_most() {
        let read = read_emojis("🔥 :sparkles: :blob: <:cat:99> 💬", &custom());
        assert_eq!(
            read.iter()
                .map(|chosen| chosen.emoji.clone())
                .collect::<Vec<_>>(),
            [
                TypingEmoji::Unicode("🔥".into()),
                TypingEmoji::Unicode("✨".into()),
                TypingEmoji::Custom {
                    id: "1400000000000000001".into(),
                    animated: true
                },
            ]
        );
        let read = read_emojis("<a:cat:99>👍🏽x", &[]);
        assert_eq!(
            read.iter()
                .map(|chosen| chosen.emoji.clone())
                .collect::<Vec<_>>(),
            [
                TypingEmoji::Custom {
                    id: "99".into(),
                    animated: true
                },
                TypingEmoji::Unicode("👍🏽".into()),
            ],
            "a toned emoji whole, what isn't one passed over"
        );
    }

    #[test]
    fn the_animation_takes_three_emojis_and_reset_is_discords_own_line() {
        let mut window = Window::new(None, &[]);
        assert!(!window.changed());
        window.update(Event::Emojis("🔥✨".into()), &[]);
        window.update(Event::Animation(TypingAnimation::Pulse), &[]);
        window.update(Event::Word(1), &[]);
        let style = window.style().expect("a style");
        assert_eq!(
            style.animation,
            TypingAnimation::None,
            "two emojis don't move"
        );
        assert_eq!(style.word(), "yapping");
        window.update(Event::Emojis("🔥✨💬".into()), &[]);
        assert_eq!(
            window.style().map(|style| style.animation),
            Some(TypingAnimation::Pulse)
        );
        window.update(Event::Reset, &[]);
        assert_eq!(window.style(), None);
        assert!(!window.changed(), "as it opened");
    }

    #[test]
    fn surprise_me_draws_three_emojis_a_motion_and_a_word() {
        let mut window = Window::new(None, &[]);
        window.update(Event::Surprise, &[]);
        let style = window.style().expect("a style");
        assert_eq!(style.emojis.len(), EMOJIS);
        assert_ne!(style.animation, TypingAnimation::None);
        assert!((1..SUGGESTIONS.len()).contains(&usize::from(style.suggestion)));
        assert_eq!(
            read_emojis(&window.field, &[]).len(),
            EMOJIS,
            "the field writes them"
        );
        assert!(window.changed());
    }

    #[test]
    fn a_saved_style_opens_unchanged_its_custom_emoji_by_name() {
        let saved = TypingStyle {
            emojis: vec![
                TypingEmoji::Custom {
                    id: "1400000000000000001".into(),
                    animated: true,
                },
                TypingEmoji::Unicode("🔥".into()),
                TypingEmoji::Custom {
                    id: "7".into(),
                    animated: false,
                },
            ],
            animation: TypingAnimation::Ring,
            suggestion: 3,
        };
        let window = Window::new(Some(saved.clone()), &custom());
        assert_eq!(window.field, ":blob: 🔥 <:emoji:7>");
        assert_eq!(window.style(), Some(saved));
        assert!(!window.changed());
        assert_eq!(
            read_emojis(&window.field, &custom()).len(),
            3,
            "it reads back"
        );
    }
}
