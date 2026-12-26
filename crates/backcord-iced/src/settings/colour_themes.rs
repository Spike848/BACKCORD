//! Themes' Color themes: a grid of small gradient tiles, the blends
//! BACKCORD comes with, after one that opens "Customize your theme". That
//! panel comes in at the window's right in Settings' place, so the whole
//! window shows the blend as it's made: dark or light, up to five colours
//! picked on a pad, how strong and which way they run. Apply keeps it;
//! Back, Escape and closing Settings show what was there before. What a
//! blend does to the window is `colour_theme.rs`; see "Color themes" in
//! docs/themes.md.

use std::time::Instant;

use backcord_core::theme::{
    Colour,
    blend::{self, Blend, READY},
    hex, parse,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Background, Border, Element, Length,
    widget::{Space, button, column, container, opaque, row, stack, text, tooltip},
};

use super::{Page, Settings, appearance::Event as ThemeEvent};
use crate::{
    app::Message,
    controls::{Kind, action, bar, lights, placed, slider},
    ctx::{Cx, Pref, Request},
    fonts::{BOLD, MEDIUM},
    form,
    pictures::Icon,
    widgets::{
        ColourPad, Hsv, ghost, hsv_rgb, motion,
        press::{Role, press},
        rgb_hsv, scroll_view,
    },
};

/// A blend's tile, how far the tick on the one shown reaches past its
/// corner, and how far apart the tiles are besides that.
const TILE: f32 = 48.0;
const OVER: f32 = 4.0;
const GAP: f32 = 4.0;
const TICK: f32 = 20.0;
/// A colour of the blend being made.
const SWATCH: f32 = 36.0;
/// The panel down the window's right edge, and what's in it from its sides.
const PANEL: f32 = 304.0;
const SIDE: f32 = 16.0;
const HEX: &str = "colour-theme-hex";

#[derive(Clone, Debug)]
pub enum Event {
    /// A tile clicked: this one of [`READY`], shown and kept.
    Ready(usize),
    /// The section's Reset: no color theme.
    Clear,
    /// Customize your theme opened.
    Open,
    Dark(bool),
    /// The colour the pad changes.
    Pick(usize),
    Hsv(Hsv),
    Hex(String),
    Add,
    Remove,
    Amount(u32),
    Angle(u32),
    Surprise,
    /// The blend as the panel opened with it.
    Reset,
    /// Leaves the panel, with the look from before it.
    Back,
    Apply,
}

fn message(event: Event) -> Message {
    Message::Settings(super::Event::Theme(ThemeEvent::Blend(event)))
}

/// The blend being made in Customize your theme.
pub struct Draft {
    blend: Blend,
    /// The color theme from before the panel opened, if one was on.
    before: Option<Blend>,
    /// The blend it opened with, for Reset.
    start: Blend,
    /// The colour the pad changes, the pad, and its code as typed.
    picked: usize,
    pad: Hsv,
    code: String,
    since: Instant,
}

impl Draft {
    /// Starts from the color theme on, else from the first blend as dark
    /// or light as the theme.
    fn new(before: Option<Blend>, dark: bool) -> Self {
        let start = before.clone().unwrap_or_else(|| {
            READY
                .iter()
                .find(|ready| ready.dark == dark)
                .unwrap_or(&READY[0])
                .blend()
        });
        let mut draft = Self {
            blend: start.clone(),
            before,
            start,
            picked: 0,
            pad: [0.0; 3],
            code: String::new(),
            since: Instant::now(),
        };
        draft.pick(0);
        draft
    }

    /// The pad on the colour `index`, or on the last one.
    fn pick(&mut self, index: usize) {
        self.picked = index.min(self.blend.colours.len().saturating_sub(1));
        if let Some(colour) = self.blend.colours.get(self.picked) {
            self.pad = rgb_hsv(colour.rgb_part());
            self.code = hex(*colour);
        }
    }

    fn colour(&mut self, colour: Colour) {
        if let Some(slot) = self.blend.colours.get_mut(self.picked) {
            *slot = colour;
        }
    }

