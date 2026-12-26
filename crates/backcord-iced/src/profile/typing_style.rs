//! Discord's Custom Typing Indicator window (a Nitro perk), opened from
//! the editor's tile: in place of "is typing...", three emojis that move
//! in one of three ways and a word from Discord's list ("is yapping..."),
//! which everyone in the chat sees while its owner is the only one typing.
//!
//! As in Discord's editor, each emoji is a slot whose press opens the
//! expression picker, and the emoji picked fills it and every empty slot;
//! they show as pictures alone, an animated custom one playing. The
//! animation takes all three. Apply hands the style to the core
//! (`Action::ChooseTypingStyle`), which keeps it with the profile's other
//! edits until they're saved; Reset goes back to Discord's own line.

use backcord_core::emoji::table as emojis;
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
    ctx::{Cx, Request},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::{faded, rounded},
    typing::{EmojiFace, Emojis},
};

/// The window's most, and the room kept round it in a smaller one.
const WIDTH: f32 = 520.0;
const HEIGHT: f32 = 720.0;
const ROOM: f32 = 32.0;
/// An emoji's slot and its picture in it, as large as Discord's.
const SLOT: f32 = 40.0;
const SLOT_EMOJI: u32 = 24;
/// The emojis Surprise Me draws from.
const SURPRISE: [&str; 16] = [
    "🔥", "✨", "💬", "⌨️", "🐱", "🐶", "🌸", "🎉", "💜", "🌈", "⭐", "🍕", "👀", "💭", "🎵", "🦋",
];

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    /// A slot pressed: the expression picker opens for it.
    Slot(usize),
    /// An emoji the expression picker gave, as the composer writes it, for
    /// the slot last pressed.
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

/// The window while it's open: the style as chosen, and how it opened.
pub struct Window {
    start: Option<TypingStyle>,
    pub emojis: Vec<TypingEmoji>,
    /// The slot the emoji picked goes in.
    slot: usize,
    pub animation: TypingAnimation,
    /// An index into Discord's words; 0 is its plain "typing".
    pub suggestion: u16,
}

impl Window {
    /// On the style as it stands.
    pub fn new(style: Option<TypingStyle>) -> Self {
        // An animation without the three emojis shows none, so it starts as
        // none and opening the window changes nothing.
        let start = style.filter(|style| !style.is_empty()).map(|mut style| {
            style.emojis.truncate(EMOJIS);
            style.animation = style.shown_animation();
            style
        });
        Self {
            emojis: start
                .as_ref()
                .map(|style| style.emojis.clone())
                .unwrap_or_default(),
            slot: 0,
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
            emojis: self.emojis.clone(),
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
            Event::Slot(at) => self.slot = at.min(EMOJIS - 1),
            // It fills the slot pressed and every empty one, as Discord's.
            Event::Picked(text) => {
                if let Some(emoji) = read_emoji(&text, custom) {
                    self.emojis.resize(EMOJIS, emoji.clone());
                    self.emojis[self.slot] = emoji;
                }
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
                    .map(|at| TypingEmoji::Unicode(SURPRISE[at].to_owned()))
                    .to_vec();
                self.animation = TypingAnimation::ALL[1 + (tick / 11) % 3];
                self.suggestion = (1 + (tick / 13) % (SUGGESTIONS.len() - 1)) as u16;
            }
            Event::Reset => {
                self.emojis.clear();
                self.animation = TypingAnimation::None;
                self.suggestion = 0;
            }
            Event::Open | Event::Close | Event::Apply => {}
        }
    }
}

/// The addresses of the custom emojis the tile and the open window show.
pub(super) fn pictures(style: Option<&TypingStyle>, window: Option<&Window>) -> Vec<String> {
    let kept: &[TypingEmoji] = style.map_or(&[], TypingStyle::shown_emojis);
    let written: &[TypingEmoji] = window.map_or(&[], |window| &window.emojis);
    kept.iter()
        .chain(written)
        .filter_map(|emoji| match emoji {
            TypingEmoji::Custom { id, animated } => {
                backcord_core::discord::custom_emoji_picture(id, *animated)
            }
            TypingEmoji::Unicode(_) => None,
        })
        .collect()
}

