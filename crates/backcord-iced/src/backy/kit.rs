//! The look of Backy's pages: each tool a dashboard of panels on a darker
//! ground in a faint outline, a hero card with Backy's mark and its tags,
//! stat tiles with their label in small capitals, chips and badges, a
//! search box with its glass, and tabs. Every colour is the theme's: its
//! grounds, inks and accent (what's live, lit or chosen), its live and
//! danger colours for badges and warnings, so the pages follow a change of
//! theme, dark or light.

use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Color, Element, Length, Shadow, Vector,
    widget::{Space, button, column, container, mouse_area, row, text, text_input},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, lit_style},
    fonts::{BOLD, SEMIBOLD},
    look::Look,
    pictures::Icon,
    style::{blend, faded, outlined},
    theme::Theme,
};

/// The mark's side: Backy's own grid, so each of his pixels is one.
const MARK: u32 = 48;
/// Between a dashboard's parts, and inside its panels.
pub const GAP: f32 = 18.0;
pub const INSIDE: f32 = 14.0;

/// The theme's accent at `alpha`: what marks what's live, lit or chosen.
pub fn accent(theme: &Theme, alpha: f32) -> Color {
    faded(theme.accent, alpha)
}

/// A panel's ground: the sidebar's.
fn ground(theme: &Theme) -> Color {
    theme.sidebar
}

/// A panel: 20 px in, 14 px round, in a faint outline with a soft shadow.
pub fn panel<'a>(theme: &Theme, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let (ground, edge) = (ground(theme), theme.wash(0.08));
    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(move |_| outlined(ground, edge, 14.0).shadow(crate::style::raised_shadow()))
        .into()
}

/// A card inside a panel: a stat, a person, a match, an entry. 12 px round,
/// lighter than the panel by a wash.
pub fn card<'a>(theme: &Theme, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let (ground, edge) = (blend(ground(theme), theme.wash(0.03)), theme.wash(0.06));
    container(body)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_| outlined(ground, edge, 12.0))
        .into()
}

/// The page's mark: Backy, the capybara in his flames, on his 48-pixel grid
/// a pixel to a pixel, so whole, in the theme's accent on a tile of its
/// soft accent, so he shows on a dark theme and a light one alike.
pub fn mark<'a>(look: Look<'a>) -> Element<'a, Message> {
    let theme = look.theme;
    let (ground, edge) = (theme.accent_soft, faded(theme.accent, 0.35));
    container(look.glyph(Icon::BackyLarge, MARK, theme.accent))
        .center(MARK as f32 + 16.0)
        .style(move |_| outlined(ground, edge, 14.0))
        .into()
}

/// A tool's hero card: the mark, the title, a
/// subtitle in amber, what it does, and its tags under them.
pub fn hero<'a>(
    look: Look<'a>,
    title: &'a str,
    subtitle: &'a str,
    about: impl Into<String>,
    tags: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (top, edge) = (
        blend(ground(theme), accent(theme, 0.07)),
        accent(theme, 0.16),
    );
    let mut body = column![
        row![
            mark(look),
            column![
                text(title).size(22).font(BOLD).color(theme.text),
                text(subtitle.to_uppercase())
                    .size(11)
                    .font(BOLD)
                    .color(theme.accent),
            ]
            .spacing(4),
        ]
        .spacing(14)
        .align_y(Alignment::Center),
        text(about.into()).size(14).color(theme.secondary),
    ]
    .spacing(12);
    if !tags.is_empty() {
        body = body.push(row(tags).spacing(10).wrap());
    }
    container(body)
        .padding(20)
        .width(Length::Fill)
        .style(move |_| outlined(top, edge, 14.0).shadow(crate::style::raised_shadow()))
        .into()
}