    /// What `event` changes of the blend.
    fn change(&mut self, event: Event) {
        match event {
            Event::Ready(_) | Event::Clear | Event::Open | Event::Back | Event::Apply => {}
            Event::Dark(dark) => self.blend.dark = dark,
            Event::Pick(index) => self.pick(index),
            Event::Hsv(pad) => {
                self.pad = pad;
                let colour = Colour::rgb(hsv_rgb(pad));
                self.code = hex(colour);
                self.colour(colour);
            }
            Event::Hex(code) => {
                // With its # or without; a code that isn't one yet waits.
                let whole = format!("#{}", code.trim().trim_start_matches('#'));
                if let Some(colour) = parse(&whole) {
                    let colour = Colour::rgb(colour.rgb_part());
                    self.pad = rgb_hsv(colour.rgb_part());
                    self.colour(colour);
                }
                self.code = code;
            }
            Event::Add => {
                if self.blend.colours.len() < blend::MOST {
                    // The last one a way round the wheel, so it shows.
                    let last = self.blend.colours.last().map_or(0, |last| last.rgb_part());
                    let [hue, saturation, value] = rgb_hsv(last);
                    let next =
                        hsv_rgb([(hue + 40.0) % 360.0, saturation.max(0.25), value.max(0.25)]);
                    self.blend.colours.push(Colour::rgb(next));
                    self.pick(blend::MOST);
                }
            }
            Event::Remove => {
                if self.blend.colours.len() > 1 {
                    self.blend.colours.remove(self.picked);
                    self.pick(self.picked);
                }
            }
            Event::Amount(amount) => self.blend.amount = amount.min(100) as u8,
            Event::Angle(angle) => self.blend.angle = angle.min(359) as u16,
            Event::Surprise => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |since| since.as_nanos() as u64);
                self.blend = blend::surprise(seed, self.blend.dark);
                self.pick(0);
            }
            Event::Reset => {
                self.blend = self.start.clone();
                self.pick(0);
            }
        }
    }
}

impl Settings {
    /// Whether Customize your theme is open: the window shows then, in
    /// Settings' place, and what moves in it moves.
    pub fn customizing(&self) -> bool {
        self.blend.is_some()
    }

    pub(super) fn blend_event(&mut self, event: Event, cx: &mut Cx<'_>) {
        // What a drag sends as it moves; the rest shows in full at once.
        let shown = match event {
            Event::Hsv(_) | Event::Amount(_) | Event::Angle(_) => Pref::ThemeMoves,
            _ => Pref::Theme,
        };
        match event {
            Event::Ready(index) => {
                let Some(ready) = READY.get(index) else {
                    return;
                };
                let blend = ready.blend();
                cx.keep("colour_theme", &blend);
                cx.layout.prefs.colour_theme = Some(blend);
            }
            Event::Clear => {
                crate::colour_theme::clear(&mut cx.layout.prefs, cx.client.root());
            }
            Event::Open => {
                let draft = Draft::new(cx.layout.prefs.colour_theme.clone(), cx.theme.dark);
                cx.layout.prefs.colour_theme = Some(draft.blend.clone());
                self.open = None;
                self.quick = None;
                self.blend = Some(draft);
            }
            Event::Back => return self.leave_blend(cx),
            Event::Apply => {
                let Some(draft) = self.blend.take() else {
                    return;
                };
                cx.keep("colour_theme", &draft.blend);
                cx.layout.prefs.colour_theme = Some(draft.blend);
            }
            event => {
                let Some(draft) = &mut self.blend else {
                    return;
                };
                draft.change(event);
                if cx.layout.prefs.colour_theme.as_ref() == Some(&draft.blend) {
                    return;
                }
                cx.layout.prefs.colour_theme = Some(draft.blend.clone());
            }
        }
        cx.request(Request::Changed(shown));
    }

    /// Closes Customize your theme, if it's open: the window looks as it
    /// did before it, unless a theme chosen meanwhile took the color
    /// theme off.
    pub(super) fn leave_blend(&mut self, cx: &mut Cx<'_>) {
        let Some(draft) = self.blend.take() else {
            return;
        };
        if cx.layout.prefs.colour_theme.is_some() {
            cx.layout.prefs.colour_theme = draft.before;
            cx.request(Request::Changed(Pref::Theme));
        }
    }
}

