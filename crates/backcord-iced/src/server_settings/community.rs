//! Discord's Community pages and Server Template: Enable Community's
//! intro and its form over the settings, or Community Overview with
//! Disable Community; and Server Template with its link, Sync and Delete.
//! The Welcome Screen and Onboarding are in modules of their own, built of
//! the parts here: a channel with its kind's icon ([`Place`]), an emoji
//! and its button, a strip of dots to drag a card by.

mod onboarding;
mod welcome;

use std::collections::HashMap;

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{
        Action, AppState, CommunityInput, CommunityPage, EnableForm, EnableTick, LOCALES,
        NEW_CHANNEL, ServerSettings, SettingsPage, TemplatePage,
    },
    chat::{ChatRoom, GuildSettings, Permission, SettingsSection},
    clock,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, button, column, container, row, text},
};

use super::View;
use super::{Drop, Event as Settings, Screen, message, to_top};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::Cx,
    dialog,
    field::{self, Draft},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    sidebar::room_icon,
    style::{faded, outlined, rounded},
    widgets::{
        Pic,
        press::{self, Role},
        scroll_view,
    },
};

/// Enable Community's, the previews' and the questions' dialogs.
const DIALOG: f32 = 480.0;
/// A list beside its setting on Community Overview.
const CONTROL: f32 = 260.0;
/// A window narrower than this has cards and columns one under another.
const NARROW: f32 = 900.0;
/// Community Overview's description's field.
const ABOUT: &str = "community-description";
/// An emoji on a card, and its button.
const EMOJI: u32 = 24;
const EMOJI_BUTTON: f32 = 40.0;
/// The strip a card is dragged by, at its left.
pub(super) const GRIP: f32 = 24.0;

/// The Community pages' own state while the settings are open.
#[derive(Default)]
pub struct Local {
    /// The part of Onboarding open over its overview.
    part: Option<Part>,
    /// The open question's answer being edited, by its place.
    answer: Option<usize>,
    /// A preview is showing: Onboarding's, at a question by its place, or
    /// the Welcome Screen's.
    preview: Option<usize>,
    /// Community Overview's card of what to set up next was closed.
    upsell_closed: bool,
    /// Community Overview's description, which its field edits in place.
    about: Draft,
}

/// A part of Onboarding, in the order it's set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Channels,
    Questions,
}

/// What's done on the Community pages that only this window knows.
#[derive(Clone, Debug)]
pub enum Event {
    /// Onboarding's part to show, or its overview.
    Part(Option<Part>),
    /// The answer to edit, or none.
    Answer(Option<usize>),
    /// The preview to show, at a question, or none.
    Preview(Option<usize>),
    CloseUpsell,
    About(field::Event),
}

impl Local {
    /// Takes in the core's page: the description's field follows it.
    pub(super) fn sync(&self, core: &ServerSettings) {
        if let Some(SettingsPage::Community(page)) = &core.page
            && self.about.text() != page.description
        {
            self.about.reset(&page.description);
        }
    }

    /// Another page shows, or this one again from its start.
    pub(super) fn leave(&mut self) {
        self.part = None;
        self.answer = None;
        self.preview = None;
    }

    /// Escape: closes the preview, if one shows.
    pub(super) fn back(&mut self) -> bool {
        self.preview.take().is_some()
    }

    /// The answer edited follows what `input` did: a new one opens, and
    /// none stays open as the question or the answers change places.
    pub(super) fn follow(&mut self, input: &CommunityInput, core: Option<&ServerSettings>) {
        match input {
            CommunityInput::AddOption => {
                self.answer = core
                    .and_then(|core| match &core.page {
                        Some(SettingsPage::Onboarding(page)) => page.draft.prompts.get(page.open?),
                        _ => None,
                    })
                    .and_then(|prompt| prompt.options.len().checked_sub(1));
            }
            CommunityInput::RemoveOption(_)
            | CommunityInput::AddPrompt(_)
            | CommunityInput::OpenPrompt(_)
            | CommunityInput::RemovePrompt(_)
            | CommunityInput::MovePrompt(..) => self.answer = None,
            _ => {}
        }
    }
}

impl Screen {
    pub(super) fn community_local(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Part(part) => {
                self.open = None;
                self.community.answer = None;
                self.community.part = part;
                return to_top();
            }
            Event::Answer(answer) => {
                self.open = None;
                self.community.answer = answer;
            }
            Event::Preview(at) => self.community.preview = at,
            Event::CloseUpsell => self.community.upsell_closed = true,
            Event::About(event) => {
                if let field::Event::Edited(text, _) = event {
                    cx.dispatch(Action::Community(CommunityInput::Description(text)));
                }
            }
        }
        Task::none()
    }
}