/// A chip in small capitals: the hero's tags, a section's count, a
/// session's time. `accent` paints it in the theme's accent, as the
/// hero's.
pub fn chip<'a>(theme: &Theme, words: impl AsRef<str>, accent: bool) -> Element<'a, Message> {
    let (ink, ground, edge) = if accent {
        (
            theme.accent,
            faded(theme.accent, 0.08),
            faded(theme.accent, 0.22),
        )
    } else {
        (theme.muted, theme.wash(0.035), theme.wash(0.08))
    };
    container(
        text(words.as_ref().to_uppercase())
            .size(11)
            .font(BOLD)
            .color(ink)
            .wrapping(text::Wrapping::None),
    )
    .padding([6, 10])
    .style(move |_| outlined(ground, edge, 8.0))
    .into()
}

/// A hero's metric, as Mutual Scanner's: its icon, its name in small
/// capitals and its value.
pub fn metric_tag<'a>(
    look: Look<'a>,
    icon: Icon,
    name: &str,
    value: String,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (ground, edge) = (theme.wash(0.07), theme.wash(0.14));
    container(
        row![
            look.glyph(icon, 14, theme.secondary).boxed(14.0),
            text(name.to_uppercase())
                .size(11)
                .font(BOLD)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
            text(value)
                .size(13)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([7, 11])
    .style(move |_| outlined(ground, edge, 8.0))
    .into()
}

/// An info notice: its icon and what to know, on the accent's
/// soft ground.
pub fn notice<'a>(look: Look<'a>, words: impl Into<String>) -> Element<'a, Message> {
    let theme = look.theme;
    let (ground, edge) = (faded(theme.accent, 0.1), faded(theme.accent, 0.3));
    container(
        row![
            look.glyph(Icon::CircleInfoFilled, 16, theme.accent)
                .boxed(16.0),
            text(words.into())
                .size(13)
                .color(theme.text)
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(move |_| outlined(ground, edge, 8.0))
    .into()
}

/// A warning notice: the
/// warning's icon, its title in bold and its paragraphs, on the theme's
/// danger colour.
pub fn warning<'a>(
    look: Look<'a>,
    title: &'a str,
    paragraphs: Vec<&'a str>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (ground, edge) = (faded(theme.danger, 0.08), faded(theme.danger, 0.3));
    let mut words = column![text(title).size(14).font(BOLD).color(theme.text)]
        .spacing(8)
        .width(Length::Fill);
    for paragraph in paragraphs {
        words = words.push(text(paragraph).size(13).color(theme.secondary));
    }
    container(
        row![
            look.glyph(Icon::TriangleAlert, 16, theme.danger_text)
                .boxed(16.0),
            words,
        ]
        .spacing(10)
        .align_y(Alignment::Start),
    )
    .padding([12, 14])
    .width(Length::Fill)
    .style(move |_| outlined(ground, edge, 8.0))
    .into()
}

/// What a badge says by its colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Quiet,
    Warn,
    Success,
    Danger,
}

/// A badge, as Mutual Scanner's: "2 mutual", "Bot", "Already your friend".
pub fn badge<'a>(theme: &Theme, words: impl Into<String>, tone: Tone) -> Element<'a, Message> {
    let (ink, ground, edge) = match tone {
        Tone::Plain => (theme.text, theme.wash(0.06), theme.wash(0.1)),
        Tone::Quiet => (theme.muted, theme.wash(0.05), theme.wash(0.08)),
        Tone::Warn => (
            theme.text,
            faded(theme.danger, 0.1),
            faded(theme.danger, 0.22),
        ),
        Tone::Success => (
            theme.text,
            faded(crate::style::good(theme), 0.16),
            faded(crate::style::good(theme), 0.3),
        ),
        Tone::Danger => (
            theme.danger_text,
            faded(theme.danger, 0.14),
            faded(theme.danger, 0.24),
        ),
    };
    container(
        text(words.into())
            .size(13)
            .font(SEMIBOLD)
            .color(ink)
            .wrapping(text::Wrapping::None),
    )
    .padding([5, 11])
    .style(move |_| outlined(ground, edge, 8.0))
    .into()
}