impl<'a> Page<'a> {
    /// The tiles: Customize your theme's, then each blend's, as many
    /// across as fit.
    pub(super) fn blend_tiles(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let on = self.cx.layout.prefs.colour_theme.as_ref();
        let known = on.and_then(|blend| READY.iter().position(|ready| ready.is(blend)));
        let own = self.blend_tile(
            tr("Customize your theme"),
            theme.raised.into(),
            Some(Icon::Palette),
            on.is_some() && known.is_none(),
            Event::Open,
        );
        let tiles = std::iter::once(own).chain(READY.iter().enumerate().map(|(at, ready)| {
            self.blend_tile(
                tr(ready.name),
                crate::colour_theme::swatch(
                    ready.colours.iter().copied().map(Colour::rgb),
                    ready.angle,
                ),
                None,
                known == Some(at),
                Event::Ready(at),
            )
        }));
        iced::widget::row(tiles)
            .spacing(GAP)
            .wrap()
            .vertical_spacing(GAP)
            .into()
    }

    /// A tile of `ground` named by its tip: `icon` on it, a tick and the
    /// accent's ring on the one shown.
    fn blend_tile(
        self,
        name: &'a str,
        ground: Background,
        icon: Option<Icon>,
        current: bool,
        event: Event,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let (accent, lit_edge, edge) = (theme.accent, theme.text, theme.line);
        let tick: Element<'a, Message> = if current {
            container(look.glyph(Icon::Check, 14, theme.on_accent))
                .center(TICK)
                .style(move |_| crate::style::rounded(accent, TICK / 2.0))
                .into()
        } else {
            Space::new().into()
        };
        let drawn: Element<'a, Message> = match icon {
            Some(icon) => look.glyph(icon, 24, theme.text).into(),
            None => Space::new().into(),
        };
        let tile = crate::widgets::press::press(
            name,
            crate::widgets::press::Role::Option { chosen: current },
            theme.text,
            Some(message(event.clone())),
        )
        .round(8.0, -1.0)
        .wrap(
            button(container(drawn).center(Length::Fill))
                .padding(0)
                .width(TILE)
                .height(TILE)
                .on_press(message(event))
                .style(move |_, status| button::Style {
                    background: Some(ground),
                    border: Border {
                        color: if current {
                            accent
                        } else if lights(status) {
                            lit_edge
                        } else {
                            edge
                        },
                        width: if current { 3.0 } else { 1.0 },
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
        // The tick over its top right corner, so the blend shows whole; always
        // a stack, so a tile chosen keeps its button's state.
        let tile = stack![
            container(tile).padding(iced::Padding::ZERO.top(OVER).right(OVER)),
            placed(tick, TILE + OVER - TICK, 0.0),
        ];
        tooltip(
            tile,
            crate::controls::tip(theme, name),
            tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }

    /// Customize your theme, at the window's right, while it's open: a
    /// click beside it does nothing, so the window is only looked at.
    pub(super) fn blend_panel(self) -> Option<Element<'a, Message>> {
        let draft = self.s.blend.as_ref()?;
        let look = self.cx.look;
        let theme = look.theme;
        let blend = &draft.blend;
        let count = blend.colours.len();
        let swatches =
            blend
                .colours
                .iter()
                .enumerate()
                .map(|(at, colour)| -> Element<'a, Message> {
                    let (ground, picked) = (crate::themes::color(*colour), at == draft.picked);
                    let edge = if picked { theme.accent } else { theme.outline };
                    crate::widgets::press::press(
                        format!("#{:06x}", colour.argb() & 0xff_ffff),
                        crate::widgets::press::Role::Option { chosen: picked },
                        theme.text,
                        Some(message(Event::Pick(at))),
                    )
                    .round(10.0, -1.0)
                    .wrap(
                        button(Space::new())
                            .padding(0)
                            .width(SWATCH)
                            .height(SWATCH)
                            .on_press(message(Event::Pick(at)))
                            .style(move |_, _| button::Style {
                                background: Some(ground.into()),
                                border: Border {
                                    color: edge,
                                    width: if picked { 3.0 } else { 1.0 },
                                    radius: 10.0.into(),
                                },
                                ..Default::default()
                            }),
                    )
                });
        let title = |label: &'a str| -> Element<'a, Message> {
            text(label)
                .size(14)
                .font(MEDIUM)
                .color(theme.secondary)
                .into()
        };
        let wide = |label: &'a str, icon: Icon, event: Option<Event>| -> Element<'a, Message> {
            let ink = if event.is_some() {
                theme.text
            } else {
                theme.faint
            };
            action(theme, label, Kind::Plain, event.map(message))
                .wide(40.0)
                .icon(look.icon(icon, 18, crate::theme::rgb(ink)))
                .into()
        };
        let made = column![
            column![
                title(tr("Appearance")),
                self.mode_choice(blend.dark),
            ]
            .spacing(8),
            column![
                title(tr("Colors")),
                ColourPad::new(draft.pad, |pad| message(Event::Hsv(pad)))
                    .ring(theme.accent),
                row![
                    row(swatches).spacing(8),
                    Space::new().width(Length::Fill),
                    look.icon_button(
                        Icon::Trash,
                        tr("Remove"),
                        (count > 1).then_some(message(Event::Remove)),
                    )
                    .size(32.0, 18),
                ]
                .align_y(Alignment::Center),
                form::field(theme, HEX, "#rrggbb", &draft.code)
                    .size(14)
                    .padding([12, 12])
                    .on_input(|code| message(Event::Hex(code))),
                wide(
                    tr("Add Color"),
                    Icon::Plus,
                    (count < blend::MOST).then_some(Event::Add),
                ),
            ]
            .spacing(10),
            column![
                title(tr("Controls")),
                slider(tr("Color Intensity"), blend.amount.into(), 100, |amount| {
                    message(Event::Amount(amount))
                })
                .typed(|amount| message(Event::Amount(amount)))
                .view(theme),
                slider(tr("Angle"), blend.angle.into(), 359, |angle| {
                    message(Event::Angle(angle))
                })
                .mark(false)
                .typed(|angle| message(Event::Angle(angle)))
                .unit("°")
                .view(theme),
            ]
            .spacing(12),
            column![
                wide(tr("Surprise Me!"), Icon::Dice, Some(Event::Surprise)),
                wide(
                    tr("Reset"),
                    Icon::Refresh,
                    (*blend != draft.start).then_some(Event::Reset),
                ),
            ]
            .spacing(8),
            form::note(
                theme,
                tr(
                    "The window shows it as you make it. It stays on this computer: Discord isn't told."
                ),
            ),
        ]
        .spacing(24);
        let head = row![
            container(
                crate::elide::elide(tr("Customize your theme"))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
            )
            .width(Length::Fill),
            look.icon_button(Icon::X, tr("Close"), message(Event::Back))
                .size(32.0, 18)
                .below(),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding(iced::Padding::from([12.0, SIDE]).bottom(0.0));
        let foot = row![
            action(theme, tr("Back"), Kind::Plain, Some(message(Event::Back))).wide(40.0),
            action(
                theme,
                tr("Apply"),
                Kind::Primary,
                Some(message(Event::Apply))
            )
            .wide(40.0),
        ]
        .spacing(8)
        .padding([12.0, SIDE]);
        let (ground, edge) = (theme.menu, theme.edge);
        let page = scroll_view(container(made).padding(iced::Padding {
            left: SIDE,
            right: SIDE,
            bottom: SIDE,
            ..iced::Padding::ZERO
        }))
        .height(Length::Fill);
        let panel = container(row![
            bar(edge, 1, Length::Fill),
            column![
                head,
                column![page, bar(edge, Length::Fill, 1), foot].height(Length::Fill)
            ]
            .spacing(16)
            .width(Length::Fill),
        ])
        .width(PANEL)
        .height(Length::Fill)
        .style(move |_| container::Style {
            shadow: crate::style::raised_shadow(),
            ..crate::style::fill(ground)
        });
        let panel = motion::arrive(opaque(panel), draft.since, None, PANEL);
        // Closed, it slides back out over Settings, already there.
        let panel = ghost::leaves(panel, "colour-theme", 0, 0, ghost::Leave::Slide(PANEL));
        Some(opaque(
            container(panel)
                .align_right(Length::Fill)
                .height(Length::Fill),
        ))
    }

    /// Dark or light: a moon and a sun, named by their tips, the chosen
    /// one's ground sliding under them; the arrows choose too.
    fn mode_choice(self, dark: bool) -> Element<'a, Message> {
        const FACE: f32 = 34.0;
        let look = self.cx.look;
        let theme = look.theme;
        let chosen = usize::from(!dark);
        let modes = [
            (Icon::Moon, tr("Dark theme")),
            (Icon::Sun, tr("Light theme")),
        ];
        let face = |(at, (icon, label)): (usize, (Icon, &'a str))| -> Element<'a, Message> {
            let (current, hover) = (at == chosen, theme.hover);
            let ink = if current { theme.text } else { theme.secondary };
            let face = button(container(look.glyph(icon, 20, ink)).center(Length::Fill))
                .padding(0)
                .width(Length::Fill)
                .height(FACE)
                .on_press(message(Event::Dark(at == 0)))
                .style(move |_, status| button::Style {
                    background: (lights(status) && !current).then(|| hover.into()),
                    border: Border::default().rounded(6),
                    ..Default::default()
                });
            tooltip(
                face,
                crate::controls::tip(theme, label),
                tooltip::Position::Top,
            )
            .gap(6)
            .into()
        };
        let faces = motion::thumb(
            row(modes.into_iter().enumerate().map(face))
                .spacing(3)
                .padding(3),
            move |size| {
                let width = ((size.width - 9.0) / 2.0).max(0.0);
                iced::Rectangle {
                    x: 3.0 + (width + 3.0) * chosen as f32,
                    y: 3.0,
                    width,
                    height: FACE,
                }
            },
            chosen,
            theme.active,
            6.0,
            motion::key("colour-theme-mode"),
        );
        let (ground, edge) = (theme.sunken, theme.edge);
        let face = container(faces)
            .width(Length::Fill)
            .style(move |_| crate::style::outlined(ground, edge, 8.0));
        let role = Role::Choice {
            at: chosen + 1,
            of: 2,
        };
        press(modes[chosen].1, role, theme.text, None)
            .choices(
                (!dark).then(|| message(Event::Dark(true))),
                dark.then(|| message(Event::Dark(false))),
            )
            .round(8.0, 1.0)
            .wrap(face)
    }

    /// Settings' `card` with Customize your theme over the window in its
    /// place while that's open: always a stack, and the card only not
    /// drawn, so its page stays where it was scrolled.
    pub(super) fn beside_blend(self, card: Element<'a, Message>) -> Element<'a, Message> {
        let panel = self.blend_panel();
        let card = crate::widgets::hide::Hide::new(card, panel.is_some());
        stack![card, panel.unwrap_or_else(|| Space::new().into())].into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_takes_five_colours_at_most_and_keeps_one() {
        let mut draft = Draft::new(None, true);
        assert!(draft.blend.dark, "as dark as the theme");
        for _ in 0..9 {
            draft.change(Event::Add);
        }
        assert_eq!(draft.blend.colours.len(), blend::MOST);
        assert_eq!(draft.picked, blend::MOST - 1, "the pad on the new one");
        for _ in 0..9 {
            draft.change(Event::Remove);
        }
        assert_eq!(draft.blend.colours.len(), 1);
        assert_eq!(draft.picked, 0);
        draft.change(Event::Reset);
        assert_eq!(draft.blend, draft.start);
    }

    #[test]
    fn a_code_changes_the_colour_once_it_is_one() {
        let mut draft = Draft::new(None, false);
        let first = draft.blend.colours[0];
        draft.change(Event::Hex("#12".into()));
        assert_eq!(draft.blend.colours[0], first, "not one yet");
        assert_eq!(draft.code, "#12");
        draft.change(Event::Hex("102030".into()));
        assert_eq!(draft.blend.colours[0], Colour::rgb(0x102030));
        draft.change(Event::Hsv([0.0, 1.0, 1.0]));
        assert_eq!(draft.blend.colours[0], Colour::rgb(0xff0000));
        assert_eq!(draft.code, "#ff0000");
        draft.change(Event::Amount(400));
        draft.change(Event::Angle(400));
        assert_eq!((draft.blend.amount, draft.blend.angle), (100, 359));
    }
}
