//! AutoMod, as Discord lays it out: under Members and Content, each kind of
//! rule as a card. One the server has none of says what it does, with what
//! it would do in pills and Set Up or Create; a rule shows its name, how many words it has, what it
//! does, its switch (saved at once) and More, with Edit Rule and Delete
//! Rule, which asks first. A press on a card opens its form in its place:
//! the name, what sets it off, its response, and the roles and channels it
//! leaves alone, each picked from a list. The form's lists are texts
//! several lines high, which the screen keeps ([`Local`]) while the form is
//! open.

use std::cell::Cell;

use backcord_core::{
    application::{
        AUTOMOD_PRESETS, AUTOMOD_TIMEOUTS, AutomodForm, AutomodInput, AutomodPage, AutomodText,
        ListedKind, ServerSettings,
    },
    chat::{AutomodAction, AutomodKind, AutomodRule, Permission},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Point,
    widget::{button, column, container, mouse_area, rich_text, row, span, text, text::Span},
};

use super::{Drop, Event, Screen, View, message};
use crate::{
    app::Message,
    controls::{self, Check, Item, Kind, action},
    dialog,
    field::{self, Draft},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{hex, rounded},
    widgets::press::{self, Role, key_button},
};

/// The form's texts several lines high.
const KEYWORDS: &str = "automod-keywords";
const REGEX: &str = "automod-regex";
const ALLOWED: &str = "automod-allowed";
/// Delete's question's width, a rule's More menu's, its button.
const CONFIRM: f32 = 440.0;
const MORE: f32 = 188.0;
const MORE_BUTTON: f32 = 32.0;
/// A step's number, and the disc between two steps.
const STEP: f32 = 24.0;
/// The mention limit's field, and the most it takes.
const LIMIT: f32 = 56.0;
const MOST_MENTIONS: u32 = 50;
/// The row that adds another rule.
const ADD_ROW: f32 = 60.0;
/// Discord's page about AutoMod, which Learn More opens.
const HELP: &str = "https://support.discord.com/hc/articles/4421269296535";
/// The kinds under each heading, in Discord's order.
const GROUPS: [(&str, &[AutomodKind]); 2] = [
    ("Members", &[AutomodKind::MemberProfile]),
    (
        "Content",
        &[
            AutomodKind::MentionSpam,
            AutomodKind::Spam,
            AutomodKind::Preset,
            AutomodKind::Keyword,
        ],
    ),
];

/// How long a timeout is: the list's words for it, or for a length set
/// elsewhere, its whole hours, minutes or seconds.
fn timeout_words(seconds: u32) -> String {
    let known = AUTOMOD_TIMEOUTS.iter().find(|(long, _)| *long == seconds);
    if let Some((_, words)) = known {
        return tr(words).to_owned();
    }
    t(if seconds.is_multiple_of(3600) {
        format!("{} hours", seconds / 3600)
    } else if seconds.is_multiple_of(60) {
        format!("{} minutes", seconds / 60)
    } else {
        format!("{seconds} seconds")
    })
}

/// The form's lists as they're typed, while a rule's form is open.
#[derive(Default)]
pub struct Local {
    keywords: Draft,
    regex: Draft,
    allowed: Draft,
    /// Whether the regex patterns and the allowed words show: those with
    /// something in them as the form opens, until folded or unfolded.
    regex_open: Cell<Option<bool>>,
    allowed_open: Cell<Option<bool>>,
}

/// Which of the form's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Keywords,
    Regex,
    Allowed,
}

impl Area {
    pub fn text(self) -> AutomodText {
        match self {
            Self::Keywords => AutomodText::Keywords,
            Self::Regex => AutomodText::Regex,
            Self::Allowed => AutomodText::Allowed,
        }
    }
}

impl Local {
    /// The lists follow the form, as when it opens on a rule.
    pub fn sync(&self, form: Option<&AutomodForm>) {
        let (keywords, regex, allowed) = form.map_or(("", "", ""), |form| {
            (
                form.keywords.as_str(),
                form.regex.as_str(),
                form.allowed.as_str(),
            )
        });
        for (draft, text) in [
            (&self.keywords, keywords),
            (&self.regex, regex),
            (&self.allowed, allowed),
        ] {
            if draft.text() != text {
                draft.reset(text);
            }
        }
        for (open, text) in [(&self.regex_open, regex), (&self.allowed_open, allowed)] {
            if form.is_none() {
                open.set(None);
            } else if open.get().is_none() {
                open.set(Some(!text.is_empty()));
            }
        }
    }

    /// Whether one of the form's lists shows.
    fn unfolded(&self, area: Area) -> bool {
        match area {
            Area::Keywords => true,
            Area::Regex => self.regex_open.get() == Some(true),
            Area::Allowed => self.allowed_open.get() == Some(true),
        }
    }

