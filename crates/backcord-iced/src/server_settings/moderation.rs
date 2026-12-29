//! Safety Setup, Audit Log and Bans, with Discord's words and colours: each
//! choice of Safety Setup goes to Discord as it's made; Audit Log lists who
//! did what, newest first, filtered by user and action from lists with a
//! search, a row's arrow opening its numbered lines, older entries loading at the list's end;
//! Bans lists the server's bans a page at a time, found by username or id,
//! a ban's dialog lifting it.

use std::collections::HashMap;

use crate::widgets::scroll_view;
use backcord_core::{
    application::{
        AUDIT_ACTIONS, AuditInput, AuditKind, AuditLogPage, AuditSpan, AuditTarget, AuditWords,
        BanInput, BansPage, MfaRule, SafetyChoice, SafetyPage, ServerSettings, SettingsChoice,
        audit_kind, audit_target,
    },
    chat::{AuditUser, Permission, RoleMember, SettingsSection},
    clock,
};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{
        Space, button, column, container, mouse_area, rich_text, row, span, stack, text, text::Span,
    },
};

use backcord_iced_kit::i18n::tr;

use super::View;
use super::{Drop, Event, SafetyPart, message, people};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Ctx,
    dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{faded, rounded, seen},
    sync::{MARGIN, Scroll},
    theme::Theme,
    widgets::{
        At, Hooks, Inner, Rows, Wrap,
        press::{Role, key_button, press},
    },
};

/// Discord's colours for the verification levels and content filters.
const GREEN: u32 = 0x23a55a;
const YELLOW: u32 = 0xf0b232;
const ORANGE: u32 = 0xf57731;
const RED: u32 = 0xf23f43;

/// Discord's words for a choice a Community server can't make.
const NOT_FOR_COMMUNITY: &str = "This option is not available for Community Servers.";

/// A choice of Safety Setup's: its value, title, meaning and colour.
type Level = (u8, &'static str, &'static str, Option<u32>);

/// The verification levels.
const LEVELS: [Level; 5] = [
    (0, "None", "Unrestricted", None),
    (
        1,
        "Low",
        "Must have a verified email on their Discord account.",
        Some(GREEN),
    ),
    (
        2,
        "Medium##level",
        "Must also be registered on Discord for longer than 5 minutes.",
        Some(YELLOW),
    ),
    (
        3,
        "High",
        "Must also be a member of this server for longer than 10 minutes.",
        Some(ORANGE),
    ),
    (
        4,
        "Highest",
        "Must have a verified phone on their Discord account.",
        Some(RED),
    ),
];

/// The content filters, in Discord's order.
const FILTERS: [Level; 3] = [
    (
        2,
        "Filter messages from all members",
        "All messages will be filtered for sensitive image-based media.",
        Some(RED),
    ),
    (
        1,
        "Filter messages from server members without roles",
        "Messages from server members without a role will be filtered for sensitive image-based media.",
        Some(YELLOW),
    ),
    (
        0,
        "Do not filter",
        "Messages will not be filtered for sensitive image-based media.",
        None,
    ),
];

const MODERATORS: &str = "Moderators must have two-factor authentication enabled to ban, kick, or timeout members and delete messages.";

/// Between Safety Setup's settings, and under Back.
const SAFETY_GAP: f32 = 24.0;
const BACK_GAP: f32 = 32.0;

/// A ban's and an audit row's avatar, a ban's row, a filter's width.
const AVATAR: f32 = 40.0;
const BAN_ROW: f32 = 56.0;
const BAN_GAP: f32 = 4.0;
const FILTER: f32 = 230.0;
/// A filter's list: its width, its tallest, a row and its mark.
const PICKS: f32 = 300.0;
const PICKS_TALL: f32 = 360.0;
const PICK: f32 = 40.0;
const PICK_MARK: u32 = 24;
/// The ban dialog's width, and the verification levels'.
const BAN_DIALOG: f32 = 440.0;
const LEVELS_DIALOG: f32 = 480.0;
/// An empty state's disc, and those beside it.
const EMPTY_DISC: f32 = 96.0;
const EMPTY_SIDE: f32 = 44.0;
/// An audit row's height with a title of one line, until it's measured, and
/// the gap under each.
const AUDIT_ROW: f32 = 70.0;
const AUDIT_GAP: f32 = 8.0;
/// How near its end the audit list loads older entries.
const NEAR_END: f32 = 8.0;
/// Room at a search field's end for its glass or its X.
const SEARCH_END: f32 = 40.0;
/// Where a row's lines start, and an item's indent under its line.
const LINES_INDENT: f32 = 40.0;
const ITEM_INDENT: f32 = 52.0;

/// Bans' list, which goes back to its top with another page.
pub const BANS_LIST: &str = "bans-list";

/// Which of the `count` bans on the page are in view, in a list no taller
/// than `height` until it says how tall it is.
fn bans_in_view(count: usize, scroll: Option<Scroll>, height: f32) -> (usize, usize) {
    scroll
        .unwrap_or(Scroll::new(height))
        .range(count, BAN_ROW + BAN_GAP, 0.0)
}

/// The pictures of the bans' rows in view.
pub fn ban_pictures(page: &BansPage, scroll: Option<Scroll>, height: f32) -> Vec<String> {
    let shown = page.on_page();
    let (first, last) = bans_in_view(shown.len(), scroll, height);
    shown[first..last]
        .iter()
        .map(|ban| ban.user.avatar.clone())
        .filter(|url| !url.is_empty())
        .collect()
}

/// Audit Log's list: only the rows in view and a little beyond are built,
/// as Load More grows it to thousands, each at the height it was measured
/// at, by its row's id.
#[derive(Debug, Default)]
pub(super) struct AuditList {
    /// The part of the list its rows were last built for, once scrolled.
    pub scroll: Option<Scroll>,
    pub heights: HashMap<u64, f32>,
}

impl AuditList {
    /// Where each row starts, by its id, then where the last ends.
    fn tops(&self, rows: impl Iterator<Item = u64>) -> Vec<f32> {
        let mut next = 0.0;
        let mut tops = vec![next];
        for id in rows {
            next += self
                .heights
                .get(&id)
                .copied()
                .unwrap_or(AUDIT_ROW + AUDIT_GAP);
            tops.push(next);
        }
        tops
    }

    /// The part to build for, in a window `height` tall.
    fn part(&self, height: f32) -> Scroll {
        self.scroll.unwrap_or(Scroll::new(height))
    }

    /// The rows to build for `part`, from the first to before the last.
    fn in_view(tops: &[f32], part: Scroll) -> (usize, usize) {
        let Some((total, starts)) = tops.split_last() else {
            return (0, 0);
        };
        // One scrolled further than its rows reach is at their end.
        let offset = part.offset.min((total - part.height).max(0.0));
        let first = tops[1..].partition_point(|end| *end < offset - MARGIN);
        let last = starts.partition_point(|top| *top <= offset + part.height + MARGIN);
        (first.min(last), last)
    }
}

/// Round what a list holds: sends `ask` once it's scrolled down to its
/// end, and where it is once that nears the end of the part `built`. Told
/// by the list's own place rather than its `on_scroll`, whose message for
/// every step made the whole page again as it scrolled.
struct NearEnd {
    ask: Option<Message>,
    built: Scroll,
}

/// How far down the list was at the last event.
#[derive(Default)]
struct Reached(Option<f32>);

impl Hooks<Message> for NearEnd {
    type State = Reached;