/// The first emoji written in `text`: a Unicode one, Discord's
/// `:shortcode:`, a custom one by its `:name:` as `custom` has it or as
/// Discord writes it (`<:name:id>`, `<a:name:id>`).
fn read_emoji(text: &str, custom: &[CustomEmoji]) -> Option<TypingEmoji> {
    text.char_indices().find_map(|(at, _)| {
        let rest = &text[at..];
        discord_form(rest)
            .or_else(|| named(rest, custom))
            .or_else(|| unicode(rest))
    })
}

/// The custom emoji `text` starts with, as Discord writes it.
fn discord_form(text: &str) -> Option<TypingEmoji> {
    let (inner, _) = text.strip_prefix('<')?.split_once('>')?;
    let (animated, inner) = match inner.strip_prefix("a:") {
        Some(inner) => (true, inner),
        None => (false, inner.strip_prefix(':')?),
    };
    let (_, id) = inner.split_once(':')?;
    let digits = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| TypingEmoji::Custom {
        id: id.to_owned(),
        animated,
    })
}

/// The `:name:` `text` starts with: a custom emoji `custom` has, else
/// Discord's shortcode of a Unicode one.
fn named(text: &str, custom: &[CustomEmoji]) -> Option<TypingEmoji> {
    let (name, _) = text.strip_prefix(':')?.split_once(':')?;
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let known = custom
        .iter()
        .find(|known| known.text.trim_matches(':') == name);
    if let Some(known) = known {
        return Some(TypingEmoji::Custom {
            id: known.id.clone(),
            animated: known.animated,
        });
    }
    let emoji = emojis::get_by_shortcode(name)?;
    Some(TypingEmoji::Unicode(emoji.as_str().to_owned()))
}

/// The longest Unicode emoji `text` starts with: a sequence joined or
/// toned whole.
fn unicode(text: &str) -> Option<TypingEmoji> {
    // The longest first: the 16th letter's end, then back towards one.
    let last = text.char_indices().nth(16).map_or(text.len(), |(at, _)| at);
    (1..=last)
        .rev()
        .filter(|end| text.is_char_boundary(*end))
        .find_map(|end| emojis::get(&text[..end]))
        .map(|emoji| TypingEmoji::Unicode(emoji.as_str().to_owned()))
}