/// What the picker's emoji `key` is for a Community page's draft: a
/// Unicode one's text, or a custom one as Discord writes it in a message.
pub(super) fn picked_emoji(cx: &Cx<'_>, key: &str) -> String {
    let custom = key.rsplit_once(':').and_then(|(_, id)| {
        let ids = std::collections::HashSet::from([id]);
        cx.client.app.emoji_by_id(&ids).into_iter().next()
    });
    match custom {
        Some(emoji) => backcord_core::emoji::tag(&emoji),
        None => key.to_owned(),
    }
}

/// The pictures the Welcome Screen or Onboarding shows: the server's icon,
/// and the custom emoji of its channels or answers.
pub(super) fn pictures(state: &AppState, core: &ServerSettings) -> Vec<String> {
    let mut emoji: Vec<&str> = Vec::new();
    match &core.page {
        Some(SettingsPage::WelcomeScreen(page)) => emoji.extend(
            page.draft
                .channels
                .iter()
                .filter_map(|channel| channel.emoji_id.as_deref()),
        ),
        Some(SettingsPage::Onboarding(page)) => emoji.extend(
            page.draft
                .prompts
                .iter()
                .flat_map(|prompt| &prompt.options)
                .filter_map(|option| option.emoji_id.as_deref()),
        ),
        _ => return Vec::new(),
    }
    let icon = state
        .servers
        .iter()
        .find(|known| known.id == core.server)
        .and_then(|known| known.icon.clone());
    icon.into_iter()
        .chain(
            emoji
                .into_iter()
                .filter_map(|id| backcord_core::discord::custom_emoji_picture(id, false)),
        )
        .collect()
}

fn community(input: CommunityInput) -> Message {
    message(Settings::Community(input))
}

fn local(event: Event) -> Message {
    message(Settings::CommunityLocal(event))
}

/// A list's choice, whose None has no id.
fn some(id: String) -> Option<String> {
    (!id.is_empty()).then_some(id)
}

/// Words worth showing, without the spaces round them.
fn some_words(words: &str) -> Option<&str> {
    Some(words.trim()).filter(|words| !words.is_empty())
}

/// The flag Discord shows beside a language, by its locale.
fn flag(locale: &str) -> &'static str {
    match locale {
        "id" => "🇮🇩",
        "da" => "🇩🇰",
        "de" => "🇩🇪",
        "en-GB" => "🇬🇧",
        "en-US" => "🇺🇸",
        "es-ES" => "🇪🇸",
        "es-419" => "🇲🇽",
        "fr" => "🇫🇷",
        "hr" => "🇭🇷",
        "it" => "🇮🇹",
        "lt" => "🇱🇹",
        "hu" => "🇭🇺",
        "nl" => "🇳🇱",
        "no" => "🇳🇴",
        "pl" => "🇵🇱",
        "pt-BR" => "🇧🇷",
        "ro" => "🇷🇴",
        "fi" => "🇫🇮",
        "sv-SE" => "🇸🇪",
        "vi" => "🇻🇳",
        "tr" => "🇹🇷",
        "cs" => "🇨🇿",
        "el" => "🇬🇷",
        "bg" => "🇧🇬",
        "ru" => "🇷🇺",
        "uk" => "🇺🇦",
        "hi" => "🇮🇳",
        "th" => "🇹🇭",
        "zh-CN" => "🇨🇳",
        "ja" => "🇯🇵",
        "zh-TW" => "🇹🇼",
        "ko" => "🇰🇷",
        _ => "🏳️",
    }
}

/// A channel of the server, as these pages list it.
struct Place {
    /// Its Discord id.
    id: String,
    name: String,
    /// Its kind's icon, as the channel list shows it.
    icon: Icon,
    /// Its category's name, empty for none.
    category: String,
    /// @everyone may not see it.
    private: bool,
}

/// The channel of `id` among `places`: its icon, and its name or that it
/// isn't known.
fn placed<'p>(places: &'p [Place], id: &str) -> (Icon, &'p str) {
    places
        .iter()
        .find(|place| place.id == id)
        .map_or((Icon::Hash, tr("Unknown channel")), |place| {
            (place.icon, place.name.as_str())
        })
}

impl<'a> View<'a> {
    /// Whether cards and columns go one under another.
    fn stacked(self) -> bool {
        self.cx.look.window.width < NARROW
    }

    /// `known` channels of `server`, each with its icon and category.
    fn places(self, server: &str, known: Vec<(String, String)>) -> Vec<Place> {
        let prefix = format!("{server}:");
        let rooms: HashMap<&str, &ChatRoom> = self
            .cx
            .state
            .rooms
            .iter()
            .filter_map(|room| Some((room.id.strip_prefix(prefix.as_str())?, &**room)))
            .collect();
        known
            .into_iter()
            .map(|(id, name)| {
                let room = rooms.get(id.as_str()).copied();
                Place {
                    icon: room.map_or(Icon::Hash, room_icon),
                    category: room.map(|room| room.category.clone()).unwrap_or_default(),
                    private: room.is_some_and(|room| room.mark.private),
                    id,
                    name,
                }
            })
            .collect()
    }