    fn update(
        &mut self,
        state: &mut Reached,
        _: &iced::Event,
        at: At,
        shell: &mut iced::advanced::Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        let from = at.viewport.y - at.bounds.y;
        let down = state.0.replace(from).is_some_and(|before| from > before);
        let height = at.viewport.height;
        let (over, under) = (self.built.offset, self.built.offset + self.built.height);
        if height > 0.0 && (from < over - MARGIN / 2.0 || from + height > under + MARGIN / 2.0) {
            // Said once until the rows are built anew.
            self.built = Scroll {
                offset: from,
                height,
            };
            shell.publish(message(Event::AuditSeen(self.built)));
        }
        let end = at.bounds.height - height;
        if down
            && from >= end - NEAR_END
            && let Some(ask) = self.ask.take()
        {
            shell.publish(ask);
        }
    }
}

/// The moderators' avatars Audit Log shows.
pub fn audit_pictures(page: &AuditLogPage) -> Vec<String> {
    page.actors
        .iter()
        .map(|(_, user)| user.avatar.clone())
        .filter(|url| !url.is_empty())
        .collect()
}

/// An Audit Log action's icon: what it's done to, a message or AutoMod.
pub(crate) fn audit_icon(action: u16) -> Icon {
    use AuditTarget as T;
    match action {
        72 | 73 => return Icon::Chat,
        74 | 75 => return Icon::Pin,
        143..=146 => return Icon::Robot,
        _ => {}
    }
    match audit_target(action) {
        T::Channel | T::Overwrite | T::VoiceStatus => Icon::Hash,
        T::User | T::Verification => Icon::User,
        T::Role => Icon::Shield,
        T::Invite => Icon::Chain,
        T::Webhook | T::AutoMod => Icon::Webhook,
        T::Integration => Icon::Puzzle,
        T::Emoji => Icon::Smile,
        T::Sticker => Icon::Sticker,
        T::Stage => Icon::Stage,
        T::Event | T::EventException => Icon::Calendar,
        T::Thread => Icon::Thread,
        T::Command => Icon::Slash,
        T::Soundboard => Icon::Soundboard,
        T::Prompt | T::Onboarding => Icon::ListNumbered,
        T::Home | T::HomeSettings => Icon::Rules,
        _ => Icon::Settings,
    }
}

/// A level's colour in `theme`. Backdoor has no green: Low is a pale orange
/// there, apart from High's.
fn level_ink(theme: &Theme, rgb: u32) -> Color {
    let pale = rgb == GREEN && crate::style::burns(theme);
    seen(theme, if pale { 0xffbc80 } else { rgb })
}

/// The colour of what an action did.
pub(crate) fn audit_ink(theme: &Theme, kind: AuditKind) -> Color {
    match kind {
        AuditKind::Create => crate::style::good(theme),
        AuditKind::Delete => theme.danger,
        AuditKind::Update => theme.idle,
    }
}

/// The search field of a filter's list, for the two of Audit Log.
pub(super) fn filter_search(filter: Drop) -> Option<&'static str> {
    match filter {
        Drop::AuditUser => Some("audit-users"),
        Drop::AuditAction => Some("audit-actions"),
        _ => None,
    }
}

/// A choice of an Audit Log filter's: its mark, its name, whether it's the
/// one chosen, and what choosing it does.
struct Pick<'a> {
    mark: Element<'a, Message>,
    name: &'a str,
    on: bool,
    press: Message,
}

/// The bans loaded, as Copy List writes them: a line each with the user's
/// id, username and reason, separated by tabs, for a spreadsheet or another
/// server's notes.
pub fn ban_list_text(bans: &[backcord_core::chat::Ban]) -> String {
    bans.iter()
        .map(|ban_| {
            let user = &ban_.user;
            format!(
                "{}\t{}\t{}",
                user.id,
                user.username.as_deref().unwrap_or(user.name.as_str()),
                ban_.reason
                    .as_deref()
                    .unwrap_or_default()
                    .replace(['\n', '\t'], " ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ban(input: BanInput) -> Message {
    message(Event::Ban(input))
}

fn audit(input: AuditInput) -> Message {
    message(Event::Audit(input))
}

fn safety(choice: SafetyChoice) -> Message {
    message(Event::Choose(SettingsChoice::Safety(choice)))
}

/// An avatar `size` across, by its address if it has one.
pub(super) fn face<'a>(app: Ctx<'a>, url: &str, name: &str, size: f32) -> Element<'a, Message> {
    app.avatar(
        Some(url).filter(|url| !url.is_empty()),
        name,
        size,
        size / 2.0,
        1.0,
    )
}

/// Safety Setup's choices as the kit's options, in Discord's words for
/// those a Community server can't make.
fn choices(
    theme: &Theme,
    list: &[Level],
    offered: impl Fn(u8) -> bool,
) -> Vec<form::Choice<'static>> {
    list.iter()
        .map(|&(value, title, description, colour)| {
            let offered = offered(value);
            form::Choice {
                title: backcord_iced_kit::i18n::tr(title).into(),
                description: backcord_iced_kit::i18n::tr(if offered {
                    description
                } else {
                    NOT_FOR_COMMUNITY
                })
                .into(),
                colour: colour.map(|rgb| level_ink(theme, rgb)),
                offered,
            }
        })
        .collect()
}

/// A card of Safety Setup's: `body` on the cards' ground in its outline.
fn card<'a>(theme: &Theme, padding: f32, body: Element<'a, Message>) -> Element<'a, Message> {
    let (ground, line) = (theme.wash(0.02), theme.line);
    container(body)
        .padding(padding)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: crate::style::edge(line, 8.0),
            ..Default::default()
        })
        .into()
}

impl<'a> View<'a> {
    /// Safety Setup. A Community server's is a checklist whose Edit opens a
    /// part of it (AutoMod is its own page); another server's lists its
    /// settings, a line between each. Each choice is saved as it's made.
    pub(super) fn safety_page(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        if page.community() {
            return match self.s.safety {
                None => self.safety_checklist(core, page),
                Some(part) => self.safety_part(core, page, part),
            };
        }
        let verification = form::group([
            form::label(theme, tr("Verification Level")),
            form::note(
                theme,
                tr(
                    "Members of the server must meet the following criteria before they can send messages in text channels or initiate a direct message conversation. If a member has an assigned role and server onboarding is not enabled, this does not apply. We recommend setting a verification level for a Community Server.",
                ),
            ),
            self.level(core, page, Drop::SafetyLevel),
        ]);
        let filters = form::group([
            form::label(theme, tr("Sensitive content filters")),
            form::note(
                theme,
                tr(
                    "Choose if server members can share image-based media detected by Discord's sensitive content filters. This setting will apply to channels that are not age-restricted.",
                ),
            ),
            self.level(core, page, Drop::SafetyFilter),
        ]);
        column![
            form::headline(theme, tr("Safety Setup")),
            form::divided(
                theme,
                SAFETY_GAP,
                [
                    verification,
                    self.moderator_mfa(core, page),
                    self.prune_admins(core, page),
                    filters,
                    self.activity_alerts(core, page),
                ],
            )
        ]
        .spacing(SAFETY_GAP)
        .into()
    }