    /// Shows or hides one of the form's optional lists.
    pub fn fold(&self, area: Area) {
        let open = match area {
            Area::Keywords => return,
            Area::Regex => &self.regex_open,
            Area::Allowed => &self.allowed_open,
        };
        open.set(Some(open.get() != Some(true)));
    }
}

fn automod(input: AutomodInput) -> Message {
    message(Event::Automod(input))
}

/// What a kind of rule does, on its card before the server has one.
fn about(kind: AutomodKind) -> &'static str {
    match kind {
        AutomodKind::Keyword => {
            "Create your own filter to block specific language from your server."
        }
        AutomodKind::Preset => {
            "Flag messages that contain profanity and more. (Support for English only)"
        }
        AutomodKind::Spam => {
            "Monitor messages, Forum posts, and threads for potentially spammy content or activity. (Support for English only)"
        }
        AutomodKind::MentionSpam => "Block messages with an excessive # of role and user mentions",
        AutomodKind::MemberProfile => "Block specific language in your member's usernames.",
        AutomodKind::Other(_) => "",
    }
}

fn icon(kind: AutomodKind) -> Icon {
    match kind {
        AutomodKind::Keyword => Icon::ListPlus,
        AutomodKind::Preset => Icon::Lines,
        AutomodKind::Spam | AutomodKind::MemberProfile => Icon::Smile,
        AutomodKind::MentionSpam => Icon::AtSign,
        AutomodKind::Other(_) => Icon::Robot,
    }
}

/// A channel's icon, by its kind.
fn channel_icon(kind: ListedKind) -> Icon {
    match kind {
        ListedKind::Text => Icon::Hash,
        ListedKind::Announcement => Icon::Announcement,
        ListedKind::Forum => Icon::Forum,
        ListedKind::Media => Icon::Media,
        ListedKind::Voice => Icon::Voice,
        ListedKind::Stage => Icon::Stage,
    }
}

/// How many words and patterns a rule has, after its name.
fn counted(rule: &AutomodRule) -> Option<String> {
    let (words, patterns) = (rule.keywords.len(), rule.regex.len());
    let plural = if words == 1 { "" } else { "s" };
    match (words, patterns) {
        (0, 0) => None,
        (_, 0) => Some(t(format!("({words} word{plural})"))),
        (_, 1) => Some(t(format!("({words} word{plural}, 1 regex)"))),
        _ => Some(t(format!("({words} word{plural}, {patterns} regexes)"))),
    }
}