    /// A dropdown of the server's channels, each with its kind's icon, with
    /// the one chosen, after an `extra` choice and the id it gives.
    fn channel_drop(
        self,
        places: &[Place],
        chosen: Option<&str>,
        drop: Drop,
        extra: Option<(&'static str, &str)>,
        enabled: bool,
        pick: impl Fn(String) -> Message + 'a,
    ) -> Element<'a, Message> {
        let mut names: Vec<String> = places.iter().map(|place| place.name.clone()).collect();
        let mut ids: Vec<String> = places.iter().map(|place| place.id.clone()).collect();
        let mut marks: Vec<Option<form::Mark>> = places
            .iter()
            .map(|place| Some(form::Mark::Icon(place.icon)))
            .collect();
        if let Some((extra, id)) = extra {
            names.insert(0, tr(extra).to_owned());
            ids.insert(0, id.to_owned());
            marks.insert(
                0,
                (id == NEW_CHANNEL).then_some(form::Mark::Icon(Icon::Plus)),
            );
        }
        let current = chosen.and_then(|chosen| ids.iter().position(|id| id == chosen));
        let picker = form::dropdown(
            names,
            current,
            self.s.open == Some(drop),
            message(Settings::Drop(drop)),
            move |index| pick(ids[index].clone()),
        )
        .marks(marks)
        .enabled(enabled);
        // None chosen yet, it says what it's for.
        let picker = if current.is_none() {
            picker.face(tr("Select a channel").to_owned())
        } else {
            picker
        };
        picker.view(self.cx.look)
    }