    /// A Community server's Safety Setup: each part with how much of it is
    /// on, and Edit.
    fn safety_checklist(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let alerts = 2 + usize::from(page.activity_alerts());
        let safe = self.cx.app.everyone_risks(&core.server).is_empty();
        let permissions = [page.requires_mfa(), page.prune_admins(), safe]
            .into_iter()
            .filter(|on| *on)
            .count();
        let of = |on: usize, all: usize| {
            Some(backcord_iced_kit::i18n::t(format!("{on} of {all} enabled")))
        };
        let part = |part| Event::Safety(Some(part));
        let rows = [
            (
                Icon::Shield,
                theme.accent,
                "Raid Protection and CAPTCHA",
                of(alerts, 3),
                part(SafetyPart::Raid),
            ),
            (
                Icon::Envelope,
                crate::style::good(theme),
                "DM and Spam Protection",
                of(5, 5),
                part(SafetyPart::Messages),
            ),
            (
                Icon::Robot,
                theme.idle,
                "AutoMod",
                page.automod.and_then(|(on, all)| of(on, all)),
                Event::Section(SettingsSection::AutoMod),
            ),
            (
                Icon::ShieldUser,
                theme.danger,
                "Permissions",
                of(permissions, 3),
                part(SafetyPart::Permissions),
            ),
        ]
        .map(|(icon, ink, title, count, open)| {
            let ground = faded(ink, 0.18);
            let mark = container(self.cx.look.glyph(icon, 22, ink))
                .center(AVATAR)
                .style(move |_| rounded(ground, AVATAR / 2.0));
            let words = column![text(tr(title)).size(14).font(SEMIBOLD).color(theme.text)]
                .push(count.map(|count| text(count).size(12).font(MEDIUM).color(theme.secondary)))
                .spacing(2)
                .width(Length::Fill);
            row![
                mark,
                words,
                action(theme, tr("Edit"), Kind::Plain, Some(message(open))).small()
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center)
            .into()
        });
        column![
            form::headline(theme, tr("Safety Setup")),
            card(theme, form::GAP, form::divided(theme, form::GAP, rows))
        ]
        .spacing(SAFETY_GAP)
        .into()
    }

    /// A part of a Community server's Safety Setup, under Back: its
    /// settings, a card each, those Discord keeps on for every Community
    /// server locked.
    fn safety_part(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
        part: SafetyPart,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let kept = |title, words| {
            card(
                theme,
                form::GAP,
                form::switch(tr(title), true, None)
                    .description(tr(words))
                    .locked(tr("This feature is on by default"))
                    .view(self.cx.look),
            )
        };
        let own = |body| card(theme, form::GAP, body);
        let (title, cards) = match part {
            SafetyPart::Raid => (
                "Raid Protection and CAPTCHA",
                vec![
                    own(self.activity_alerts(core, page)),
                    kept(
                        "CAPTCHA suspicious accounts before they are able to join",
                        "",
                    ),
                    kept(
                        "CAPTCHA all accounts before they can join during a suspected raid",
                        "",
                    ),
                ],
            ),
            SafetyPart::Messages => (
                "DM and Spam Protection",
                vec![
                    self.verification_card(core, page),
                    kept(
                        "Hide DMs from suspicious users",
                        "Send suspicious DMs to a separate Spam Inbox. Members can send a scam report or move it back to Inbox.",
                    ),
                    kept(
                        "Filter DMs from unknown users",
                        "Filter DMs from unknown users to Message Requests Inbox. Members must approve the request before they are able to respond.",
                    ),
                    kept("Warn members before they visit outbound links", ""),
                    kept("Hide all messages from and delete suspected spammers", ""),
                ],
            ),
            SafetyPart::Permissions => (
                "Permissions",
                vec![
                    own(self.moderator_mfa(core, page)),
                    own(self.prune_admins(core, page)),
                    own(self.everyone_risks(core)),
                ],
            ),
        };
        column![
            self.back(Event::Safety(None)),
            column![form::headline(theme, tr(title))]
                .extend(cards)
                .spacing(form::TIGHT)
        ]
        .spacing(BACK_GAP)
        .into()
    }

    /// The verification level on its card: what it asks, the one chosen in a
    /// pill, and an arrow; a press opens the levels in their dialog.
    fn verification_card(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let current = page.verification();
        let name = LEVELS
            .iter()
            .find(|level| level.0 == current)
            .map_or("", |level| tr(level.1));
        let ground = theme.wash(0.08);
        let pill = container(
            row![
                look.glyph(
                    match current {
                        0 => Icon::User,
                        4 => Icon::Smartphone,
                        _ => Icon::Envelope,
                    },
                    16,
                    theme.secondary
                ),
                text(name).size(12).font(MEDIUM).color(theme.text)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_| rounded(ground, 12));
        let opens = (!core.saving).then(|| message(Event::Drop(Drop::SafetyLevel)));
        let face = button(
            row![
                column![
                    form::label(theme, tr("Verification Level")),
                    form::note(
                        theme,
                        tr(
                            "Members of the server must meet the following criteria before they can send messages. If a member has an assigned role and server onboarding is not enabled, this does not apply.",
                        ),
                    ),
                    pill,
                ]
                .spacing(form::TIGHT)
                .width(Length::Fill),
                look.glyph(Icon::ChevronRight, 20, theme.secondary),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding(form::GAP)
        .width(Length::Fill)
        .on_press_maybe(opens.clone())
        .style(crate::controls::outlined_lit_style(
            theme.wash(0.02),
            theme.wash(0.05),
            theme.line,
            theme.line,
            8.0,
        ));
        let words = format!("{}, {name}", tr("Verification Level"));
        key_button(words, theme.text, 8.0, opens, face)
    }

    /// The verification levels over a Community server's DM and Spam
    /// Protection, while they're open; a choice is saved as it's made.
    pub(super) fn level_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
    ) -> Option<Element<'a, Message>> {
        let open = self.s.open == Some(Drop::SafetyLevel)
            && page.community()
            && self.s.safety == Some(SafetyPart::Messages);
        if !open {
            return None;
        }
        let theme = self.cx.look.theme;
        let close = message(Event::Drop(Drop::SafetyLevel));
        let body = column![
            text(tr("Verification Level"))
                .size(20)
                .font(BOLD)
                .color(theme.text),
            self.level_options(core, page, false),
            dialog::buttons([action(theme, tr("Cancel"), Kind::Plain, Some(close.clone())).into()]),
        ]
        .spacing(12)
        .padding(16);
        Some(dialog::panel(
            theme,
            body.into(),
            LEVELS_DIALOG,
            None,
            close,
        ))
    }

    /// The verification levels, or the content filters, to choose from.
    fn level_options(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
        filter: bool,
    ) -> Element<'a, Message> {
        let (list, current): (&'static [Level], u8) = if filter {
            (&FILTERS, page.content_filter())
        } else {
            (&LEVELS, page.verification())
        };
        form::options(
            self.cx.look.theme,
            choices(self.cx.look.theme, list, |value| {
                if filter {
                    page.offers_filter(value)
                } else {
                    page.offers_verification(value)
                }
            }),
            list.iter().position(|level| level.0 == current),
            !core.saving,
            move |index| {
                let value = list[index].0;
                safety(if filter {
                    SafetyChoice::ContentFilter(value)
                } else {
                    SafetyChoice::Verification(value)
                })
            },
        )
    }

