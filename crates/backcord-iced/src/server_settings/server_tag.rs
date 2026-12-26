//! Server Tag: Enable Server Tag, the tag's name, badge and colours, as
//! Discord's client shows them, and beside them the tag in a chat and on
//! this account, which can adopt it. Each edits the core's draft, which the
//! bar saves. The badges are BACKCORD's own drawings
//! ([`backcord_iced_kit::tag_badges`]), in the draft's colours.

use backcord_core::application::{
    ServerSettings, SettingsChoice, SettingsText, SettingsToggle, TAG_PALETTES, TagPage,
};
use backcord_iced_kit::{
    i18n::{t, tr},
    popover::{Popover, Side, Width},
    tag_badges,
};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, button, column, container, row, stack, text, tooltip},
};

use super::{Drop, Event, Screen, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, lights},
    ctx::Cx,
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    looks::Chip,
    pictures::{Face, Icon},
    style::{edge, faded, outlined, rounded},
    widgets::{ColourPad, Hsv, Pic, hsv_rgb, rgb_hsv},
};

/// The settings' column at its widest, the room to the previews beside it,
/// and their width.
const FIELDS: f32 = 352.0;
const BETWEEN: f32 = 40.0;
const PREVIEW: f32 = 288.0;
/// A badge's or a colour's tile, the badge in it, and the room between
/// tiles, five to a row.
const TILE: f32 = 64.0;
const BADGE: f32 = 32.0;
const TILE_GAP: f32 = 8.0;
/// How strong a locked badge, the previews' other messages, and the
/// settings while the tag is off are.
const LOCKED: f32 = 0.2;
const OTHERS: f32 = 0.2;
const OFF: f32 = 0.3;
/// A colour pad's width in the custom colours' card.
const PAD: f32 = 150.0;
/// Discord's words on server tags.
const HELP: &str = "https://support.discord.com/hc/articles/31444248479639";

/// What the page keeps while the settings are open.
#[derive(Default)]
pub(super) struct Local {
    /// The locked badges are shown.
    locked: bool,
    /// The custom colours' pads, primary then accent, and their codes as
    /// they're written.
    pads: [Hsv; 2],
    codes: [String; 2],
}

/// What's done on the page that its draft doesn't hold.
#[derive(Clone, Debug)]
pub enum TagEvent {
    /// Shows or hides the locked badges.
    Locked(bool),
    /// Opens the custom colours at the badge's, or closes them.
    Own,
    /// A pad's colour, by its place, or its code.
    Pad(usize, Hsv),
    Code(usize, String),
}

impl Screen {
    pub(super) fn tag_event(&mut self, event: TagEvent, cx: &mut Cx<'_>) -> Task<Message> {
        let chosen = match event {
            TagEvent::Locked(shown) => {
                self.tag.locked = shown;
                false
            }
            TagEvent::Own => {
                self.open = (self.open != Some(Drop::TagColors)).then_some(Drop::TagColors);
                if let Some(super::SettingsPage::ServerTag(page)) = cx
                    .state()
                    .server_settings
                    .as_ref()
                    .and_then(|core| core.page.as_ref())
                {
                    let (primary, accent) = colours(page);
                    self.tag.pads = [primary, accent].map(rgb_hsv);
                    self.tag.codes = [primary, accent].map(|rgb| format!("#{rgb:06x}"));
                }
                false
            }
            TagEvent::Pad(index, hsv) => {
                self.tag.pads[index] = hsv;
                self.tag.codes[index] = format!("#{:06x}", hsv_rgb(hsv));
                true
            }
            TagEvent::Code(index, code) => {
                let colour = parse(&code);
                self.tag.codes[index] = code;
                if let Some(rgb) = colour {
                    self.tag.pads[index] = rgb_hsv(rgb);
                }
                colour.is_some()
            }
        };
        if chosen {
            let [primary, accent] = self.tag.pads.map(hsv_rgb);
            cx.dispatch(super::Action::ChooseServerSetting(
                SettingsChoice::TagCustomColors(primary, accent),
            ));
        }
        Task::none()
    }
}