/// What's done in the window, which opens over `editor`.
pub(super) fn update(
    editor: &mut super::editor::Editor,
    event: Event,
    cx: &mut Cx<'_>,
) -> Task<Message> {
    // The custom emoji to name, only where they're read.
    let custom: Vec<CustomEmoji> = match event {
        Event::Picked(_) => cx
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
            editor.typing = Some(Window::new(start));
            cx.request(Request::Ask);
            return iced::widget::operation::focus(crate::app::NOBODY);
        }
        Event::Slot(_) => {
            if let Some(window) = &mut editor.typing {
                window.update(event, &custom);
                return Task::done(Message::Format(crate::format::Event::TypingEmoji));
            }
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
                // An emoji picked has a picture to come.
                cx.request(Request::Ask);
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
        line = line.push(Emojis::new(
            ctx,
            style.shown_emojis(),
            style.shown_animation(),
        ));
    }
    let word = style.map_or(SUGGESTIONS[0], TypingStyle::word);
    line.push(
        container(elide(said(name, word)).size(14).color(ctx.look.theme.text))
            .width(Length::Shrink),
    )
    .into()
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

/// A choice of the animation's or the words': raised, lit under the
/// pointer, the chosen one in the accent's wash and edge; greyed without
/// a message.
fn chip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: impl Into<std::borrow::Cow<'a, str>>,
    chosen: bool,
    pressed: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (raised, hover, accent) = (theme.raised, theme.hover, theme.accent);
    let label = label.into();
    let enabled = pressed.is_some();
    let ink = if enabled { theme.text } else { theme.muted };
    crate::widgets::press::press(
        label.clone(),
        crate::widgets::press::Role::Option { chosen },
        theme.text,
        pressed.clone(),
    )
    .round(12.0, -1.0)
    .wrap(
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
        }),
    )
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
        line = line.push(Emojis::new(ctx, &window.emojis, window.animation));
    }
    line = line.push(text(said(&name, window.word())).size(14).color(theme.text));
    let sunken = theme.sunken;
    let preview = container(line)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| rounded(sunken, 8));
    // The three slots, each its emoji or a muted face, which opens the
    // expression picker for it.
    let slots = row((0..EMOJIS).map(|at| -> Element<'a, Message> {
        let face: Element<'a, Message> = match window.emojis.get(at) {
            Some(emoji) => EmojiFace::new(ctx, emoji, SLOT_EMOJI).view(SLOT_EMOJI as f32),
            None => ctx.look.glyph(Icon::Smile, 24, theme.muted).into(),
        };
        iced::widget::tooltip(
            crate::widgets::press::key_button(
                format!("{} {}", backcord_iced_kit::i18n::tr("Add an emoji"), at + 1),
                theme.text,
                8.0,
                Some(message(Event::Slot(at))),
                button(container(face).center(SLOT))
                    .padding(0)
                    .on_press(message(Event::Slot(at)))
                    .style(controls::lit_style(Some(theme.raised), theme.hover, 8.0)),
            ),
            controls::tip(theme, backcord_iced_kit::i18n::tr("Add an emoji")),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }))
    .spacing(8);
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
    let body = crate::widgets::scroll_view(body.padding(24)).height(Length::Fill);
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
            // Tab stays in the window over it (`app::focus`).
            .id(iced::widget::Id::new(controls::DIMMED))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(dim)),
    )
    .on_press(message(Event::Close));
    opaque(stack![
        opaque(backdrop),
        container(crate::widgets::motion::grow(opaque(card))).center(Length::Fill)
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
    fn what_the_picker_gives_reads_as_unicode_shortcodes_and_custom_emojis() {
        let reads = |text: &str| read_emoji(text, &custom());
        let unicode = |emoji: &str| Some(TypingEmoji::Unicode(emoji.into()));
        let blob = |id: &str, animated| {
            Some(TypingEmoji::Custom {
                id: id.into(),
                animated,
            })
        };
        assert_eq!(reads("🔥 "), unicode("🔥"));
        assert_eq!(reads(":sparkles:"), unicode("✨"));
        assert_eq!(reads("👍🏽x"), unicode("👍🏽"), "a toned emoji whole");
        assert_eq!(reads(" :blob:"), blob("1400000000000000001", true));
        assert_eq!(reads("<:cat:99>"), blob("99", false));
        assert_eq!(reads("<a:cat:99>"), blob("99", true));
        assert_eq!(reads("no emoji"), None);
    }

    #[test]
    fn an_emoji_picked_fills_its_slot_and_the_empty_ones() {
        let fire = TypingEmoji::Unicode("🔥".into());
        let mut window = Window::new(None);
        assert!(!window.changed());
        window.update(Event::Animation(TypingAnimation::Pulse), &[]);
        window.update(Event::Word(1), &[]);
        let style = window.style().expect("a style");
        assert_eq!(
            style.animation,
            TypingAnimation::None,
            "nothing moves without emojis"
        );
        assert_eq!(style.word(), "yapping");
        window.update(Event::Slot(1), &[]);
        window.update(Event::Picked("🔥".into()), &[]);
        assert_eq!(window.emojis, vec![fire.clone(); EMOJIS]);
        assert_eq!(
            window.style().map(|style| style.animation),
            Some(TypingAnimation::Pulse)
        );
        window.update(Event::Slot(2), &[]);
        window.update(Event::Picked("✨".into()), &[]);
        assert_eq!(
            window.emojis,
            [fire.clone(), fire, TypingEmoji::Unicode("✨".into())],
            "the others stay once full"
        );
        window.update(Event::Reset, &[]);
        assert_eq!(window.style(), None);
        assert!(!window.changed(), "as it opened");
    }

    #[test]
    fn surprise_me_draws_three_emojis_a_motion_and_a_word() {
        let mut window = Window::new(None);
        window.update(Event::Surprise, &[]);
        let style = window.style().expect("a style");
        assert_eq!(style.emojis.len(), EMOJIS);
        assert_ne!(style.animation, TypingAnimation::None);
        assert!((1..SUGGESTIONS.len()).contains(&usize::from(style.suggestion)));
        assert!(window.changed());
    }

    #[test]
    fn a_saved_style_opens_unchanged_and_asks_for_its_custom_emojis() {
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
        let window = Window::new(Some(saved.clone()));
        assert_eq!(
            pictures(None, Some(&window)),
            [("1400000000000000001", true), ("7", false)].map(|(id, animated)| {
                backcord_core::discord::custom_emoji_picture(id, animated).expect("an address")
            }),
            "the animated one's moving picture"
        );
        assert_eq!(window.style(), Some(saved));
        assert!(!window.changed());
    }
}