    /// The row over a page opened from another, back to it.
    pub(super) fn back(self, to: Event) -> Element<'a, Message> {
        let look = self.cx.look;
        let ink = look.theme.secondary;
        let back = message(to);
        let face = button(
            row![
                look.glyph(Icon::ChevronLeft, 20, ink),
                text(tr("Back")).size(14).font(SEMIBOLD).color(ink)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(back.clone())
        .style(|_, _| button::Style::default());
        press(tr("Back"), Role::Button, look.theme.text, Some(back))
            .round(4.0, 2.0)
            .wrap(face)
    }

    /// The verification level or the content filter: the one chosen, with
    /// Change, which opens them all under it.
    fn level(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
        which: Drop,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let filter = which == Drop::SafetyFilter;
        let (list, current, change): (&'static [Level], u8, &'static str) = if filter {
            (
                &FILTERS,
                page.content_filter(),
                "Change Explicit Content Filter Level",
            )
        } else {
            (&LEVELS, page.verification(), "Change Verification Level")
        };
        let level = list.iter().find(|level| level.0 == current).copied();
        let open = self.s.open == Some(which);
        let (title, words, ink) = match level {
            Some((_, title, _, _)) if open => (tr(change), format!("({})", tr(title)), theme.text),
            Some((_, title, words, colour)) => (
                tr(title),
                tr(words).to_owned(),
                colour.map_or(theme.text, |rgb| level_ink(theme, rgb)),
            ),
            None => (tr(change), String::new(), theme.text),
        };
        let (line, hover) = (theme.line, theme.hover);
        let face = button(
            row![
                column![
                    text(title).size(16).font(SEMIBOLD).color(ink),
                    text(words).size(14).color(theme.secondary)
                ]
                .spacing(2)
                .width(Length::Fill),
                text(tr("Change"))
                    .size(14)
                    .font(MEDIUM)
                    // The accent, or as near it as reads on the card.
                    .color(crate::theme::legible(
                        theme.accent,
                        theme.raised,
                        theme.text
                    ))
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(form::GAP)
        .width(Length::Fill)
        .on_press(message(Event::Drop(which)))
        .style(move |_, status| button::Style {
            background: crate::controls::lights(status).then(|| hover.into()),
            border: crate::style::edge(line, 8.0),
            ..Default::default()
        });
        let face = key_button(
            title,
            theme.text,
            8.0,
            Some(message(Event::Drop(which))),
            face,
        );
        let options = open.then(|| self.level_options(core, page, filter));
        column![face].push(options).spacing(form::TIGHT).into()
    }

    /// The two-factor rule for moderators, which only the owner with 2FA
    /// may change.
    fn moderator_mfa(self, core: &'a ServerSettings, page: &'a SafetyPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let community = page.community();
        let rule = self.cx.app.mfa_rule(&core.server);
        let only_owner = format!(
            "{MODERATORS} Only the server owner can change this setting if they have 2FA enabled."
        );
        let (words, note) = match (community, rule) {
            (false, MfaRule::OwnerWithoutMfa) => (
                only_owner,
                "In order to change this setting, you must have 2FA enabled on your account.",
            ),
            (true, MfaRule::May) => (MODERATORS.to_owned(), ""),
            (true, MfaRule::OwnerWithoutMfa) => (
                format!("{MODERATORS} To change this setting, first enable 2FA on your account."),
                "",
            ),
            (_, _) => (only_owner, ""),
        };
        let lock = page.mfa_lock(rule);
        let on = page.requires_mfa();
        let mut switch = form::switch(
            tr("Require 2FA for moderator actions"),
            on,
            (!core.saving && lock.is_none()).then(|| safety(SafetyChoice::RequireMfa(!on))),
        )
        .description(backcord_iced_kit::i18n::t(words));
        if let Some(lock) = lock {
            switch = switch.locked(tr(lock));
        }
        let mut parts = vec![switch.view(self.cx.look)];
        if !note.is_empty() {
            let sunken = theme.sunken;
            parts.push(
                container(text(tr(note)).size(14).color(theme.secondary))
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, 6))
                    .into(),
            );
        }
        form::group(parts)
    }

    /// Whether pruning members is left to administrators, which only the
    /// owner may change.
    fn prune_admins(self, core: &'a ServerSettings, page: &'a SafetyPage) -> Element<'a, Message> {
        let on = page.prune_admins();
        let owner = self.cx.app.mfa_rule(&core.server) != MfaRule::NotOwner;
        form::switch(
            tr("Restrict member prune to admins"),
            on,
            (owner && !core.saving).then(|| safety(SafetyChoice::PruneAdmins(!on))),
        )
        .description(tr(
            "Only administrators and the server owner can prune inactive members when this setting is enabled.",
        ))
        .view(self.cx.look)
    }

    /// How many risky permissions @everyone has, which they are, and the way
    /// to Roles, where they're turned off.
    fn everyone_risks(self, core: &'a ServerSettings) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let names = self.cx.app.everyone_risks(&core.server);
        let risks = names.len();
        let sections = self.cx.app.settings_sections(&core.server);
        let roles = risks > 0 && sections.contains(&SettingsSection::Roles);
        let named: Vec<&str> = names.into_iter().map(tr).collect();
        let (icon, ink) = if risks == 0 {
            (Icon::CircleCheck, crate::style::good(theme))
        } else {
            (Icon::TriangleAlert, seen(theme, YELLOW))
        };
        form::beside(
            column![
                form::label(theme, tr("Remove risky permissions from @everyone")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::t(format!(
                        "@everyone currently has {risks} risky permissions enabled"
                    )),
                )
            ]
            .push((risks > 0).then(|| form::note(theme, named.join(", "))))
            .push(roles.then(|| {
                container(
                    action(
                        theme,
                        tr("Edit Roles"),
                        Kind::Plain,
                        Some(message(Event::Section(SettingsSection::Roles))),
                    )
                    .small(),
                )
                .padding(Padding::ZERO.top(4))
            }))
            .spacing(4),
            look.glyph(icon, 24, ink),
        )
    }