/// A step of the form: its number on a disc, and what it asks.
fn step<'a>(theme: &crate::theme::Theme, number: &'a str, ask: &'a str) -> Element<'a, Message> {
    let ground = theme.wash(0.08);
    row![
        container(text(number).size(12).font(BOLD).color(theme.text))
            .center(STEP)
            .style(move |_| rounded(ground, STEP / 2.0)),
        text(ask).size(14).font(SEMIBOLD).color(theme.text),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

impl<'a> View<'a> {
    /// AutoMod: each kind's rules, or its card to set one up, the open form
    /// in its rule's place.
    pub(super) fn automod_page(
        self,
        core: &'a ServerSettings,
        page: &'a AutomodPage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::headline(theme, tr("AutoMod")), self.automod_about()];
        if let Some(error) = &page.error {
            parts.push(form::error(theme, t(error)).into());
        }
        for (heading, kinds) in GROUPS {
            let mut group = vec![text(tr(heading)).size(18).color(theme.text).into()];
            for &kind in kinds {
                self.automod_kind(core, page, screen, kind, &mut group);
            }
            parts.push(form::group(group));
        }
        // Those only Discord's app sets up.
        let others = page.rules.iter().filter(|rule| rule.kind.limit() == 0);
        parts.extend(others.map(|rule| self.automod_rule(core, page, screen, rule)));
        form::page(parts)
    }

    /// What AutoMod is for, and Learn More, which opens Discord's page on it.
    fn automod_about(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let spans: Vec<Span<'a, (), iced::Font>> = vec![
            span(tr(
                "Give your mods a break while keeping your server safe! Set up filters to moderate content and automate a custom response when they’re found, and AutoMod will make it happen.",
            ))
            .color(theme.muted),
            span(" "),
            span(tr("Learn More")).color(theme.link).link(()),
        ];
        rich_text(spans)
            .size(14)
            .width(Length::Fill)
            .on_link_click(|()| Message::Link(HELP.to_owned(), Point::ORIGIN))
            .into()
    }

    /// A kind's cards: its rules, then a new one's form or what opens it,
    /// while the server may still add one.
    fn automod_kind(
        self,
        core: &'a ServerSettings,
        page: &'a AutomodPage,
        screen: &'a Screen,
        kind: AutomodKind,
        cards: &mut Vec<Element<'a, Message>>,
    ) {
        let theme = self.cx.look.theme;
        let count = page.count(kind);
        let rules = page.rules.iter().filter(|rule| rule.kind == kind);
        cards.extend(rules.map(|rule| self.automod_rule(core, page, screen, rule)));
        if let Some(form) = page
            .form
            .as_deref()
            .filter(|form| form.editing.is_none() && form.kind == kind)
        {
            cards.push(self.automod_form(core, form, screen));
            return;
        }
        if count >= kind.limit() {
            return;
        }
        let open = page
            .form
            .is_none()
            .then(|| automod(AutomodInput::Kind(kind)));
        cards.push(if count == 0 {
            let words = column![
                text(tr(kind.words()))
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text),
                form::note(theme, tr(about(kind))),
                self.automod_chips(core, &AutomodForm::new(kind).rule().actions),
            ]
            .spacing(form::TIGHT);
            let label = if kind == AutomodKind::Keyword {
                tr("Create")
            } else {
                tr("Set Up")
            };
            self.automod_card(
                row![
                    self.cx.look.glyph(icon(kind), 24, theme.secondary),
                    form::beside(words, action(theme, label, Kind::Primary, open).small()),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
        } else {
            let words = t(format!("Create {}", tr(kind.words())));
            let face = button(
                row![
                    self.cx.look.glyph(Icon::Plus, 20, theme.link),
                    text(words.clone())
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.link),
                ]
                .spacing(12)
                .height(Length::Fill)
                .align_y(Alignment::Center),
            )
            .padding([0, 16])
            .width(Length::Fill)
            .height(ADD_ROW)
            .on_press_maybe(open.clone())
            .style(controls::outlined_lit_style(
                theme.wash(0.02),
                theme.wash(0.05),
                theme.line,
                theme.line,
                8.0,
            ));
            key_button(words, theme.accent, 8.0, open, face)
        });
    }

    /// The ground a kind, a rule or its form is on.
    fn automod_card(self, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, edge) = (theme.wash(0.02), theme.line);
        container(body)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: crate::style::edge(edge, 8.0),
                ..Default::default()
            })
            .into()
    }

    /// A rule: its name, what it does, its switch and More; or its form,
    /// while it's open.
    fn automod_rule(
        self,
        core: &'a ServerSettings,
        page: &'a AutomodPage,
        screen: &'a Screen,
        rule: &'a AutomodRule,
    ) -> Element<'a, Message> {
        if let Some(form) = page
            .form
            .as_deref()
            .filter(|form| form.editing.as_ref() == Some(&rule.id))
        {
            return self.automod_form(core, form, screen);
        }
        let look = self.cx.look;
        let theme = look.theme;
        let free = page.sending.is_none() && page.form.is_none();
        let editable = rule.kind.limit() > 0;
        let mut name = row![
            crate::elide::elide(rule.name.as_str())
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(4);
        if let Some(count) = counted(rule) {
            name = name.push(
                text(count)
                    .size(16)
                    .color(theme.secondary)
                    .wrapping(text::Wrapping::None),
            );
        }
        let edits = (free && editable).then(|| automod(AutomodInput::Edit(rule.id.clone())));
        let face = button(
            row![
                look.glyph(icon(rule.kind), 24, theme.secondary),
                column![
                    container(name).width(Length::Fill).clip(true),
                    self.automod_chips(core, &rule.actions),
                ]
                .spacing(form::TIGHT),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .on_press_maybe(edits.clone())
        .style(|_, _| button::Style::default());
        let face = key_button(rule.name.as_str(), theme.accent, 4.0, edits, face);
        let menu = automod(AutomodInput::Menu(rule.id.clone()));
        let open = page.menu.as_ref() == Some(&rule.id);
        let more = look
            .icon_button(
                Icon::EllipsisVertical,
                // Its tip would cover the menu it opens.
                if open { "" } else { tr("More") },
                (open || free).then(|| menu.clone()),
            )
            .size(MORE_BUTTON, 20);
        let more = Popover::new(
            more,
            open.then(|| self.automod_menu(core, rule, editable)),
            Side::Below,
        )
        .width(Width::Own(MORE))
        .right()
        .gap(4.0)
        .outside(menu.clone());
        let card = self.automod_card(
            row![
                face,
                form::toggle(
                    theme,
                    rule.enabled,
                    free.then(|| automod(AutomodInput::Enable(rule.id.clone()))),
                ),
                more,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
        if !(free || open) {
            return card;
        }
        // A right click anywhere on it opens More too.
        mouse_area(card).on_right_press(menu).into()
    }

    /// What a rule does, or would, in its pills.
    fn automod_chips(
        self,
        core: &'a ServerSettings,
        actions: &[AutomodAction],
    ) -> Element<'a, Message> {
        let chips: Vec<_> = actions
            .iter()
            .filter_map(|done| self.automod_chip(core, done))
            .collect();
        form::buttons(chips)
    }

    /// A rule's More menu. A Community server keeps its mention spam rule.
    fn automod_menu(
        self,
        core: &'a ServerSettings,
        rule: &'a AutomodRule,
        editable: bool,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let kept =
            rule.kind == AutomodKind::MentionSpam && self.cx.app.community_server(&core.server);
        let item = |label: &'static str, danger: bool, press: AutomodInput| {
            look.choice_item(
                Item {
                    label: tr(label).into(),
                    icon: None,
                    danger,
                    slot: false,
                    disabled: danger && kept,
                    subtitle: None,
                    check: Check::None,
                    picture: None,
                },
                crate::widgets::press::Role::Option { chosen: false },
                automod(press),
            )
        };
        let id = &rule.id;
        let mut rows = column![];
        if editable {
            rows = rows.push(item("Edit Rule", false, AutomodInput::Edit(id.clone())));
        }
        rows = rows.push(item("Delete Rule", true, AutomodInput::Delete(id.clone())));
        if kept {
            rows = rows.push(
                container(form::note(
                    look.theme,
                    tr("The Mention Spam AutoMod rule cannot be deleted from community servers. Please disable the rule instead."),
                ))
                .padding(8),
            );
        }
        iced::widget::opaque(
            container(rows)
                .padding(6)
                .width(MORE)
                .style(controls::menu_panel(look.theme)),
        )
    }

    /// What a rule does, on its card: a small pill, with the channel or how
    /// long.
    fn automod_chip(
        self,
        core: &'a ServerSettings,
        done: &AutomodAction,
    ) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let (icon, words, detail) = match done {
            AutomodAction::Block { .. } => (Icon::CircleX, tr("block message"), None),
            AutomodAction::Alert { channel } => {
                let channels = self.cx.app.settings_channels(&core.server, false);
                let name = channels.into_iter().find(|(id, _)| id == channel);
                (Icon::Hash, tr("send alert"), name.map(|(_, name)| name))
            }
            AutomodAction::Timeout { seconds } => (
                Icon::ClockAlert,
                tr("timeout member"),
                Some(timeout_words(*seconds)),
            ),
            AutomodAction::BlockInteraction => {
                (Icon::MessageX, tr("block member interactions"), None)
            }
            AutomodAction::Other { .. } => return None,
        };
        let ground = theme.wash(0.08);
        Some(
            container(
                row![
                    self.cx.look.glyph(icon, 14, theme.muted),
                    text(words).size(12).font(MEDIUM).color(theme.text),
                ]
                .push(detail.map(|detail| text(detail).size(12).font(MEDIUM).color(theme.muted)))
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .style(move |_| rounded(ground, 12))
            .into(),
        )
    }

    /// A rule's form in its card: its name, what sets it off for its kind,
    /// its response, then why it can't be saved yet and Save Rule.
    fn automod_form(
        self,
        core: &'a ServerSettings,
        rule: &'a AutomodForm,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let kind = rule.kind;
        let ready = !rule.saving;
        let write = |field: AutomodText| {
            ready.then_some(move |text: String| automod(AutomodInput::Write(field, text)))
        };
        let mut parts = vec![
            form::group([
                form::label(theme, tr("Rule Name")),
                form::entry(theme, "automod-name", tr("Enter a rule name"), &rule.name)
                    .on_input_maybe(write(AutomodText::Name))
                    .into(),
            ]),
            form::rule(theme),
            step(
                theme,
                "1",
                match kind {
                    AutomodKind::Preset => tr("Select the type of language"),
                    AutomodKind::MentionSpam => tr("Configure limits"),
                    AutomodKind::Spam => tr("If message is suspected of being spam..."),
                    _ => tr("Choose your words"),
                },
            ),
        ];
        if kind.has_keywords() {
            parts.push(form::group([
                self.automod_area(
                    rule,
                    screen,
                    Area::Keywords,
                    tr("Enter 1 or more words or phrases"),
                    ready,
                ),
                form::note(
                    theme,
                    tr("Separate words or phrases with a comma (dog, cat, tiger) or new line. For each word, use * at the beginning, end, or both for partial matching."),
                ),
            ]));
            parts.push(self.automod_fold(
                tr("Use regex patterns for advanced matching (optional)"),
                Area::Regex,
                screen,
                || {
                    form::group([
                        self.automod_area(rule, screen, Area::Regex, "", ready),
                        form::note(
                            theme,
                            tr("Use a new line for each regex pattern. Case-insensitive and global flags are applied by default (and other flags are not supported)."),
                        ),
                    ])
                },
            ));
        }
        if kind == AutomodKind::Preset {
            parts.push(form::group(AUTOMOD_PRESETS.iter().map(|(preset, name)| {
                self.automod_choice(
                    None,
                    tr(name),
                    match preset {
                        1 => tr("Extreme forms of swearing or cursing"),
                        2 => tr("Terms that refer to sexually explicit behavior or activity"),
                        _ => tr("Personally insulting terms and terms that may be considered hate speech"),
                    },
                    rule.presets.contains(preset),
                    ready.then(|| automod(AutomodInput::Preset(*preset))),
                    vec![],
                )
            })));
        }
        if kind.allowed_limit().is_some() {
            parts.push(self.automod_fold(
                tr("Allow words and phrases (optional)"),
                Area::Allowed,
                screen,
                || {
                    form::group([
                        self.automod_area(rule, screen, Area::Allowed, "", ready),
                        form::note(
                            theme,
                            tr("Add words or phrases members are allowed to use, separated by a comma (cat, happy puppy, *cookie*)"),
                        ),
                    ])
                },
            ));
        }
        if kind == AutomodKind::MentionSpam {
            parts.push(self.automod_mentions(rule));
            parts.push(self.automod_choice(
                Some(Icon::ShieldUser),
                tr("Enable mention raid detection"),
                tr("Allow automatic detection of mention raids in the server."),
                rule.raid_protection,
                ready.then(|| automod(AutomodInput::RaidProtection)),
                vec![],
            ));
        }
        parts.push(self.automod_between(Icon::ArrowDown));
        parts.push(step(theme, "2", tr("Choose a response")));
        parts.push(form::group(self.automod_actions(core, rule, screen)));
        parts.push(self.automod_between(Icon::X));
        parts.push(step(
            theme,
            "3",
            if kind == AutomodKind::MemberProfile {
                tr("Allow certain roles (optional)")
            } else {
                tr("Allow certain roles or channels (optional)")
            },
        ));
        parts.push(form::note(
            theme,
            tr("Pssst — members with Admin and Manage Server permissions are always excluded from filter rules."),
        ));
        parts.push(form::group(self.automod_exemptions(core, rule, screen)));
        let problem = rule.problem();
        if let Some(problem) = problem {
            parts.push(form::error(theme, tr(problem)).into());
        }
        if let Some(error) = &rule.error {
            parts.push(form::error(theme, t(error)).into());
        }
        parts.push(form::buttons([
            action(
                theme,
                tr("Cancel"),
                Kind::Plain,
                ready.then(|| automod(AutomodInput::Cancel)),
            )
            .into(),
            action(
                theme,
                if ready {
                    tr("Save Rule")
                } else {
                    tr("Saving...")
                },
                Kind::Primary,
                (ready && problem.is_none()).then(|| automod(AutomodInput::Save)),
            )
            .into(),
        ]));
        self.automod_card(form::page(parts))
    }

    /// The line between two steps, with an icon on a disc in its middle: what
    /// follows, or what's left out.
    fn automod_between(self, icon: Icon) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ground = theme.wash(0.08);
        row![
            form::rule(theme),
            container(look.glyph(icon, 14, theme.secondary))
                .center(STEP)
                .style(move |_| rounded(ground, STEP / 2.0)),
            form::rule(theme),
        ]
        .align_y(Alignment::Center)
        .into()
    }

    /// One of the form's optional lists under its name, which folds it.
    fn automod_fold(
        self,
        title: &'a str,
        area: Area,
        screen: &'a Screen,
        body: impl FnOnce() -> Element<'a, Message>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let open = screen.automod.unfolded(area);
        let head = button(
            row![
                text(title)
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text)
                    .width(Length::Fill),
                look.glyph(
                    if open {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    18,
                    theme.secondary
                ),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        )
        .padding([4, 0])
        .width(Length::Fill)
        .on_press(message(Event::AutomodFold(area)))
        .style(|_, _| button::Style::default());
        let fold = Some(message(Event::AutomodFold(area)));
        let head = key_button(title, theme.accent, 4.0, fold, head);
        column![head]
            .push(open.then(body))
            .spacing(form::TIGHT)
            .into()
    }

    /// How many people and roles a message may mention, with a button to
    /// lower it and one to raise it.
    fn automod_mentions(self, rule: &'a AutomodForm) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let ready = !rule.saving;
        let write = |limit: String| automod(AutomodInput::Write(AutomodText::MentionLimit, limit));
        let limit = rule.mention_limit.trim().parse::<u32>().unwrap_or(0);
        let lower = (ready && limit > 1).then(|| write((limit - 1).min(MOST_MENTIONS).to_string()));
        let raise = (ready && limit < MOST_MENTIONS).then(|| write((limit + 1).to_string()));
        let ground = theme.wash(0.04);
        container(
            row![
                look.glyph(Icon::AtSign, 24, theme.muted),
                column![
                    text(tr("Unique mentions (role + user) per message"))
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    text(tr("Limit the number of unique mentions in each message."))
                        .size(12)
                        .color(theme.secondary),
                ]
                .spacing(2)
                .width(Length::Fill),
                look.icon_button(Icon::Minus, tr("Lower"), lower)
                    .size(MORE_BUTTON, 16),
                form::entry(theme, "automod-mentions", "", &rule.mention_limit)
                    .on_input_maybe(ready.then_some(write))
                    .width(LIMIT)
                    .align_x(Alignment::Center),
                look.icon_button(Icon::CirclePlus, tr("Raise"), raise)
                    .size(MORE_BUTTON, 16),
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| rounded(ground, 8))
        .into()
    }

    /// The form's responses, as far as its kind allows them: block the
    /// message (with what its author is told), alert a channel, time the
    /// member out, or block their interactions, which can't be left out.
    fn automod_actions(
        self,
        core: &'a ServerSettings,
        rule: &'a AutomodForm,
        screen: &'a Screen,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let kind = rule.kind;
        let ready = !rule.saving;
        let press = |input: AutomodInput| ready.then(|| automod(input));
        let mut actions = vec![];
        if kind == AutomodKind::MemberProfile {
            actions.push(self.automod_choice(
                Some(Icon::MessageX),
                tr("Block member interactions"),
                tr("Prevents a member from using text, voice, or other interactions."),
                true,
                None,
                vec![],
            ));
        }
        if kind.blocks_messages() {
            let told: Option<Element<'a, Message>> = rule.block.then(|| {
                form::entry(
                    theme,
                    "automod-message",
                    tr("What the author is told (optional)"),
                    &rule.block_message,
                )
                .on_input_maybe(ready.then_some(|text: String| {
                    automod(AutomodInput::Write(AutomodText::BlockMessage, text))
                }))
                .into()
            });
            actions.push(self.automod_choice(
                Some(Icon::CircleX),
                tr("Block message"),
                if rule.block {
                    tr("A custom error message can be shown to members.")
                } else {
                    match kind {
                        AutomodKind::MentionSpam => {
                            tr("Block messages with an excessive # of unique mentions.")
                        }
                        AutomodKind::Spam => {
                            tr("Block messages with spam-like content from being posted.")
                        }
                        _ => tr("Block messages containing these words from being posted."),
                    }
                },
                rule.block,
                press(AutomodInput::Block),
                told.into_iter().collect(),
            ));
        }
        let channel = rule.alert.then(|| {
            let channels = self.cx.app.settings_channels(&core.server, false);
            let current = rule
                .alert_channel
                .as_ref()
                .and_then(|chosen| channels.iter().position(|(id, _)| id == chosen));
            let (ids, names): (Vec<String>, Vec<String>) = channels.into_iter().unzip();
            let marks = vec![Some(form::Mark::Icon(Icon::Hash)); names.len()];
            let picker = form::dropdown(
                names,
                current,
                screen.open == Some(Drop::AutomodAlert),
                message(Event::Drop(Drop::AutomodAlert)),
                move |index| {
                    automod(AutomodInput::AlertChannel(
                        ids.get(index).cloned().unwrap_or_default(),
                    ))
                },
            )
            .marks(marks)
            .enabled(ready);
            if current.is_none() {
                picker.face(
                    tr(if rule.alert_channel.is_some() {
                        "Unknown channel"
                    } else {
                        "Select a channel"
                    })
                    .to_owned(),
                )
            } else {
                picker
            }
            .view(self.cx.look)
        });
        actions.push(self.automod_choice(
            Some(Icon::Hash),
            tr("Send alert"),
            tr("Sends an alert containing the flagged message to a chosen channel."),
            rule.alert,
            press(AutomodInput::Alert),
            channel.into_iter().collect(),
        ));
        if kind.times_out() {
            // Discord takes a timeout only from someone who may time
            // members out; one already on can still be taken off.
            let may = self.cx.app.may(&core.server, Permission::Moderate);
            let long = rule.timeout.then(|| {
                let mut words: Vec<String> = AUTOMOD_TIMEOUTS
                    .iter()
                    .map(|(_, words)| tr(words).to_owned())
                    .collect();
                let set = rule.timeout_seconds;
                let known = AUTOMOD_TIMEOUTS
                    .iter()
                    .position(|(seconds, _)| *seconds == set);
                // A length set elsewhere that the list hasn't shows too, last.
                let current = known.unwrap_or(words.len());
                if known.is_none() {
                    words.push(timeout_words(set));
                }
                form::dropdown(
                    words,
                    Some(current),
                    screen.open == Some(Drop::AutomodTimeout),
                    message(Event::Drop(Drop::AutomodTimeout)),
                    move |index| {
                        automod(AutomodInput::TimeoutFor(
                            AUTOMOD_TIMEOUTS
                                .get(index)
                                .map_or(set, |(seconds, _)| *seconds),
                        ))
                    },
                )
                .enabled(ready)
                .view(self.cx.look)
            });
            actions.push(self.automod_choice(
                Some(Icon::ClockAlert),
                tr("Timeout member"),
                if !rule.timeout && !may {
                    tr("You need the Timeout Members permission to choose this.")
                } else if !rule.timeout {
                    tr("Temporarily disables a member's ability to send messages or join voice channels.")
                } else if kind == AutomodKind::MentionSpam {
                    tr("Members who exceed your set mention limit will be timed out for:")
                } else {
                    tr("Members who use blocked words will be timed out for:")
                },
                rule.timeout,
                press(AutomodInput::Timeout).filter(|_| may || rule.timeout),
                long.into_iter().collect(),
            ));
        }
        actions
    }

    /// The roles and channels the rule leaves alone, as Discord's "Allow
    /// certain roles or channels": a list of each, ticked, and those picked,
    /// each going at a press. A Member Profile rule has roles alone.
    fn automod_exemptions(
        self,
        core: &'a ServerSettings,
        rule: &'a AutomodForm,
        screen: &'a Screen,
    ) -> Vec<Element<'a, Message>> {
        let look = self.cx.look;
        let theme = look.theme;
        let ready = !rule.saving;
        let roles = self.cx.app.server_roles(&core.server);
        let ink = |colour: Option<u32>| colour.map_or(theme.secondary, hex);
        let role_ids: Vec<String> = roles.iter().map(|role| role.id.clone()).collect();
        let role_picks = form::dropdown(
            roles.iter().map(|role| role.name.clone()).collect(),
            None,
            screen.open == Some(Drop::AutomodRoles),
            message(Event::Drop(Drop::AutomodRoles)),
            move |index| {
                automod(AutomodInput::ExemptRole(
                    role_ids.get(index).cloned().unwrap_or_default(),
                ))
            },
        )
        .marks(
            roles
                .iter()
                .map(|role| Some(form::Mark::Dot(ink(role.color)))),
        )
        .ticks(
            roles
                .iter()
                .map(|role| rule.exempt_roles.contains(&role.id))
                .collect(),
        )
        .face(t(format!("Roles ({})", rule.exempt_roles.len())))
        .enabled(ready)
        .view(look);
        let mut picked: Vec<Element<'a, Message>> = rule
            .exempt_roles
            .iter()
            .filter_map(|id| roles.iter().find(|role| role.id == *id))
            .map(|role| {
                let colour: Color = ink(role.color);
                self.automod_picked(
                    controls::bar(colour, 10, 10)
                        .style(move |_| rounded(colour, 5))
                        .into(),
                    role.name.clone(),
                    ready.then(|| automod(AutomodInput::ExemptRole(role.id.clone()))),
                )
            })
            .collect();
        let mut parts = vec![];
        if rule.kind == AutomodKind::MemberProfile {
            parts.push(role_picks);
        } else {
            let channels = self.cx.app.settings_kinds(&core.server);
            let channel_ids: Vec<String> = channels.iter().map(|(id, _, _)| id.clone()).collect();
            let channel_picks = form::dropdown(
                channels.iter().map(|(_, name, _)| name.clone()).collect(),
                None,
                screen.open == Some(Drop::AutomodChannels),
                message(Event::Drop(Drop::AutomodChannels)),
                move |index| {
                    automod(AutomodInput::ExemptChannel(
                        channel_ids.get(index).cloned().unwrap_or_default(),
                    ))
                },
            )
            .marks(
                channels
                    .iter()
                    .map(|(_, _, kind)| Some(form::Mark::Icon(channel_icon(*kind)))),
            )
            .ticks(
                channels
                    .iter()
                    .map(|(id, _, _)| rule.exempt_channels.contains(id))
                    .collect(),
            )
            .face(t(format!("Channels ({})", rule.exempt_channels.len())))
            .enabled(ready)
            .view(look);
            parts.push(form::halves(role_picks, channel_picks));
            picked.extend(
                rule.exempt_channels
                    .iter()
                    .filter_map(|id| channels.iter().find(|(known, _, _)| known == id))
                    .map(|(id, name, kind)| {
                        self.automod_picked(
                            look.glyph(channel_icon(*kind), 14, theme.secondary).into(),
                            name.clone(),
                            ready.then(|| automod(AutomodInput::ExemptChannel(id.clone()))),
                        )
                    }),
            );
        }
        if !picked.is_empty() {
            parts.push(form::buttons(picked));
        }
        parts
    }

    /// A role or a channel picked, in a pill: its mark, its name, and an X;
    /// a press takes it back.
    fn automod_picked(
        self,
        mark: Element<'a, Message>,
        name: String,
        remove: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let pill = button(
            row![
                mark,
                text(name.clone()).size(12).font(MEDIUM).color(theme.text),
                self.cx.look.glyph(Icon::X, 12, theme.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .on_press_maybe(remove.clone())
        .style(controls::lit_style(
            Some(theme.wash(0.08)),
            theme.wash(0.14),
            12.0,
        ));
        key_button(name, theme.accent, 12.0, remove, pill)
    }

    /// One of the form's lists, with how many more it may have.
    fn automod_area(
        self,
        rule: &'a AutomodForm,
        screen: &'a Screen,
        area: Area,
        placeholder: &'a str,
        enabled: bool,
    ) -> Element<'a, Message> {
        let local = &screen.automod;
        let (draft, id) = match area {
            Area::Keywords => (&local.keywords, KEYWORDS),
            Area::Regex => (&local.regex, REGEX),
            Area::Allowed => (&local.allowed, ALLOWED),
        };
        let on: fn(field::Event) -> Message = match area {
            Area::Keywords => |event| message(Event::AutomodArea(Area::Keywords, event)),
            Area::Regex => |event| message(Event::AutomodArea(Area::Regex, event)),
            Area::Allowed => |event| message(Event::AutomodArea(Area::Allowed, event)),
        };
        form::area(
            self.cx.look.theme,
            draft,
            id,
            placeholder,
            rule.left(area.text()),
            enabled,
            on,
        )
    }

    /// A box to tick on its card: an icon, its label with what it does, and
    /// the box at the end, the whole row taking the click; then, while it's
    /// ticked, what else it asks.
    fn automod_choice(
        self,
        icon: Option<Icon>,
        label: &'a str,
        about: &'a str,
        on: bool,
        press: Option<Message>,
        more: Vec<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let mark = icon.map(|icon| look.glyph(icon, 24, theme.muted));
        // What it asks starts under its label.
        let indent = if mark.is_some() { 48.0 } else { 12.0 };
        let head = button(
            row![]
                .push(mark)
                .push(
                    column![
                        text(label).size(14).font(SEMIBOLD).color(theme.text),
                        text(about).size(12).color(theme.secondary),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                )
                .push(look.checkbox(on, false))
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .on_press_maybe(press.clone())
        .style(controls::lit_style(None, theme.wash(0.04), 8.0));
        let head = press::press(label, Role::Switch(on), theme.accent, press)
            .round(8.0, -1.0)
            .wrap(head);
        let more = (!more.is_empty()).then(|| {
            container(form::group(more)).padding(iced::Padding {
                top: 4.0,
                right: 12.0,
                bottom: 12.0,
                left: indent,
            })
        });
        let ground = theme.wash(0.04);
        container(column![head].push(more))
            .width(Length::Fill)
            .style(move |_| rounded(ground, 8))
            .into()
    }

    /// Delete's question, while it's asked.
    pub(super) fn automod_dialog(self, page: &'a AutomodPage) -> Option<Element<'a, Message>> {
        let id = page.deleting.as_ref()?;
        let rule = page.rule(id)?;
        let theme = self.cx.look.theme;
        let deleting = page.sending.as_ref() == Some(id);
        let body = column![
            text(tr("Remove Rule"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            text(t(format!(
                "Are you sure you want to remove the \"{}\" AutoMod rule?",
                rule.name
            )))
            .size(16)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
            dialog::buttons([
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    (!deleting).then(|| automod(AutomodInput::Cancel)),
                )
                .into(),
                action(
                    theme,
                    if deleting {
                        tr("Deleting...")
                    } else {
                        tr("Confirm")
                    },
                    Kind::Danger,
                    (!deleting).then(|| automod(AutomodInput::ConfirmDelete)),
                )
                .into(),
            ]),
        ]
        .spacing(12)
        .padding(16);
        Some(dialog::panel(
            theme,
            body.into(),
            CONFIRM,
            None,
            automod(AutomodInput::Cancel),
        ))
    }
}