impl<'a> View<'a> {
    /// Server Tag: what it is, its switch, its name, its badge from those
    /// the server may use, and its colours; and the previews beside them,
    /// or under them where there's no room.
    pub(super) fn server_tag_page(
        self,
        core: &'a ServerSettings,
        page: &'a TagPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let card = theme.sidebar;
        let mut top = column![form::note(
            theme,
            tr(
                "Create a tag that your server members can display next to their name! Anyone outside your server can view your Server Profile through the Server Tag, and if applications are enabled, they can apply to join.",
            ),
        )]
        .spacing(16);
        if page.original.private {
            top = top.push(self.tag_notice(
                tr(
                    "Your Server Profile is private. Users will not be able to see it from a Server Tag.",
                ),
                tr("Edit Setting"),
                message(Event::Section(super::SettingsSection::Profile)),
            ));
        }
        top = top.push(
            container(
                form::switch(
                    tr("Enable Server Tag"),
                    page.enabled,
                    ready.then(|| message(Event::Toggle(SettingsToggle::ServerTag))),
                )
                .view(self.cx.look),
            )
            .padding([12, 16])
            .width(Length::Fill)
            .style(move |_| rounded(card, 8)),
        );
        let ready = ready && page.enabled;
        let mut choices: Element<'a, Message> = column![
            self.tag_name(page, ready),
            self.tag_badges(page, ready),
            self.tag_colours(page, ready),
        ]
        .spacing(40)
        .width(Length::Fill)
        .into();
        if !page.enabled {
            // Off, they show faintly, for what turning it on offers.
            let veil = faded(theme.chat, 1.0 - OFF);
            choices = stack![
                choices,
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(move |_| rounded(veil, 0))
            ]
            .into();
        }
        let fields = column![top, choices].spacing(40).max_width(FIELDS);
        let mut previews = column![self.tag_chat(page)].spacing(16).width(PREVIEW);
        if page.enabled && page.original.tag.is_some() {
            previews = previews.push(self.tag_adopt(core, page));
        }
        let room = crate::sheet::page_width(self.cx.look.window.width, false);
        let body: Element<'a, Message> = if room >= FIELDS + BETWEEN + PREVIEW {
            row![fields, previews].spacing(BETWEEN).into()
        } else {
            column![fields, previews].spacing(BETWEEN).into()
        };
        column![form::headline(theme, tr("Server Tag")), body]
            .spacing(24)
            .width(Length::Fill)
            .into()
    }

    /// Choose Name: the badge before the letters, how they may be, and what
    /// other letters do to those who wear the tag.
    fn tag_name(self, page: &'a TagPage, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
        let letters = iced::widget::text_input(tr("WUMP"), &page.tag)
            .id("server-tag-name")
            .size(24)
            .padding(0)
            .width(96)
            .on_input_maybe(
                ready.then_some(|text: String| message(Event::Write(SettingsText::Tag, text))),
            )
            .style(move |_, _| iced::widget::text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: iced::Border::default(),
                icon: ink,
                placeholder: hint,
                value: ink,
                selection,
            });
        let (ground, rim) = (theme.sunken, faded(theme.text, controls::INPUT_EDGE));
        let field = container(
            row![
                self.tag_badge(page.badge, colours(page), 40.0, 1.0),
                letters
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .style(move |_| outlined(ground, rim, controls::INPUT_RADIUS));
        let line = row![
            field,
            text(tr("You may use max 4 characters, alphabet and numbers."))
                .size(12)
                .color(theme.muted)
                .width(Length::Fill)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let mut parts = vec![form::label(theme, tr("Choose Name")), line.into()];
        if page.renames() {
            parts.push(self.tag_notice(
                tr(
                    "Updating your Server Tag will require all of your members to manually reapply the tag to their profile. We do this to prevent abuse.",
                ),
                tr("Learn more"),
                message(Event::Help(HELP)),
            ));
        }
        form::group(parts)
    }

    /// Choose Badge: those the server may use, then the packs' it hasn't,
    /// folded, with what unlocks them.
    fn tag_badges(self, page: &'a TagPage, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let paint = |kind: u8| self.tag_badge(kind, badge_colours(page, kind), BADGE, 1.0);
        let offered = row(page.badges().map(|(kind, name)| {
            self.tag_tile(
                paint(kind).into(),
                kind == page.badge,
                tr(name).to_owned(),
                ready.then(|| message(Event::Choose(SettingsChoice::TagBadge(kind)))),
            )
        }))
        .spacing(TILE_GAP)
        .wrap()
        .vertical_spacing(TILE_GAP);
        let mut parts = vec![
            form::label(theme, tr("Choose Badge")),
            form::note(
                theme,
                tr("Changing just the badge won't remove the Server Tag from members."),
            ),
            offered.into(),
        ];
        let locked: Vec<(u8, &str, &str)> = page.locked().collect();
        if locked.is_empty() {
            return form::group(parts);
        }
        let faint = |kind: u8| self.tag_badge(kind, badge_colours(page, kind), BADGE, LOCKED);
        if !self.s.tag.locked {
            let peek = row(locked
                .iter()
                .take(5)
                .map(|(kind, _, _)| container(faint(*kind)).center_x(TILE).center_y(TILE).into()))
            .spacing(TILE_GAP);
            let fold = self.tag_fold(tr("Show all badges"), Icon::ChevronDown, true, ready);
            parts.push(
                stack![
                    peek,
                    container(fold)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                ]
                .into(),
            );
            return form::group(parts);
        }
        let tiles = row(locked.iter().map(|(kind, _, pack)| {
            let lock = container(self.cx.look.glyph(Icon::Lock, 12, theme.muted))
                .width(TILE - 2.0)
                .height(TILE - 2.0)
                .padding(4)
                .align_x(Alignment::End)
                .align_y(Alignment::End);
            self.tag_tile(
                stack![
                    container(faint(*kind))
                        .center_x(TILE - 2.0)
                        .center_y(TILE - 2.0),
                    lock
                ]
                .into(),
                false,
                t(format!("Unlock with the \"{}\"", tr(pack))),
                None,
            )
        }))
        .spacing(TILE_GAP)
        .wrap()
        .vertical_spacing(TILE_GAP);
        let ground = theme.sidebar;
        let offer = container(
            column![
                text(tr("Stand out with exclusive badges"))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
                controls::action(
                    theme,
                    tr("Unlock with Boosting"),
                    Kind::Primary,
                    ready.then(|| message(Event::BoostServer)),
                )
                .wide(36.0),
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| rounded(ground, 8));
        let fold = self.tag_fold(tr("Hide locked badges"), Icon::ChevronUp, false, ready);
        parts.extend([
            tiles.into(),
            offer.into(),
            container(fold).center_x(Length::Fill).into(),
        ]);
        form::group(parts)
    }

    /// Choose Color: the badge in each of Discord's pairs, in its own
    /// colours, and in any two.
    fn tag_colours(self, page: &'a TagPage, ready: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let palette = page.palette();
        let mut tiles: Vec<Element<'a, Message>> = TAG_PALETTES
            .iter()
            .enumerate()
            .map(|(index, (primary, secondary, first, second))| {
                let pair = (
                    parse(primary).unwrap_or_default(),
                    parse(secondary).unwrap_or_default(),
                );
                self.tag_tile(
                    self.tag_badge(page.badge, pair, BADGE, 1.0).into(),
                    palette == Some(index),
                    t(format!(
                        "Primary color: {}, secondary color: {}",
                        tr(first),
                        tr(second)
                    )),
                    ready.then(|| message(Event::Choose(SettingsChoice::TagColors(index)))),
                )
            })
            .collect();
        let own = tag_badges::own_colours(page.badge);
        tiles.push(
            self.tag_tile(
                stack![
                    container(self.tag_badge(page.badge, own, BADGE, 1.0))
                        .center_x(TILE - 2.0)
                        .center_y(TILE - 2.0),
                    container(look.glyph(Icon::Refresh, 12, theme.secondary))
                        .width(TILE - 2.0)
                        .height(TILE - 2.0)
                        .padding(4)
                        .align_x(Alignment::End)
                        .align_y(Alignment::End)
                ]
                .into(),
                page.plain(),
                tr("Reset to default colors").to_owned(),
                ready.then(|| message(Event::Choose(SettingsChoice::TagDefaultColors))),
            ),
        );
        let (primary, accent) = colours(page);
        let custom = !page.plain() && palette.is_none();
        let eyedropper = self.tag_tile(
            look.glyph(Icon::Eyedropper, 20, theme.text).into(),
            custom,
            if custom {
                let [primary, accent] = [primary, accent].map(|rgb| format!("#{rgb:06x}"));
                t(format!(
                    "Custom color, primary color: {primary}, secondary color: {accent}"
                ))
            } else {
                tr("Custom Colors").to_owned()
            },
            ready.then(|| message(Event::Tag(TagEvent::Own))),
        );
        let open = ready && self.s.open == Some(Drop::TagColors);
        tiles.push(
            Popover::new(eyedropper, open.then(|| self.tag_pads()), Side::Above)
                .width(Width::Own(2.0 * PAD + 48.0))
                .gap(8.0)
                .right()
                .outside(message(Event::Drop(Drop::TagColors)))
                .into(),
        );
        form::group([
            form::label(theme, tr("Choose Color")),
            row(tiles)
                .spacing(TILE_GAP)
                .wrap()
                .vertical_spacing(TILE_GAP)
                .into(),
        ])
    }

    /// The custom colours' card: a pad and a code for each.
    fn tag_pads(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let local = &self.s.tag;
        let pad = |index: usize, name: &'static str, id: &'static str| {
            let shown = crate::style::hex(hsv_rgb(local.pads[index]));
            column![
                text(tr(name)).size(14).font(MEDIUM).color(theme.secondary),
                container(Space::new())
                    .width(Length::Fill)
                    .height(50)
                    .style(move |_| rounded(shown, 8)),
                ColourPad::new(local.pads[index], move |hsv| {
                    message(Event::Tag(TagEvent::Pad(index, hsv)))
                })
                .ring(theme.accent),
                form::field(theme, id, "#rrggbb", &local.codes[index])
                    .size(14)
                    .on_input(move |code| message(Event::Tag(TagEvent::Code(index, code))))
                    .on_submit(message(Event::Drop(Drop::TagColors))),
            ]
            .spacing(8)
            .width(PAD)
        };
        let (ground, rim) = (theme.raised, theme.edge);
        iced::widget::opaque(
            container(
                column![
                    text(tr("Custom Colors"))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    row![
                        pad(0, "Primary", "server-tag-primary"),
                        pad(1, "Accent", "server-tag-accent")
                    ]
                    .spacing(16)
                ]
                .spacing(12),
            )
            .padding(16)
            .style(move |_| container::Style {
                border: edge(rim, 12.0),
                shadow: crate::style::card_shadow(),
                ..rounded(ground, 12)
            }),
        )
    }

    /// The tag in a chat, among messages without one.
    fn tag_chat(self, page: &'a TagPage) -> Element<'a, Message> {
        let ground = self.cx.look.theme.rail;
        let line = |name: &'static str, words: &'static str, tagged: bool| {
            let strength = if tagged { 1.0 } else { OTHERS };
            self.tag_line(None, name, tr(words), strength, tagged.then_some(page))
        };
        container(
            column![
                line("Milo", "anyone up for a game tonight?", false),
                line("Juno", "count me in", false),
                line("Ada", "check out my tag!", true),
                line("Theo", "whoa, where did you get that?", false),
                line("Ada", "anyone in this server can wear it!", false),
            ]
            .spacing(12),
        )
        .padding(12)
        .width(Length::Fill)
        .clip(true)
        .style(move |_| rounded(ground, 8))
        .into()
    }

    /// This account wearing the tag, and Adopt Tag, unless it does already.
    fn tag_adopt(self, core: &'a ServerSettings, page: &'a TagPage) -> Element<'a, Message> {
        let state = self.cx.state;
        let theme = self.cx.look.theme;
        let worn = state.wears_tag_of(&core.server);
        let words = tr(if worn {
            "You're currently using this Server Tag. This is how people will see you."
        } else {
            "You don't have this Server Tag on your own profile yet. Would you like to adopt it?"
        });
        let adopt = controls::action(
            theme,
            tr("Adopt Tag"),
            Kind::Primary,
            (!worn && !page.adopting && !core.saving)
                .then(|| message(Event::Choose(SettingsChoice::AdoptTag))),
        )
        .wide(36.0);
        let mut card = column![
            text(words).size(14).color(theme.secondary),
            form::rule(theme),
            self.tag_line(
                state.account_avatar.as_deref(),
                state.account_name.as_deref().unwrap_or_default(),
                tr("wow, this looks so cool"),
                1.0,
                Some(page),
            ),
            adopt,
        ]
        .spacing(12);
        if let Some(error) = &page.adopt_error {
            card = card.push(form::error(theme, t(error)));
        }
        let ground = theme.sidebar;
        container(card)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| rounded(ground, 8))
            .into()
    }

    /// A message of the previews: a face, a name with `page`'s tag after it,
    /// and its words, all at `strength`.
    fn tag_line(
        self,
        avatar: Option<&str>,
        name: &'a str,
        words: &'a str,
        strength: f32,
        page: Option<&'a TagPage>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let face = self.cx.face(Face {
            opacity: strength,
            ..Face::new(avatar, name, 40.0)
        });
        let mut line = row![
            elide(name)
                .size(16)
                .font(MEDIUM)
                .color(faded(theme.text, strength))
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some(page) = page {
            line = line.push(self.tag_worn(page));
        }
        row![
            face,
            column![
                line,
                text(words)
                    .size(16)
                    .color(faded(theme.secondary, strength))
                    .width(Length::Fill)
            ]
            .spacing(2)
            .width(Length::Fill)
        ]
        .spacing(16)
        .into()
    }

    /// The draft's tag as it shows beside a name: with Discord's picture of
    /// the badge while it's the one saved, else the drawing.
    fn tag_worn(self, page: &'a TagPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let letters = match page.tag.trim() {
            "" => tr("WUMP"),
            letters => letters,
        };
        let chip = Chip {
            size: 12.0,
            font: SEMIBOLD,
            height: 18.0,
            pad: 4.0,
            radius: 4.0,
            fill: theme.wash(0.1),
            ink: theme.text,
        };
        let saved = page
            .original
            .badge_url
            .as_deref()
            .filter(|url| page.drawn() && self.cx.state.pictures.contains_key(*url));
        if saved.is_some() {
            return self.cx.tag_chip(letters, saved, chip, 1.0);
        }
        let fill = chip.fill;
        container(
            row![
                self.tag_badge(page.badge, colours(page), 14.0, 1.0),
                text(letters)
                    .size(chip.size)
                    .font(chip.font)
                    .color(chip.ink)
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding([0.0, chip.pad])
        .height(chip.height)
        .align_y(Alignment::Center)
        .style(move |_| rounded(fill, 4))
        .into()
    }

    /// The badge `kind` in `colours`, `side` across, at the screen's pixels.
    fn tag_badge(self, kind: u8, colours: (u32, u32), side: f32, opacity: f32) -> Pic {
        let pixels = (side * self.cx.scale).round().max(1.0) as u32;
        Pic::square(tag_badges::picture(kind, colours, pixels), side).opacity(opacity)
    }

    /// A tile to choose by, outlined in the accent while chosen, named in
    /// its tip.
    fn tag_tile(
        self,
        face: Element<'a, Message>,
        chosen: bool,
        name: String,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (rest, lit) = (faded(theme.text, controls::INPUT_EDGE), theme.muted);
        let (accent, hover) = (theme.accent, theme.hover);
        let tile = crate::widgets::press::key_row(
            name.as_str(),
            crate::widgets::press::Role::Option { chosen },
            theme.text,
            press.clone(),
            button(
                container(face)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .padding(0)
            .width(TILE)
            .height(TILE)
            .on_press_maybe(press)
            .style(move |_, status| button::Style {
                background: lights(status).then(|| hover.into()),
                border: iced::Border {
                    width: if chosen { 2.0 } else { 1.0 },
                    ..edge(
                        if chosen {
                            accent
                        } else if lights(status) {
                            lit
                        } else {
                            rest
                        },
                        6.0,
                    )
                },
                ..Default::default()
            }),
        );
        tooltip(tile, controls::tip(theme, name), tooltip::Position::Top)
            .gap(6)
            .into()
    }

    /// The button that shows or hides the locked badges.
    fn tag_fold(
        self,
        words: &'a str,
        chevron: Icon,
        shows: bool,
        ready: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let hover = theme.hover;
        crate::widgets::press::key_button(
            words,
            theme.text,
            8.0,
            ready.then(|| message(Event::Tag(TagEvent::Locked(shows)))),
            button(
                row![
                    text(words).size(14).font(MEDIUM).color(theme.text),
                    look.glyph(chevron, 16, theme.text)
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([6, 12])
            .on_press_maybe(ready.then(|| message(Event::Tag(TagEvent::Locked(shows)))))
            .style(move |_, status| button::Style {
                background: lights(status).then(|| hover.into()),
                border: crate::style::round(8),
                ..Default::default()
            }),
        )
    }

    /// Something to know before going on, in a box, with where it leads.
    fn tag_notice(self, words: &'a str, link: &'a str, press: Message) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, rim) = (faded(theme.accent, 0.1), faded(theme.accent, 0.5));
        let ink = theme.link;
        container(
            column![
                text(words).size(14).color(theme.text).width(Length::Fill),
                crate::widgets::press::key_button(
                    link,
                    theme.text,
                    4.0,
                    Some(press.clone()),
                    button(text(link).size(14).font(MEDIUM).color(ink))
                        .padding(0)
                        .on_press(press)
                        .style(|_, _| button::Style::default()),
                ),
            ]
            .spacing(4),
        )
        .padding(12)
        .width(Length::Fill)
        .style(move |_| outlined(ground, rim, 8.0))
        .into()
    }
}

/// The draft's colours, or its badge's own.
fn colours(page: &TagPage) -> (u32, u32) {
    badge_colours(page, page.badge)
}

/// The colours the badge `kind` takes from the draft, or its own.
fn badge_colours(page: &TagPage, kind: u8) -> (u32, u32) {
    let (primary, secondary) = tag_badges::own_colours(kind);
    let set = |code: &Option<String>| code.as_deref().and_then(parse);
    (
        set(&page.primary).unwrap_or(primary),
        set(&page.secondary).unwrap_or(secondary),
    )
}

/// A `#rrggbb` as 0xrrggbb.
fn parse(code: &str) -> Option<u32> {
    let digits = code.trim().trim_start_matches('#');
    (digits.len() == 6)
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}