    /// Activity Alerts' switch, which waits for a channel as Discord's
    /// does, and the channel they go to.
    fn activity_alerts(
        self,
        core: &'a ServerSettings,
        page: &'a SafetyPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let on = page.activity_alerts();
        let channel = page.alerts_channel();
        let mut switch = form::switch(
            backcord_iced_kit::i18n::tr("Activity Alerts"),
            on,
            (ready && (on || channel.is_some()))
                .then(|| safety(SafetyChoice::ActivityAlerts(!on))),
        )
        .description(backcord_iced_kit::i18n::tr(
            "Receive notifications for DM or join activity that exceeds usual numbers for your server. Each notification will contain information about the activity, including time period and approximate number of joins or DMs.",
        ));
        if channel.is_none() {
            switch = switch.locked(backcord_iced_kit::i18n::tr(
                "Select a channel to turn on Activity Alerts.",
            ));
        }
        let channels = self.cx.app.settings_channels(&core.server, false);
        let current = channel.and_then(|chosen| channels.iter().position(|(id, _)| id == chosen));
        let names: Vec<String> = channels.iter().map(|(_, name)| name.clone()).collect();
        let marks = vec![Some(form::Mark::Icon(Icon::Hash)); names.len()];
        let drop = form::dropdown(
            names,
            current,
            self.s.open == Some(Drop::AlertsChannel),
            message(Event::Drop(Drop::AlertsChannel)),
            move |index| safety(SafetyChoice::AlertsChannel(channels[index].0.clone())),
        )
        .marks(marks)
        .enabled(ready);
        let drop = if current.is_none() {
            drop.face(
                backcord_iced_kit::i18n::tr(if channel.is_some() {
                    "Unknown channel"
                } else {
                    "Select a channel"
                })
                .to_owned(),
            )
        } else {
            drop
        }
        .view(self.cx.look);
        let target = form::group([
            form::label(
                theme,
                backcord_iced_kit::i18n::tr("Safety Notifications Channel"),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Anyone with access to this text channel will be able to see the notifications.",
                ),
            ),
            drop,
        ]);
        column![switch.view(self.cx.look), card(theme, 12.0, target)]
            .spacing(12)
            .into()
    }

    /// Bans: the search, the bans on the page shown (or none, or loading),
    /// and the pager while there's more than a page.
    pub(super) fn bans_page(self, page: &'a BansPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let field = crate::controls::field(
            theme,
            "bans-search",
            backcord_iced_kit::i18n::tr("Search Bans by User Id or Username"),
            &page.query,
            false,
            true,
        )
        .size(14)
        .padding(Padding {
            right: SEARCH_END,
            ..Padding::from([10.9, 12.0])
        })
        .on_input(|query| ban(BanInput::Query(query)))
        .on_submit(ban(BanInput::Search));
        let field = self.searched(
            field.into(),
            (!page.query.is_empty()).then(|| ban(BanInput::Query(String::new()))),
        );
        // Copy List: the bans loaded, a line each, to keep or share; the
        // text is made on the click, and the button says when that isn't
        // all of them.
        let search = row![
            field,
            action(
                theme,
                backcord_iced_kit::i18n::tr("Search"),
                Kind::Primary,
                (!page.fetching).then(|| ban(BanInput::Search)),
            ),
            action(
                theme,
                if self.s.copied.as_deref() == Some(super::BANS_COPIED) {
                    tr("Copied!")
                } else if page.more && page.search.is_none() {
                    // Those further on aren't here to copy.
                    tr("Copy Loaded Bans")
                } else {
                    tr("Copy List")
                },
                Kind::Plain,
                (!page.bans.is_empty()).then(|| message(Event::CopyBans)),
            )
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center);
        let shown = page.on_page();
        let listed = !shown.is_empty();
        let failed = page.failed().map(|why| (why, ban(BanInput::Retry)));
        let list: Element<'a, Message> = if shown.is_empty() {
            container(self.unlisted(page.fetching, failed, || {
                if page.search.is_some() {
                    self.empty(
                        [Icon::User, Icon::Search, Icon::Ban],
                        tr("No results found"),
                        tr("No ban matches this username or user ID."),
                    )
                } else {
                    self.empty(
                        [Icon::User, Icon::Gavel, Icon::Ban],
                        tr("No Bans"),
                        tr_lines(
                            "You haven't banned anybody...\nbut if and when you must, do not hesitate!",
                        ),
                    )
                }
            }))
            .height(Length::Fill)
            .into()
        } else {
            let pitch = BAN_ROW + BAN_GAP;
            let (first, last) = bans_in_view(shown.len(), self.s.bans, self.cx.look.window.height);
            let mut rows = Rows::new(shown.len() as f32 * pitch - BAN_GAP);
            for (index, ban_) in shown.iter().enumerate().take(last).skip(first) {
                rows.push(
                    crate::app::key(&ban_.user.id),
                    index as f32 * pitch,
                    BAN_ROW,
                    self.ban_row(&ban_.user),
                );
            }
            let (ground, line) = (theme.wash(0.02), theme.line);
            container(
                scroll_view(rows)
                    .id(iced::widget::Id::new(BANS_LIST))
                    .on_scroll(|viewport| message(Event::BansScrolled(Scroll::of(viewport))))
                    .height(Length::Fill),
            )
            .padding(8)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: crate::style::edge(line, 12.0),
                ..Default::default()
            })
            .into()
        };
        let mut parts = column![
            column![
                form::headline(theme, backcord_iced_kit::i18n::tr("Server Ban List")),
                self.bans_about(),
            ]
            .spacing(form::TIGHT),
            search,
        ]
        // What's listed stays beside why the rest didn't come.
        .push(
            page.failed()
                .filter(|_| listed)
                .map(|why| self.unsent_line(why, ban(BanInput::Retry))),
        )
        .push(list)
        .spacing(form::GAP)
        .height(Length::Fill);
        let pages = page.pages();
        if pages > 1 {
            parts = parts.push(
                container(pager(theme, page.page, pages, false, true, |to| {
                    ban(BanInput::Page(to))
                }))
                .align_right(Length::Fill),
            );
        }
        parts.into()
    }

    /// What a ban does, its "Safety Setup" opening that page for whoever may
    /// change it.
    fn bans_about(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = tr_lines(
            "Bans by default are by account and IP.\nA user can circumvent an IP ban by using a proxy.\nBan circumvention can be made very hard by enabling phone verification in Safety Setup.",
        );
        let page = tr("Safety Setup");
        let opens = self
            .cx
            .app
            .settings_sections(&self.s.server)
            .contains(&SettingsSection::Safety);
        let Some((before, after)) = words.rsplit_once(page).filter(|_| opens) else {
            return form::note(theme, words);
        };
        let spans: Vec<Span<'a, (), iced::Font>> = vec![
            span(before.to_owned()).color(theme.muted),
            span(page).color(theme.link).link(()),
            span(after.to_owned()).color(theme.muted),
        ];
        rich_text(spans)
            .size(14)
            .width(Length::Fill)
            .on_link_click(|()| message(Event::ToSafety(SafetyPart::Messages)))
            .into()
    }

    /// A search field with its glass at its end, or, once something is
    /// typed, an X that clears it.
    fn searched(self, field: Element<'a, Message>, clear: Option<Message>) -> Element<'a, Message> {
        let look = self.cx.look;
        let end: Element<'a, Message> = match clear {
            Some(clear) => look
                .icon_button(Icon::X, tr("Clear"), clear)
                .size(24.0, 16)
                .into(),
            None => look
                .glyph(Icon::Search, 16, look.theme.muted)
                .boxed(24.0)
                .into(),
        };
        stack![
            field,
            container(end)
                .padding([0, 8])
                .height(Length::Fill)
                .align_y(Alignment::Center)
                .align_right(Length::Fill)
        ]
        .width(Length::Fill)
        .into()
    }

    /// A ban: who; a click opens its dialog.
    fn ban_row(self, user: &'a RoleMember) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut names = column![
            crate::elide::elide(user.name.as_str())
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text)
        ]
        .spacing(2);
        if let Some(username) = &user.username {
            names = names.push(
                crate::elide::elide(username.as_str())
                    .size(14)
                    .color(theme.secondary),
            );
        }
        let row = button(
            row![
                face(self.cx, &user.avatar, &user.name, AVATAR),
                container(names).width(Length::Fill).clip(true)
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .height(Length::Fill),
        )
        .padding(Padding {
            left: 8.0,
            right: 12.0,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .height(BAN_ROW)
        .on_press(ban(BanInput::Open(user.id.clone())))
        .style(crate::controls::lit_style(
            Some(theme.wash(0.03)),
            theme.wash(0.06),
            8.0,
        ));
        let row = key_button(
            user.name.as_str(),
            theme.text,
            8.0,
            Some(ban(BanInput::Open(user.id.clone()))),
            row,
        );
        mouse_area(row)
            .on_right_press(message(Event::MemberLocal(people::Event::Menu(
                user.id.clone(),
            ))))
            .into()
    }

    /// The ban shown: whom, why, why it couldn't be lifted, and Revoke Ban
    /// and Done for someone who may lift it.
    pub(super) fn ban_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a BansPage,
    ) -> Option<Element<'a, Message>> {
        let ban_ = page.open_ban()?;
        let theme = self.cx.look.theme;
        let user = &ban_.user;
        // Discord's title is the username alone.
        let name = user.username.as_deref().unwrap_or(&user.name);
        let body = column![
            crate::elide::elide(name)
                .size(20)
                .font(BOLD)
                .color(theme.text),
            column![
                text(backcord_iced_kit::i18n::tr("Ban Reason"))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
                text(
                    ban_.reason
                        .as_deref()
                        .unwrap_or(backcord_iced_kit::i18n::tr("No reason provided")),
                )
                .size(14)
                .color(theme.muted)
                // A reason can be one long link.
                .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(4),
        ];
        // A reason can be many lines long, which scroll over these.
        let may_lift = self.cx.app.may(&core.server, Permission::Ban);
        let footed = may_lift || page.open_error.is_some();
        let mut foot = column![].spacing(12);
        if let Some(error) = &page.open_error {
            foot = foot.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        if may_lift {
            foot = foot.push(
                row![
                    Space::new().width(Length::Fill),
                    action(
                        theme,
                        if page.unbanning {
                            backcord_iced_kit::i18n::tr("Revoking...")
                        } else {
                            backcord_iced_kit::i18n::tr("Revoke Ban")
                        },
                        Kind::Danger,
                        (!page.unbanning).then(|| ban(BanInput::Unban)),
                    ),
                    action(
                        theme,
                        backcord_iced_kit::i18n::tr("Done"),
                        Kind::Primary,
                        Some(ban(BanInput::Close))
                    ),
                ]
                .spacing(form::TIGHT),
            );
        }
        Some(dialog::panel(
            theme,
            if footed {
                dialog::footed(body, foot, 12.0, 16.0)
            } else {
                crate::widgets::scroll_view(body.spacing(12).padding(16))
                    .width(Length::Fill)
                    .into()
            },
            BAN_DIALOG,
            None,
            ban(BanInput::Close),
        ))
    }

    /// Audit Log: the title with the filters by user and by action, then
    /// the rows, a row's arrow opening its numbered lines; the list's end
    /// loads older entries, as Discord's does.
    pub(super) fn audit_page(self, page: &'a AuditLogPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // Discord's client ignores a filter while it's fetching.
        let fetching = page.fetching();
        let look = self.cx.look;
        let user_pick = move |at: Option<&'a (String, AuditUser)>| match at {
            None => Pick {
                mark: look.glyph(Icon::Users, PICK_MARK, theme.secondary).into(),
                name: tr("All Users"),
                on: page.user.is_none(),
                press: audit(AuditInput::User(None)),
            },
            Some((id, user)) => Pick {
                mark: face(self.cx, &user.avatar, &user.name, PICK_MARK as f32),
                name: user.name.as_str(),
                on: page.user.as_ref() == Some(id),
                press: audit(AuditInput::User(Some(id.clone()))),
            },
        };
        let chosen = page
            .user
            .as_ref()
            .and_then(|chosen| page.actors.iter().find(|(id, _)| id == chosen));
        let by_user = self.audit_filter(
            Drop::AuditUser,
            tr("Search Members"),
            user_pick(chosen),
            !fetching,
            std::iter::once(None)
                .chain(page.actors.iter().map(Some))
                .map(user_pick),
        );
        let action_pick = move |at: Option<(u16, &'static str)>| match at {
            None => Pick {
                mark: look
                    .glyph(Icon::ClipboardList, PICK_MARK, theme.secondary)
                    .into(),
                name: tr("All Actions"),
                on: page.action.is_none(),
                press: audit(AuditInput::Action(None)),
            },
            Some((number, name)) => Pick {
                mark: look
                    .glyph(
                        audit_icon(number),
                        PICK_MARK,
                        audit_ink(theme, audit_kind(number)),
                    )
                    .into(),
                name: tr(name),
                on: page.action == Some(number),
                press: audit(AuditInput::Action(Some(number))),
            },
        };
        let chosen = AUDIT_ACTIONS
            .into_iter()
            .find(|(number, _)| page.action == Some(*number));
        let by_action = self.audit_filter(
            Drop::AuditAction,
            tr("Search Actions"),
            action_pick(chosen),
            !fetching,
            std::iter::once(None)
                .chain(AUDIT_ACTIONS.into_iter().map(Some))
                .map(action_pick),
        );
        let filter = |label: &'a str, dropdown: Element<'a, Message>| -> Element<'a, Message> {
            column![
                text(label).size(12).font(MEDIUM).color(theme.secondary),
                dropdown
            ]
            .spacing(4)
            .width(FILTER)
            .into()
        };
        let head = row![
            container(form::headline(
                theme,
                backcord_iced_kit::i18n::tr("Audit Log")
            ))
            .width(Length::Fill),
            filter(backcord_iced_kit::i18n::tr("Filter by User"), by_user),
            filter(backcord_iced_kit::i18n::tr("Filter by Action"), by_action),
        ]
        .spacing(form::GAP)
        .align_y(Alignment::Center);
        let body: Element<'a, Message> = if page.rows.is_empty() && fetching {
            container(form::coming(
                theme,
                backcord_iced_kit::i18n::tr("Loading..."),
            ))
            .height(Length::Fill)
            .into()
        } else if page.rows.is_empty() && page.failed {
            column![
                self.empty(
                    [Icon::Clock, Icon::TriangleAlert, Icon::X],
                    backcord_iced_kit::i18n::tr("This is Awkward"),
                    backcord_iced_kit::i18n::tr("We broke something. Come back later."),
                ),
                container(
                    action(
                        theme,
                        tr("Try Again"),
                        Kind::Plain,
                        Some(audit(AuditInput::Retry)),
                    )
                    .small()
                )
                .center_x(Length::Fill),
            ]
            .height(Length::Fill)
            .into()
        } else if page.rows.is_empty() && !page.older && page.filtered() {
            self.empty(
                [Icon::User, Icon::Search, Icon::ClipboardList],
                tr("No results found"),
                tr("Nothing in the audit log matches these filters."),
            )
        } else if page.rows.is_empty() && !page.older {
            self.empty(
                [Icon::User, Icon::ClipboardList, Icon::Search],
                backcord_iced_kit::i18n::tr("No Logs Yet"),
                backcord_iced_kit::i18n::tr(
                    "Once moderators begin moderating, you can moderate the moderation here.",
                ),
            )
        } else {
            let list = &self.s.audit;
            let part = list.part(self.cx.look.window.height);
            let tops = list.tops(page.rows.iter().map(|row| row.id));
            let (first, last) = AuditList::in_view(&tops, part);
            // Read from the top: a row measured taller moves those after it.
            let mut built = Rows::new(tops[page.rows.len()]).measured(
                |heights| message(Event::AuditMeasured(heights)),
                Default::default(),
                Some(0),
            );
            for index in first..last {
                built.push(
                    page.rows[index].id,
                    tops[index],
                    tops[index + 1] - tops[index],
                    container(self.audit_row(page, index)).padding(Padding {
                        bottom: AUDIT_GAP,
                        ..Padding::ZERO
                    }),
                );
            }
            let mut rows = column![built].width(Length::Fill);
            if page.older_failed {
                rows = rows.push(self.unsent_line(
                    "Discord didn't send the older entries.",
                    audit(AuditInput::More),
                ));
            } else if page.older {
                rows = rows.push(
                    container(action(
                        theme,
                        if fetching {
                            backcord_iced_kit::i18n::tr("Loading...")
                        } else {
                            backcord_iced_kit::i18n::tr("Load More")
                        },
                        Kind::Plain,
                        (!fetching).then(|| audit(AuditInput::More)),
                    ))
                    .center_x(Length::Fill),
                );
            }
            // One that failed waits for Try Again, not for the scroll.
            let wants = page.older && !fetching && !page.older_failed;
            let ask = wants.then(|| audit(AuditInput::More));
            scroll_view(Wrap::new(rows, NearEnd { ask, built: part }))
                .height(Length::Fill)
                .into()
        };
        // Opened from Mod View, only what was done to its member shows.
        let of = page.of.as_ref().map(|(_, name)| {
            row![
                crate::elide::elide(backcord_iced_kit::i18n::tf(
                    "Only what was done to {}",
                    std::slice::from_ref(name),
                ))
                .size(14)
                .color(theme.secondary),
                action(
                    theme,
                    tr("Show Everyone"),
                    Kind::Plain,
                    (!fetching).then(|| audit(AuditInput::Anyone)),
                )
                .small(),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        });
        column![head]
            .push(of)
            .push(form::rule(theme))
            .push(body)
            .spacing(form::GAP)
            .height(Length::Fill)
            .into()
    }

    /// One of Audit Log's filters: the choice made in a box, and while it's
    /// open the `picks` under it that hold what its search says, the one
    /// chosen ticked. Enter takes the first.
    fn audit_filter(
        self,
        which: Drop,
        search: &'static str,
        chosen: Pick<'a>,
        enabled: bool,
        picks: impl Iterator<Item = Pick<'a>>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let open = enabled && self.s.open == Some(which);
        let toggle = message(Event::Drop(which));
        let (ink, soft) = if enabled {
            (theme.text, theme.secondary)
        } else {
            (theme.faint, theme.faint)
        };
        let name = |name: &'a str, ink: Color| {
            container(crate::elide::elide(name).size(16).color(ink))
                .width(Length::Fill)
                .clip(true)
        };
        let shown = row![
            chosen.mark,
            name(chosen.name, ink),
            look.glyph(
                if open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                18,
                soft
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let edge = |lit: f32| {
            if open {
                theme.accent
            } else {
                theme.wash(lit * crate::controls::INPUT_EDGE)
            }
        };
        let base = button(
            container(shown)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .width(FILTER)
        .height(form::DROPDOWN)
        .on_press_maybe(enabled.then(|| toggle.clone()))
        .style(crate::controls::outlined_lit_style(
            theme.sunken,
            theme.sunken,
            edge(1.0),
            edge(2.0),
            crate::controls::INPUT_RADIUS,
        ));
        // The keys on it open its list, or close it again, as a dropdown's.
        let base = press(
            format!("{search}, {}", chosen.name),
            Role::List { open },
            theme.text,
            enabled.then(|| toggle.clone()),
        )
        .closes(open.then(|| toggle.clone()))
        .round(crate::controls::INPUT_RADIUS, 1.0)
        .wrap(base);
        let list = open.then(|| {
            let words = self.s.filter.trim().to_lowercase();
            let mut rows = column![].spacing(2);
            let mut first = None;
            for pick in picks {
                if !words.is_empty() && !pick.name.to_lowercase().contains(&words) {
                    continue;
                }
                first.get_or_insert_with(|| pick.press.clone());
                let tick = pick.on.then(|| look.glyph(Icon::Check, 18, theme.accent));
                let keys = press(
                    pick.name,
                    Role::Option { chosen: pick.on },
                    theme.text,
                    Some(pick.press.clone()),
                )
                .closes(Some(toggle.clone()))
                .round(4.0, 0.0);
                rows = rows.push(
                    keys.wrap(
                        button(
                            container(
                                row![pick.mark, name(pick.name, theme.text)]
                                    .push(tick)
                                    .spacing(8)
                                    .align_y(Alignment::Center),
                            )
                            .height(Length::Fill)
                            .align_y(Alignment::Center),
                        )
                        .padding([0, 8])
                        .width(Length::Fill)
                        .height(PICK)
                        .on_press(pick.press)
                        .style(crate::controls::lit_style(
                            pick.on.then(|| theme.wash(0.08)),
                            theme.wash(0.06),
                            4.0,
                        )),
                    ),
                );
            }
            if first.is_none() {
                rows = rows
                    .push(container(form::note(theme, tr("No results found"))).padding([12, 8]));
            }
            let mut field = crate::controls::field(
                theme,
                filter_search(which).unwrap_or_default(),
                search,
                &self.s.filter,
                false,
                true,
            )
            .size(14)
            .padding(Padding {
                right: SEARCH_END,
                ..Padding::from([8.0, 12.0])
            })
            .on_input(|words| message(Event::Filter(words)));
            if let Some(first) = first {
                field = field.on_submit(first);
            }
            let field = self.searched(
                field.into(),
                (!self.s.filter.is_empty()).then(|| message(Event::Filter(String::new()))),
            );
            iced::widget::opaque(
                container(
                    column![field, scroll_view(rows).height(Length::Shrink)].spacing(form::TIGHT),
                )
                .padding(8)
                .max_height(PICKS_TALL)
                .width(Length::Fill)
                .style(crate::controls::menu_panel(theme)),
            )
        });
        Popover::new(base, list, Side::Below)
            .width(Width::Own(PICKS))
            .right()
            .gap(4.0)
            .outside(toggle)
            .into()
    }

    /// A row of Audit Log in its card: what it was done to, in the colour of
    /// what was done, the moderator's avatar, who did what, when, and its
    /// arrow; open, its lines under it, numbered in that colour. The avatar
    /// opens the moderator's profile, and a right click on it their menu.
    fn audit_row(self, page: &'a AuditLogPage, index: usize) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let entry = &page.rows[index];
        let twelve_hour = self.cx.layout.prefs.twelve_hour_clock;
        let now = clock::now_ms() / 1000;
        let when =
            |seconds: u64| backcord_iced_kit::i18n::t(clock::calendar(seconds, now, twelve_hour));
        let (start, end) = (when(entry.start), when(entry.end));
        // A row of several entries gives when the first and the last
        // were, as Discord's does.
        let time = if start == end {
            start
        } else {
            format!("{start}—{end}")
        };
        let actor = entry
            .actor
            .and_then(|at| page.actors.get(at as usize))
            .map(|(id, user)| (id, user));
        let who: Element<'a, Message> = match actor {
            Some((id, user)) => mouse_area(key_button(
                user.name.as_str(),
                theme.text,
                AVATAR / 2.0,
                Some(message(Event::MemberLocal(people::Event::Open(id.clone())))),
                button(face(self.cx, &user.avatar, &user.name, AVATAR))
                    .padding(0)
                    .on_press(message(Event::MemberLocal(people::Event::Open(id.clone()))))
                    .style(|_, _| button::Style::default()),
            ))
            .on_right_press(message(Event::MemberLocal(people::Event::Menu(id.clone()))))
            .into(),
            None if matches!(entry.action, 143..=146) => {
                let accent = theme.accent;
                container(self.cx.look.glyph(Icon::Robot, 24, theme.on_accent))
                    .center(AVATAR)
                    .style(move |_| rounded(accent, AVATAR / 2.0))
                    .into()
            }
            None => face(self.cx, "", "", AVATAR),
        };
        // The row to the keyboard's reader: who, and when.
        let said = match actor {
            Some((_, user)) => format!("{}, {time}", user.name),
            None => time.clone(),
        };
        let expandable = !entry.lines.is_empty();
        let open = page.open == Some(index);
        let colour = audit_ink(theme, entry.kind);
        let mut head = row![
            self.cx.look.glyph(audit_icon(entry.action), 24, colour),
            who,
            column![
                container(self.audit_words(&entry.title, 16, theme.secondary, now))
                    .width(Length::Fill)
                    .clip(true),
                text(time)
                    .size(14)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if expandable {
            head = head.push(self.cx.look.glyph(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                20,
                theme.muted,
            ));
        }
        let lit = theme.wash(0.04);
        let head = button(head)
            .padding([10, 16])
            .width(Length::Fill)
            .on_press_maybe(expandable.then(|| audit(AuditInput::Toggle(index))))
            .style(crate::controls::lit_style(open.then_some(lit), lit, 4.0));
        let toggle = expandable.then(|| audit(AuditInput::Toggle(index)));
        let head = key_button(said, theme.text, 4.0, toggle, head);
        let mut card = column![head];
        if open {
            let mut lines = column![].spacing(8).padding(Padding {
                left: LINES_INDENT,
                ..Padding::new(12.0)
            });
            for (number, line) in entry.lines.iter().enumerate() {
                lines = lines.push(
                    row![
                        text(format!("{:02}—", number + 1))
                            .size(14)
                            .font(SEMIBOLD)
                            .color(colour),
                        container(self.audit_words(&line.words, 14, theme.secondary, now))
                            .width(Length::Fill)
                    ]
                    .spacing(6),
                );
                let roles = audit_lists_roles(&line.words);
                for item in &line.items {
                    let item = if roles { item.clone() } else { audit_own(item) };
                    let item = text(item)
                        .size(14)
                        .color(theme.muted)
                        .wrapping(text::Wrapping::WordOrGlyph);
                    lines = lines.push(container(item).padding(Padding {
                        left: ITEM_INDENT,
                        ..Padding::ZERO
                    }));
                }
            }
            card = card.push(lines);
        }
        let (ground, edge) = (theme.wash(0.02), theme.line);
        container(card)
            .padding(4)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: crate::style::edge(edge, 8.0),
                ..Default::default()
            })
            .into()
    }

    /// A list's empty state, as Discord's: a picture, made of three icons on
    /// their discs, the middle one's the largest, a heading and what it
    /// means, centred in the room there is.
    fn empty(
        self,
        icons: [Icon; 3],
        heading: &'a str,
        words: impl iced::widget::text::IntoFragment<'a>,
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let disc = |icon: Icon, side: f32, glyph: u32, ink: Color, ground: Color| {
            container(look.glyph(icon, glyph, ink))
                .center(side)
                .style(move |_| rounded(ground, side / 2.0))
        };
        let [left, middle, right] = icons;
        let picture = row![
            disc(left, EMPTY_SIDE, 22, theme.muted, theme.wash(0.05)),
            disc(
                middle,
                EMPTY_DISC,
                48,
                theme.accent,
                faded(theme.accent, 0.16)
            ),
            disc(right, EMPTY_SIDE, 22, theme.muted, theme.wash(0.05)),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        container(
            column![
                picture,
                Space::new().height(8),
                text(heading).size(20).font(SEMIBOLD).color(theme.text),
                text(words)
                    .size(14)
                    .color(theme.secondary)
                    .align_x(Alignment::Center),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .into()
    }

    fn audit_words(
        self,
        words: &'a AuditWords,
        size: u32,
        ink: Color,
        now: u64,
    ) -> Element<'a, Message> {
        audit_sentence(self.cx, words, size, ink, now)
    }
}

/// A sentence of Audit Log's in `ink`, its names and times in bold in the
/// text's ink; Mod View's too.
pub(crate) fn audit_sentence<'a>(
    cx: Ctx<'a>,
    words: &'a AuditWords,
    size: u32,
    ink: Color,
    now: u64,
) -> Element<'a, Message> {
    let strong = cx.look.theme.text;
    let twelve_hour = cx.layout.prefs.twelve_hour_clock;
    let spans: Vec<Span<'a, (), iced::Font>> = words
        .spans()
        .filter_map(|piece| match piece {
            AuditSpan::Text(words) => Some(span(audit_text(words)).color(ink)),
            AuditSpan::Bold("") => None,
            AuditSpan::Bold(words) => {
                let words = if AUDIT_UNNAMED.contains(&words) {
                    audit_own(words)
                } else {
                    words.to_owned()
                };
                Some(span(words).font(BOLD).color(strong))
            }
            AuditSpan::Own(words) => Some(span(audit_own(words)).font(BOLD).color(strong)),
            AuditSpan::Time(seconds) => Some(
                span(backcord_iced_kit::i18n::t(clock::calendar(
                    seconds,
                    now,
                    twelve_hour,
                )))
                .font(BOLD)
                .color(strong),
            ),
        })
        .collect();
    rich_text(spans)
        .size(size)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

/// What Audit Log's says for someone or something with no name; the other
/// names stay as they are.
const AUDIT_UNNAMED: [&str; 3] = ["Unknown User", "Unknown Integration", "[empty]"];

/// Audit Log's own words, in the window's language. The table has a word
/// that means something else on its own ("Disabled" as a list's "none",
/// "Reset" as a button) with a space after it for the log.
fn audit_own(words: &str) -> String {
    use backcord_iced_kit::i18n::{known, t};
    let for_the_log = format!("{words} ");
    if known(&for_the_log) {
        t(for_the_log).trim_end().to_owned()
    } else {
        t(words)
    }
}

/// Whether a line's items are roles' names, rather than permissions or
/// settings in the log's own words.
fn audit_lists_roles(words: &AuditWords) -> bool {
    words.spans().any(|piece| match piece {
        AuditSpan::Text(words) | AuditSpan::Own(words) => {
            matches!(words.trim(), "a role" | "some roles")
        }
        _ => false,
    })
}

/// The words between a sentence of Audit Log's names, in the window's
/// language, keeping the spaces around them.
fn audit_text(words: &str) -> String {
    use backcord_iced_kit::i18n::{t, tr};
    // "Changed the name from ", whose first words the table has alone.
    if let Some(changed) = words.strip_suffix(" from ") {
        return t(changed) + tr(" from ");
    }
    let said = t(words);
    let bare = words.trim();
    if said != words || bare.is_empty() {
        return said;
    }
    words.replacen(bare, &t(bare), 1)
}

/// Previous, where it is and Next, as Bans' and Members' footers have
/// them: "Page 2 of 3", or `bare` "2 of 3"; Next waits while `more` is
/// false.
pub(super) fn pager<'a>(
    theme: &Theme,
    page: usize,
    pages: usize,
    bare: bool,
    more: bool,
    go: impl Fn(usize) -> Message,
) -> Element<'a, Message> {
    let at = if bare {
        format!("{} {} {pages}", page + 1, backcord_iced_kit::i18n::tr("of"))
    } else {
        backcord_iced_kit::i18n::t(format!("Page {} of {pages}", page + 1))
    };
    row![
        action(
            theme,
            backcord_iced_kit::i18n::tr("Previous"),
            Kind::Ghost,
            (page > 0).then(|| go(page - 1)),
        ),
        text(at).size(14).color(theme.secondary),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Next"),
            Kind::Ghost,
            (more && page + 1 < pages).then(|| go(page + 1)),
        ),
    ]
    .spacing(if bare { 8 } else { 12 })
    .align_y(Alignment::Center)
    .into()
}