    /// `icon` in `ink` on a disc of `ground`, `side` across.
    fn disc(
        self,
        icon: Icon,
        glyph: u32,
        ink: Color,
        side: f32,
        ground: Color,
    ) -> Element<'a, Message> {
        container(self.cx.look.glyph(icon, glyph, ink))
            .center(side)
            .style(move |_| rounded(ground, side / 2.0))
            .into()
    }

    /// Discord's filled circle: a tick on green, or a cross on red.
    fn verdict(self, good: bool, side: f32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (icon, ground) = if good {
            (Icon::Check, crate::style::good(theme))
        } else {
            (Icon::X, theme.danger)
        };
        self.disc(icon, (side * 0.6) as u32, theme.on_danger, side, ground)
    }

    /// Words in a box outlined in `ink`, on a wash of it, after `icon`.
    fn notice(
        self,
        icon: Icon,
        ink: Color,
        words: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let ground = faded(ink, 0.1);
        container(
            row![
                self.cx.look.glyph(icon, 20, ink),
                container(words).width(Length::Fill)
            ]
            .spacing(12),
        )
        .padding(form::GAP)
        .width(Length::Fill)
        .style(move |_| outlined(ground, ink, 8.0))
        .into()
    }

    /// An emoji's picture, once it's there: a custom one's by its id, else a
    /// Unicode one's by its text.
    fn emoji_pic(self, id: Option<&str>, name: Option<&str>, size: u32) -> Option<Pic> {
        let handle = match (id, name) {
            (Some(id), _) => self.cx.picture(
                &backcord_core::discord::custom_emoji_picture(id, false)?,
                size,
                size,
                false,
            ),
            (None, Some(name)) => self.cx.emoji_picture(emojis::get(name)?.as_str(), size),
            (None, None) => None,
        }?;
        Some(Pic::square(handle, size as f32))
    }

    /// The button that opens the emoji picker for the channel or answer at
    /// `at`, showing the emoji it has.
    fn emoji_button(
        self,
        at: usize,
        id: Option<&str>,
        name: Option<&str>,
        ready: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let ground = look.theme.field;
        let press = ready.then(|| message(Settings::TraitEmoji(at)));
        match self.emoji_pic(id, name, EMOJI) {
            Some(emoji) => look
                .face_button(emoji, EMOJI_BUTTON, tr("Add an emoji"), press)
                .fill(ground)
                .radius(8.0)
                .into(),
            None => look
                .icon_button(Icon::SmilePlus, tr("Add an emoji"), press)
                .size(EMOJI_BUTTON, 22)
                .fill(ground)
                .radius(8.0)
                .into(),
        }
    }

    /// The dots a card is dragged by.
    pub(super) fn grip(self) -> Element<'a, Message> {
        let ink = self.cx.look.theme.muted;
        let dot = move || controls::bar(ink, 3, 3).style(move |_| rounded(ink, 1.5));
        let three = || column![dot(), dot(), dot()].spacing(3);
        container(row![three(), three()].spacing(3))
            .center_x(GRIP)
            .into()
    }

    /// Bars for the steps of a set-up, those up to `at` in the accent, each
    /// over its name.
    fn steps(self, names: &[&'static str], at: usize) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut line = row![].spacing(form::TIGHT);
        for (index, name) in names.iter().enumerate() {
            let ground = if index <= at {
                theme.accent
            } else {
                theme.active
            };
            line = line.push(
                column![
                    controls::bar(ground, Length::Fill, 4).style(move |_| rounded(ground, 2.0)),
                    text(format!("{}. {}", index + 1, tr(name)))
                        .size(12)
                        .font(MEDIUM)
                        .color(if index == at { theme.text } else { theme.muted }),
                ]
                .spacing(6)
                .width(Length::FillPortion(1)),
            );
        }
        line.into()
    }

    /// The pictures over Enable Community: the community's icon among
    /// smaller ones of what a server has.
    fn community_art(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let chip = |icon: Icon, side: f32, strength: f32| {
            let ground = faded(theme.raised, strength);
            let ink = faded(theme.secondary, strength);
            container(self.cx.look.glyph(icon, (side / 2.0) as u32, ink))
                .center(side)
                .style(move |_| rounded(ground, side / 3.0))
        };
        let ground = theme.sunken;
        container(
            row![
                chip(Icon::Voice, 32.0, 0.5),
                chip(Icon::Forum, 48.0, 0.8),
                self.disc(Icon::Community, 48, theme.on_accent, 88.0, theme.accent),
                chip(Icon::Announcement, 48.0, 0.8),
                chip(Icon::Star, 32.0, 0.5),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(176)
        .style(move |_| rounded(ground, 8))
        .into()
    }

    /// Enable Community, before it's on: what a Community server is, the
    /// button that opens its form, and what it brings.
    fn community_intro(self, core: &'a ServerSettings) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let centred = |words: &'static str, ink: Color| {
            text(tr(words))
                .size(14)
                .color(ink)
                .align_x(Alignment::Center)
                .width(Length::Fill)
        };
        let raised = theme.raised;
        let card = |icon: Icon, ink: Color, head: &'static str, body: &'static str| {
            container(
                column![
                    self.disc(icon, 24, ink, 40.0, theme.sunken),
                    text(tr(head)).size(14).font(SEMIBOLD).color(theme.text),
                    text(tr(body)).size(14).color(theme.secondary),
                ]
                .spacing(form::TIGHT),
            )
            .padding(form::GAP)
            .width(Length::Fill)
            .style(move |_| rounded(raised, 8))
        };
        let grow = card(
            Icon::TrendingUp,
            crate::style::good(theme),
            "Grow your community",
            "Apply to be in Server Discovery so more people can find your server directly on Discord.",
        );
        let engaged = card(
            Icon::ChartBar,
            theme.link,
            "Keep members engaged",
            "Access tools like Server Insights that can better help you moderate and keep your server engaged.",
        );
        let informed = card(
            Icon::CircleInfoFilled,
            theme.danger,
            "Stay informed",
            "Get direct updates about new features built for communities from Discord.",
        );
        let cards: Element<'a, Message> = if self.stacked() {
            column![grow, engaged, informed].spacing(form::GAP).into()
        } else {
            row![grow, engaged, informed].spacing(form::GAP).into()
        };
        form::page([
            self.community_art(),
            text(tr("Are you building a Community?"))
                .size(24)
                .font(BOLD)
                .color(theme.text)
                .align_x(Alignment::Center)
                .width(Length::Fill)
                .into(),
            centred(
                "Convert to a Community Server to access additional administrative tools that help you moderate and grow your server.",
                theme.secondary,
            )
            .into(),
            container(action(
                theme,
                tr("Enable Community"),
                Kind::Primary,
                (!core.saving).then(|| community(CommunityInput::EnableOpen)),
            ))
            .center_x(Length::Fill)
            .into(),
            form::rule(theme),
            centred(
                "Community Servers are larger spaces where people with shared interests can come together.",
                theme.muted,
            )
            .into(),
            centred(
                "Enabling Community does not make your server visible on Server Discovery.",
                theme.muted,
            )
            .into(),
            cards,
        ])
    }

    /// Community Overview's card of what a new Community server can set up,
    /// until it's closed.
    fn community_upsell(self, core: &'a ServerSettings) -> Option<Element<'a, Message>> {
        if self.s.community.upsell_closed {
            return None;
        }
        let theme = self.cx.look.theme;
        let sections = self.cx.app.settings_sections(&core.server);
        let go = |label: &'static str,
                  kind: Kind,
                  section: SettingsSection|
         -> Option<Element<'a, Message>> {
            sections.contains(&section).then(|| {
                action(
                    theme,
                    tr(label),
                    kind,
                    Some(message(Settings::Section(section))),
                )
                .into()
            })
        };
        let (raised, edge) = (theme.raised, theme.edge);
        let head = row![
            self.disc(Icon::Community, 24, theme.on_accent, 40.0, theme.accent),
            text(tr("Your server is now a Community Server!"))
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text)
                .width(Length::Fill),
            self.cx
                .look
                .icon_button(Icon::X, tr("Close"), local(Event::CloseUpsell)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        Some(
            container(
                column![
                    head,
                    form::note_in(
                        tr("You now have access to additional tools that can help you moderate, run, and grow your server. Check out some of them to get started!"),
                        theme.secondary,
                    ),
                    form::buttons(
                        [
                            go(
                                "Set up Onboarding",
                                Kind::Primary,
                                SettingsSection::Onboarding,
                            ),
                            go(
                                "Check Server Insights",
                                Kind::Plain,
                                SettingsSection::Insights,
                            ),
                        ]
                        .into_iter()
                        .flatten(),
                    ),
                ]
                .spacing(12),
            )
            .padding(form::GAP)
            .width(Length::Fill)
            .style(move |_| outlined(raised, edge, 8.0))
            .into(),
        )
    }

    /// Enable Community's intro, or Community Overview once it's on.
    pub(super) fn community_page(
        self,
        core: &'a ServerSettings,
        page: &'a CommunityPage,
    ) -> Element<'a, Message> {
        if !page.community() {
            return self.community_intro(core);
        }
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        // As turning Community on, turning it off takes Administrator.
        let administers = self.cx.app.may(&core.server, Permission::Administrator);
        let channels = self.places(
            &core.server,
            self.cx.app.settings_channels(&core.server, false),
        );
        let locale = LOCALES.iter().position(|(code, _)| *code == page.locale);
        let locales = form::dropdown(
            LOCALES
                .iter()
                .map(|(_, name)| tr(name).to_owned())
                .collect(),
            locale,
            self.s.open == Some(Drop::CommunityLocale),
            message(Settings::Drop(Drop::CommunityLocale)),
            |index| community(CommunityInput::Locale(LOCALES[index].0.to_owned())),
        )
        .marks(LOCALES.iter().map(|(code, _)| {
            self.cx
                .emoji_picture(flag(code), 20)
                .map(form::Mark::Picture)
        }))
        .enabled(ready)
        .view(self.cx.look);
        // Each setting beside what it's for, as Discord lays them out.
        let line = |label: &'static str, words: &'static str, control: Element<'a, Message>| {
            let words = form::group([form::label(theme, tr(label)), form::note(theme, tr(words))]);
            if self.stacked() {
                form::group([words, control])
            } else {
                form::beside(words, container(control).width(CONTROL))
            }
        };
        let mut parts = vec![form::headline(theme, tr("Community Settings"))];
        parts.extend(self.community_upsell(core));
        parts.extend([
            line(
                "Rules or guidelines channel",
                "Please select the channel that hosts your rules. This channel will by default start from the top and will feature a special header.",
                self.channel_drop(
                    &channels,
                    page.rules.as_deref().or(Some("")),
                    Drop::CommunityRules,
                    Some(("None", "")),
                    ready,
                    |id| community(CommunityInput::Rules(some(id))),
                ),
            ),
            form::rule(theme),
            line(
                "Community Updates Channel",
                "This is the channel where Discord will send relevant updates for Community admins and moderators. As some info might be sensitive, we recommend selecting a role-restricted channel.",
                self.channel_drop(
                    &channels,
                    page.updates.as_deref().or(Some("")),
                    Drop::CommunityUpdates,
                    Some(("None", "")),
                    ready,
                    |id| community(CommunityInput::Updates(some(id))),
                ),
            ),
            form::rule(theme),
            line(
                "Safety Notifications Channel",
                "This is the channel where Discord will send you important safety updates about your server. As some info might be sensitive, we recommend selecting a role-restricted channel.",
                self.channel_drop(
                    &channels,
                    page.safety.as_deref(),
                    Drop::AlertsChannel,
                    None,
                    ready,
                    |id| community(CommunityInput::SafetyChannel(id)),
                ),
            ),
            form::rule(theme),
            line(
                "Server Primary Language",
                "This helps Discord customize features for you and your members.",
                locales,
            ),
            form::rule(theme),
            form::group([
                form::label(theme, tr("Server Description")),
                form::note(
                    theme,
                    tr(
                        "Describe your community. This description will be displayed in external embeds of this server’s invite link.",
                    ),
                ),
                form::area(
                    theme,
                    &self.s.community.about,
                    ABOUT,
                    tr("Tell the world a bit about this server."),
                    page.description_left(),
                    ready,
                    |event| local(Event::About(event)),
                ),
            ]),
            form::rule(theme),
            form::beside(
                form::group([
                    form::label(theme, tr("Disable Community")),
                    form::note(
                        theme,
                        tr(
                            "This will remove specific features for Community Servers, like Server Discovery and Server Insights.",
                        ),
                    ),
                ]),
                action(
                    theme,
                    tr("Disable Community"),
                    Kind::Danger,
                    (ready && administers && !core.changed())
                        .then(|| community(CommunityInput::Disable)),
                )
                .small(),
            ),
        ]);
        form::page(parts)
    }

    /// A question over the settings, `words` under its `title`, with Cancel
    /// and what it does in red.
    fn asked(
        self,
        core: &'a ServerSettings,
        (title, words): (&'static str, &'static str),
        cancel: CommunityInput,
        (label, confirm): (&'static str, CommunityInput),
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let mut body = column![
            text(tr(title)).size(20).font(BOLD).color(theme.text),
            text(tr(words)).size(14).color(theme.secondary),
        ]
        .spacing(12)
        .padding(form::GAP);
        if let Some(error) = &core.error {
            body = body.push(form::error(theme, t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                ready.then(|| community(cancel.clone())),
            )
            .into(),
            action(
                theme,
                tr(label),
                Kind::Danger,
                ready.then(|| community(confirm)),
            )
            .into(),
        ]));
        dialog::panel(theme, body.into(), DIALOG, None, community(cancel))
    }

    /// Enable Community's form, or Disable Community's question, over the
    /// settings.
    pub(super) fn community_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a CommunityPage,
    ) -> Option<Element<'a, Message>> {
        if page.disabling {
            return Some(self.asked(
                core,
                (
                    "Are you sure?",
                    "This will remove specific features for Community Servers, like Server Discovery and Server Insights.",
                ),
                CommunityInput::DisableCancel,
                ("Disable Community", CommunityInput::DisableConfirm),
            ));
        }
        let form = page.enable.as_ref()?;
        let body = self.enable_step(core, &page.original, form);
        Some(dialog::panel(
            self.cx.look.theme,
            scroll_view(body).into(),
            DIALOG,
            None,
            community(CommunityInput::EnableCancel),
        ))
    }

    /// One of Enable Community's three steps, with Back and Next (or
    /// Finish Setup): what the server already has shows a green tick, the
    /// rest a box to tick.
    fn enable_step(
        self,
        core: &'a ServerSettings,
        settings: &'a GuildSettings,
        form: &'a EnableForm,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let tick = |ticked: bool,
                    done: bool,
                    label: &'static str,
                    note: &'static str,
                    which: EnableTick| {
            let press = (ready && !done).then(|| community(CommunityInput::EnableTick(which)));
            let mark = if done {
                self.verdict(true, 20.0)
            } else {
                container(self.cx.look.checkbox(ticked, false))
                    .center_x(20)
                    .into()
            };
            let words = column![
                text(tr(label)).size(16).font(MEDIUM).color(theme.text),
                text(tr(note)).size(12).color(theme.muted),
            ]
            .spacing(2);
            let raised = theme.raised;
            // Ticked by the keys too; one the server already has isn't.
            let keys = press::press(
                tr(label),
                Role::Switch(ticked || done),
                theme.text,
                press.clone(),
            )
            .round(8.0, -1.0);
            keys.wrap(
                button(
                    row![mark, words.width(Length::Fill)]
                        .spacing(12)
                        .align_y(Alignment::Start),
                )
                .padding(12)
                .width(Length::Fill)
                .on_press_maybe(press)
                .style(move |_, _| button::Style {
                    background: Some(raised.into()),
                    border: iced::Border::default().rounded(8),
                    ..button::Style::default()
                }),
            )
        };
        let title =
            |icon: Icon, words: &'static str, about: &'static str| -> Element<'a, Message> {
                column![
                    self.disc(icon, 32, theme.on_accent, 64.0, theme.accent),
                    text(tr(words))
                        .size(20)
                        .font(BOLD)
                        .color(theme.text)
                        .align_x(Alignment::Center),
                    text(tr(about))
                        .size(14)
                        .color(theme.secondary)
                        .align_x(Alignment::Center),
                ]
                .spacing(form::TIGHT)
                .align_x(Alignment::Center)
                .width(Length::Fill)
                .into()
            };
        let mut body = column![self.steps(
            &["Safety Check", "Setting up the Basics", "Finishing touches"],
            usize::from(form.step),
        )]
        .spacing(12)
        .padding(form::GAP);
        match form.step {
            0 => {
                body = body
                    .push(title(
                        Icon::Shield,
                        "Keep your community safe",
                        "To ensure user safety, Community Servers must have the following moderation settings enabled.",
                    ))
                    .push(tick(
                        form.verification,
                        settings.verification_level >= 1,
                        "Verified email required",
                        "To minimize spam, members of the server must have a verified email before they can send messages. This does not apply to members with roles.",
                        EnableTick::Verification,
                    ))
                    .push(tick(
                        form.content_filter,
                        settings.explicit_content_filter == 2,
                        "Scan media content from all members",
                        "Discord will automatically scan and delete media sent in this server that contains explicit content.",
                        EnableTick::ContentFilter,
                    ));
            }
            1 => {
                let channels = self.places(
                    &core.server,
                    self.cx.app.settings_channels(&core.server, false),
                );
                body = body
                    .push(title(
                        Icon::Rules,
                        "Set up the basics",
                        "Tell us which channel has your server rules and which channel we should send announcements to!",
                    ))
                    .push(form::label(theme, tr("Rules or guidelines channel")))
                    .push(self.channel_drop(
                        &channels,
                        form.rules.as_deref(),
                        Drop::EnableRules,
                        Some(("Create one for me", NEW_CHANNEL)),
                        ready,
                        |id| community(CommunityInput::EnableRules(id)),
                    ))
                    .push(form::label(theme, tr("Community Updates Channel")))
                    .push(self.channel_drop(
                        &channels,
                        form.updates.as_deref(),
                        Drop::EnableUpdates,
                        Some(("Create one for me", NEW_CHANNEL)),
                        ready,
                        |id| community(CommunityInput::EnableUpdates(id)),
                    ));
            }
            _ => {
                body = body
                    .push(title(
                        Icon::Community,
                        "One last step",
                        "Community Servers must follow Discord's Community Guidelines.",
                    ))
                    .push(tick(
                        form.mentions_only,
                        settings.default_notifications == 1,
                        "Set default settings to Mentions Only",
                        "Because Community Servers tend to have a lot of people talking at once, defaulting Server Notifications for members to Mentions Only can help reduce members leaving. Members can always override this option.",
                        EnableTick::MentionsOnly,
                    ))
                    .push(tick(
                        form.remove_risky,
                        false,
                        "Disable risky permissions for @everyone",
                        "This will remove the following permissions from the @everyone role: Administrator, Manage Server, Manage Channels, Manage Roles, Kick Members, Ban Members, Manage Messages, and Mention @everyone, @here, and All Roles.",
                        EnableTick::RemoveRisky,
                    ))
                    .push(tick(
                        form.agreed,
                        false,
                        "I agree and understand",
                        "Community Servers must follow Discord's Community Guidelines.",
                        EnableTick::Agreed,
                    ));
            }
        }
        if let Some(error) = &core.error {
            body = body.push(form::error(theme, t(error)));
        }
        let (back, to) = if form.step == 0 {
            ("Cancel", CommunityInput::EnableCancel)
        } else {
            ("Back", CommunityInput::EnableBack)
        };
        let go_on = ready && form.may_go_on(settings);
        let (next, on) = if form.step == 2 {
            ("Finish Setup", CommunityInput::EnableFinish)
        } else {
            ("Next", CommunityInput::EnableNext)
        };
        body.push(dialog::buttons([
            action(theme, tr(back), Kind::Plain, ready.then(|| community(to))).into(),
            action(theme, tr(next), Kind::Primary, go_on.then(|| community(on))).into(),
        ]))
        .into()
    }

    /// Server Template: what a template copies, then Generate Template, or
    /// the template's link with Sync Template and Delete Template.
    pub(super) fn template_page(
        self,
        core: &'a ServerSettings,
        page: &'a TemplatePage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let lines = |title, good: bool, items: [&'static str; 3]| {
            let mut lines =
                column![text(tr(title)).size(14).font(MEDIUM).color(theme.text)].spacing(form::GAP);
            for item in items {
                lines = lines.push(
                    row![
                        self.verdict(good, 20.0),
                        text(tr(item)).size(14).color(theme.secondary)
                    ]
                    .spacing(form::GAP)
                    .align_y(Alignment::Center),
                );
            }
            Element::<'a, Message>::from(lines)
        };
        let raised = theme.raised;
        let mut parts = vec![
            form::headline(theme, tr("Server Template")),
            form::note_in(
                tr(
                    "A server template is an easy way to share your server setup and help anyone create a server instantly.",
                ),
                theme.secondary,
            ),
            form::note_in(
                tr(
                    "When someone uses your server template link, they create a new server pre-filled with the same channels, roles, permissions, and settings as yours.",
                ),
                theme.secondary,
            ),
            container(form::halves(
                lines(
                    "Templates will copy:",
                    true,
                    [
                        "Channels and channel topics",
                        "Roles and permissions",
                        "Default server settings",
                    ],
                ),
                lines(
                    "Templates will not copy:",
                    false,
                    [
                        "Messages or any content",
                        "Members or bots",
                        "Your server icon, Boosts, or other perks",
                    ],
                ),
            ))
            .padding(form::GAP)
            .style(move |_| rounded(raised, 8))
            .into(),
            form::rule(theme),
        ];
        if let (Some(template), Some(link)) = (&page.template, page.link()) {
            let synced = clock::date(template.updated_ms / 1000)
                .map(|day| day.format("%B %-d, %Y").to_string())
                .unwrap_or_default();
            let used = t(match template.usage_count {
                0 => "Be the first to use this!".to_owned(),
                1 => "1 person used this template".to_owned(),
                count => format!("{count} people used this template"),
            });
            let (sunken, edge) = (theme.sunken, theme.wash(controls::INPUT_EDGE));
            let copied = self.s.copied.as_deref() == Some(link.as_str());
            let (label, kind) = if copied {
                (tr("Copied!"), Kind::Success)
            } else {
                (tr("Copy"), Kind::Primary)
            };
            // The link in a field's box, its button at the end.
            let field = container(form::beside(
                text(link.clone())
                    .size(16)
                    .color(theme.text)
                    .wrapping(text::Wrapping::None),
                action(theme, label, kind, Some(message(Settings::CopyEmbed(link)))).small(),
            ))
            .padding([6, 12])
            .width(Length::Fill)
            .clip(true)
            .style(move |_| outlined(sunken, edge, controls::INPUT_RADIUS));
            parts.push(form::group([
                form::label(theme, tr("Template Link")),
                field.into(),
                form::note(theme, used),
            ]));
            if template.dirty {
                parts.push(self.notice(
                    Icon::TriangleAlert,
                    theme.idle,
                    column![
                        form::note_in(
                            tr("You have unsynced changes. Update the channels, roles, and permissions in your template by syncing."),
                            theme.text,
                        ),
                        form::note(theme, t(format!("Last sync: {synced}"))),
                    ]
                    .spacing(4),
                ));
            } else {
                parts.push(
                    row![
                        self.verdict(true, 20.0),
                        form::note(theme, tr("Your template is up to date with your server."),),
                    ]
                    .spacing(form::TIGHT)
                    .align_y(Alignment::Center)
                    .into(),
                );
            }
        }
        parts.extend([
            form::group([
                row![
                    form::label(theme, tr("Template Title")),
                    text("*").size(16).font(MEDIUM).color(theme.danger_text),
                ]
                .spacing(4)
                .into(),
                form::entry(
                    theme,
                    "template-title",
                    tr("Who is this server for? E.g. School Club, Artists' Community"),
                    &page.name,
                )
                .on_input_maybe(
                    ready.then_some(|text: String| community(CommunityInput::TemplateName(text))),
                )
                .into(),
            ]),
            form::group([
                form::label(theme, tr("Template Description")),
                form::entry(
                    theme,
                    "template-description",
                    tr("What can people do in this server?"),
                    &page.description,
                )
                .on_input_maybe(
                    ready.then_some(|text: String| {
                        community(CommunityInput::TemplateDescription(text))
                    }),
                )
                .into(),
            ]),
        ]);
        let save = ready && page.may_save();
        let buttons: Element<'a, Message> = match &page.template {
            None => row![action(
                theme,
                tr("Generate Template"),
                Kind::Primary,
                save.then(|| community(CommunityInput::TemplateSave))
            )]
            .into(),
            Some(template) => {
                let mut line = row![].spacing(form::TIGHT).align_y(Alignment::Center);
                // Only while there's something to sync.
                if template.dirty {
                    line = line.push(action(
                        theme,
                        tr("Sync Template"),
                        Kind::Primary,
                        ready.then(|| community(CommunityInput::TemplateSync)),
                    ));
                }
                if page.edited() {
                    line = line.push(action(
                        theme,
                        tr("Save Changes"),
                        Kind::Plain,
                        save.then(|| community(CommunityInput::TemplateSave)),
                    ));
                }
                line.push(Space::new().width(Length::Fill))
                    .push(action(
                        theme,
                        tr("Delete Template"),
                        Kind::Danger,
                        ready.then(|| community(CommunityInput::TemplateDelete)),
                    ))
                    .into()
            }
        };
        parts.push(buttons);
        form::page(parts)
    }

    /// Delete Template's question.
    pub(super) fn template_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a TemplatePage,
    ) -> Option<Element<'a, Message>> {
        if !page.deleting {
            return None;
        }
        Some(self.asked(
            core,
            (
                "Delete Template",
                "Are you sure you want to delete your template? This will prevent anyone with the link from using it.",
            ),
            CommunityInput::TemplateCancel,
            ("Delete Template", CommunityInput::TemplateConfirm),
        ))
    }
}