/// A section's head: its title and what it's for, and what sits at its
/// end (a chip, a button).
pub fn head<'a>(
    theme: &Theme,
    title: &'a str,
    copy: impl Into<String>,
    end: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let words = column![
        text(title).size(17).font(BOLD).color(theme.text),
        text(copy.into()).size(13).color(theme.muted),
    ]
    .spacing(4)
    .width(Length::Fill);
    let mut head = row![words].spacing(14).align_y(Alignment::Start);
    if let Some(end) = end {
        head = head.push(end);
    }
    head.into()
}

/// A field's or a stat's label: 11 px bold capitals, muted.
pub fn label<'a>(theme: &Theme, words: &str) -> Element<'a, Message> {
    text(words.to_uppercase())
        .size(11)
        .font(BOLD)
        .color(theme.muted)
        .into()
}

/// A stat tile: its label, its value, and a hint under them.
pub fn tile<'a>(
    theme: &Theme,
    name: &str,
    value: impl Into<String>,
    hint: impl Into<String>,
) -> Element<'a, Message> {
    card(
        theme,
        column![
            label(theme, name),
            text(value.into()).size(22).font(BOLD).color(theme.text),
            text(hint.into()).size(12).color(theme.muted),
        ]
        .spacing(6),
    )
}

/// A gauge: its share in large figures over a bar in
/// its `accent`, its name and what it measures.
pub fn gauge<'a>(
    theme: &Theme,
    name: &str,
    share: f32,
    about: impl Into<String>,
    accent: Color,
) -> Element<'a, Message> {
    let percent = (share.clamp(0.0, 1.0) * 100.0).round() as u32;
    card(
        theme,
        column![
            row![
                text(format!("{percent}%"))
                    .size(22)
                    .font(BOLD)
                    .color(theme.text),
                column![
                    label(theme, name),
                    text(about.into()).size(12).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
            meter(share, accent, theme.wash(0.08), 6.0),
        ]
        .spacing(10),
    )
}

/// A bar filled `share` of the way in `fill`, on its `track`.
pub fn meter<'a>(share: f32, fill: Color, track: Color, tall: f32) -> Element<'a, Message> {
    let filled = (share.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let bar: Element<'a, Message> = if filled == 0 {
        Space::new().width(Length::Fill).height(tall).into()
    } else {
        row![
            container(Space::new().height(tall))
                .width(Length::FillPortion(filled))
                .style(move |_| crate::style::rounded(fill, tall / 2.0)),
            // Never a portion of 0, which would take the whole row.
            Space::new().width(Length::FillPortion((1000 - filled).max(1))),
        ]
        .into()
    };
    container(bar)
        .width(Length::Fill)
        .style(move |_| crate::style::rounded(track, tall / 2.0))
        .into()
}

/// A cadence strip: its icons (the middle one lit), its title and
/// what it shows, a badge, and a track filled `share` of the way between
/// two labels, with a thumb where the fill ends.
pub fn cadence<'a>(
    look: Look<'a>,
    title: &'a str,
    about: impl Into<String>,
    tag: &'static str,
    share: f32,
    ends: (String, String),
) -> Element<'a, Message> {
    let theme = look.theme;
    let icon = |icon: Icon, lit: bool| -> Element<'a, Message> {
        let (ink, ground, edge) = if lit {
            (theme.text, accent(theme, 0.14), accent(theme, 0.26))
        } else {
            (theme.muted, theme.wash(0.03), theme.wash(0.08))
        };
        container(look.glyph(icon, 16, ink).boxed(16.0))
            .center(40)
            .style(move |_| outlined(ground, edge, 10.0))
            .into()
    };
    let filled = (share.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let (fill, track) = (theme.accent, theme.wash(0.12));
    let thumb = container(Space::new())
        .width(16)
        .height(16)
        .style(move |_| {
            crate::style::rounded(fill, 8.0).shadow(Shadow {
                color: Color { a: 0.45, ..fill },
                offset: Vector::ZERO,
                blur_radius: 18.0,
            })
        });
    let lane = row![
        container(
            container(Space::new().height(6))
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(fill, 3.0))
        )
        .width(Length::FillPortion(filled.max(1)))
        .align_y(Alignment::Center),
        thumb,
        container(
            container(Space::new().height(6))
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(track, 3.0))
        )
        .width(Length::FillPortion((1000 - filled).max(1)))
        .align_y(Alignment::Center),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let end = |words: String| text(words).size(13).font(SEMIBOLD).color(theme.text);
    panel(
        theme,
        column![
            row![
                row![
                    icon(Icon::Clock, false),
                    icon(Icon::Mic, true),
                    icon(Icon::Users, false),
                ]
                .spacing(10),
                column![
                    text(title).size(16).font(BOLD).color(theme.text),
                    text(about.into()).size(13).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                chip(theme, tr(tag), true),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
            row![end(ends.0), lane, end(ends.1)]
                .spacing(14)
                .align_y(Alignment::Center),
        ]
        .spacing(16),
    )
}

/// Bars standing per day: each day's value
/// over its bar and its name under it, the tallest full.
pub fn strip<'a>(theme: &Theme, days: &[(String, u64, String)]) -> Element<'a, Message> {
    const TALL: f32 = 96.0;
    let most = days.iter().map(|day| day.1).max().unwrap_or(0).max(1);
    let (fill, track) = (theme.accent, theme.wash(0.03));
    row(days.iter().map(|(value, amount, name)| {
        let tall = (TALL * *amount as f32 / most as f32).max(8.0);
        column![
            text(value.clone())
                .size(12)
                .font(SEMIBOLD)
                .color(theme.text),
            container(
                container(Space::new().width(20).height(tall))
                    .style(move |_| crate::style::rounded(fill, 8.0)),
            )
            .center_x(Length::Fill)
            .height(TALL + 16.0)
            .padding([8, 0])
            .align_y(Alignment::End)
            .style(move |_| crate::style::rounded(track, 10.0)),
            text(name.clone())
                .size(12)
                .font(SEMIBOLD)
                .color(theme.muted),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .width(Length::Fill)
        .into()
    }))
    .spacing(10)
    .into()
}

/// `items` in rows of `columns`, each as wide as the others.
pub fn grid<'a>(items: Vec<Element<'a, Message>>, columns: usize) -> Element<'a, Message> {
    let columns = columns.max(1);
    let mut rows = column![].spacing(INSIDE);
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let mut line = row![].spacing(INSIDE);
        for _ in 0..columns {
            line = line.push(match items.next() {
                Some(item) => container(item).width(Length::FillPortion(1)),
                None => container(Space::new()).width(Length::FillPortion(1)),
            });
        }
        rows = rows.push(line);
    }
    rows.into()
}