/// A text of several lines, each line translated on its own, since the
/// table holds one line an entry.
fn tr_lines(english: &'static str) -> String {
    english
        .split('\n')
        .map(backcord_iced_kit::i18n::tr)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{AUDIT_GAP, AUDIT_ROW, AuditList, audit_own};
    use crate::sync::Scroll;

    /// However many entries were loaded, only those in view are built, each
    /// at its measured height.
    #[test]
    fn a_long_audit_log_builds_only_the_rows_in_view() {
        let mut list = AuditList::default();
        let tops = list.tops(0..5000);
        let (first, last) = AuditList::in_view(&tops, list.part(800.0));
        assert!(first == 0 && last < 30, "{first}..{last}");
        let part = Scroll {
            offset: tops[2000],
            height: 800.0,
        };
        let (first, last) = AuditList::in_view(&tops, part);
        assert!(first < 2000 && last > 2005 && last - first < 40);
        // Scrolled past what a shorter list has, its end shows.
        let short = list.tops(0..3);
        assert_eq!(AuditList::in_view(&short, part), (0, 3));
        assert_eq!(AuditList::in_view(&list.tops(0..0), part), (0, 0));

        list.heights.insert(1, 200.0);
        let row = AUDIT_ROW + AUDIT_GAP;
        assert_eq!(list.tops(0..3), [0.0, row, row + 200.0, row * 2.0 + 200.0]);
    }

    /// The words Audit Log's says in bold are in the table, in the form
    /// the log reads, and the space some have there doesn't show.
    #[test]
    fn audit_logs_own_words_have_their_italian() {
        use backcord_iced_kit::i18n::known;
        for words in [
            "Granted", "Denied", "Reset", "Cleared", "Enabled", "Disabled", "on", "off", "never",
            "true", "false", "a day", "a member", "Public", "Closed",
        ] {
            assert!(known(words) || known(&format!("{words} ")), "{words}");
            assert_eq!(audit_own(words), words);
        }
    }
}