/// A search box: the glass, then a field with no face of
/// its own, in a faint outline.
pub fn search<'a>(
    look: Look<'a>,
    id: &'static str,
    placeholder: &'a str,
    value: &'a str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let theme = look.theme;
    let field = text_input(placeholder, value)
        .id(id)
        .size(14)
        .padding([11, 0])
        .on_input(on_input)
        .style(controls::field_style(theme, Color::TRANSPARENT, true));
    let (ground, edge) = (blend(ground(theme), theme.wash(0.025)), theme.wash(0.08));
    container(
        row![look.glyph(Icon::Search, 16, theme.muted).boxed(16.0), field]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .padding([0, 12])
    .width(Length::Fill)
    .style(move |_| outlined(ground, edge, 10.0))
    .into()
}

/// A field in a panel: its label in small capitals over it.
pub fn field<'a>(
    theme: &Theme,
    name: &str,
    input: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![label(theme, name), input.into()]
        .spacing(8)
        .width(Length::Fill)
        .into()
}

/// Tabs, as the Inbox's: each name over a line the accent fills under the
/// one chosen.
pub fn tabs<'a>(
    theme: &Theme,
    names: Vec<String>,
    chosen: usize,
    on_choose: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    let accent = theme.accent;
    let wash = theme.wash(0.06);
    let line = theme.line;
    let tabs = row(names.into_iter().enumerate().map(|(index, name)| {
        let lit = index == chosen;
        let words = text(name.clone())
            .size(14)
            .font(BOLD)
            .color(if lit { theme.text } else { theme.secondary })
            .wrapping(text::Wrapping::None);
        let under = container(Space::new().width(Length::Fill).height(2))
            .style(move |_| crate::style::fill(if lit { accent } else { Color::TRANSPARENT }));
        button(column![container(words).padding([8, 12]), under].width(Length::Shrink))
            .padding(0)
            .on_press(on_choose(index))
            .style(lit_style(None, wash, 4.0))
            .by_keys_as(
                name,
                crate::widgets::press::Role::Option { chosen: lit },
                theme.text,
                true,
            )
    }))
    .spacing(4)
    .wrap();
    column![tabs, controls::bar(line, Length::Fill, 1)].into()
}

/// The run button: the theme's accent, bold, its hover shade under the
/// pointer.
pub fn run<'a>(theme: &Theme, label: &'a str, message: Option<Message>) -> Element<'a, Message> {
    let enabled = message.is_some();
    let (ink, ground, lit_ground) = (theme.on_accent, theme.accent, theme.accent_hover);
    let face = button(
        text(label)
            .size(14)
            .font(BOLD)
            .color(faded(ink, if enabled { 1.0 } else { 0.5 })),
    )
    .padding([8, 16])
    .style(move |_, status| {
        let lit = controls::lights(status) && enabled;
        let ground = if lit { lit_ground } else { ground };
        button::Style {
            background: Some(faded(ground, if enabled { 1.0 } else { 0.5 }).into()),
            border: crate::style::edge(Color::TRANSPARENT, 8.0),
            ..button::Style::default()
        }
    });
    match message {
        Some(message) => face.on_press(message).by_keys(label, theme.text),
        None => face.into(),
    }
}

/// What a list says while it has nothing to show and its tool is off: what's
/// kept is read only once it's on, so there may be some.
pub fn off<'a>(look: Look<'a>, icon: Icon) -> Element<'a, Message> {
    empty(
        look,
        icon,
        tr("Turn it on to use this."),
        tr("Turn it on to start keeping them: what's already kept stays."),
    )
}

/// What a list says while it has nothing: its icon in the theme's accent,
/// a title and what to do.
pub fn empty<'a>(
    look: Look<'a>,
    icon: Icon,
    title: impl Into<String>,
    about: impl Into<String>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (ground, edge) = (theme.wash(0.015), theme.wash(0.1));
    container(
        column![
            look.glyph(icon, 28, theme.accent).boxed(32.0),
            text(title.into()).size(15).font(BOLD).color(theme.text),
            text(about.into())
                .size(13)
                .color(theme.muted)
                .align_x(Alignment::Center),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .width(Length::Fill),
    )
    .padding(24)
    .width(Length::Fill)
    .style(move |_| outlined(ground, edge, 10.0))
    .into()
}

/// A row that answers a click, lit under the pointer: a person to pick, a
/// server to choose.
pub fn pressable<'a>(
    theme: &Theme,
    named: &str,
    body: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    button(body)
        .padding([6, 8])
        .width(Length::Fill)
        .on_press(message)
        .style(lit_style(None, theme.wash(0.06), 8.0))
        .by_keys(named, theme.text)
}

/// `body` that answers a click with the hand, keeping its own look.
pub fn clickable<'a>(
    theme: &Theme,
    named: &str,
    body: impl Into<Element<'a, Message>>,
    message: Message,
) -> Element<'a, Message> {
    mouse_area(body)
        .on_press(message)
        .interaction(iced::mouse::Interaction::Pointer)
        .by_keys(named, theme.text)
}
