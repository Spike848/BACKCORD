//! The account's popover, with its Discord look, and the custom status's
//! dialog. The popover opens over the account card when its picture or name
//! is clicked: the account as Discord's own card shows it, Edit Profile,
//! the Discord status to choose, the custom status, Copy User ID and User
//! Settings. The dialog sets the custom status: an emoji from the picker,
//! words, and when it clears.

use backcord_core::{
    application::{Action, AppState, ClearAfter},
    chat::Presence,
};
use iced::{
    Alignment, Element, Length, Padding, Point, Task,
    widget::{Space, button, column, container, opaque, operation, row, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Check, Item, Kind, Light, action, placed},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::dialog,
    fonts::BOLD,
    form,
    people::StatusInk,
    pictures::{Icon, Mark},
    settings::alert_extras_page::{self, AlertExtras},
    style::{corners, hex, rounded},
    theme::rgb,
    widgets::{
        Anchor, Pic, Place,
        press::{Role, key_button, press},
    },
};

/// The popover's width, its banner's height, its rows' and its status
/// dot's, the dialog's width, and its field's id.
const POPOVER: f32 = 300.0;
const BANNER: f32 = 80.0;
const ROW: f32 = 40.0;
/// Switch Accounts' saved accounts: about six rows, the rest by the wheel.
const SAVED_LIST_HEIGHT: f32 = 230.0;
const DOT: f32 = 20.0;
const DIALOG: f32 = 460.0;
pub const FIELD: &str = "status-text";
/// Bot Accounts: its token's field.
const BOT_FIELD: &str = "bot-token";
/// The most statuses Status Presets keeps.
const MOST_PRESETS: usize = 20;
/// What Clear After offers, as minutes where it's a time.
const CLEAR: [&str; 5] = ["Never", "30 min", "1 hour", "4 hours", "Today"];
/// How long Idle, Do Not Disturb and Invisible last, as Discord's status
/// menu offers: minutes, or none for Forever.
const DURATIONS: [(&str, Option<u64>); 6] = [
    ("For 15 Minutes", Some(15)),
    ("For 1 Hour", Some(60)),
    ("For 8 Hours", Some(8 * 60)),
    ("For 24 Hours", Some(24 * 60)),
    ("For 3 Days", Some(3 * 24 * 60)),
    ("Forever", None),
];
/// Discord's statuses: its key, name and what it means.
const STATUSES: [(&str, &str, &str); 4] = [
    ("online", "Online", ""),
    ("idle", "Idle", ""),
    (
        "dnd",
        "Do Not Disturb",
        "You won't get message notifications.",
    ),
    ("invisible", "Invisible", "You'll appear offline."),
];

#[derive(Clone, Debug)]
pub enum Event {
    /// The account card's picture or name: the popover opens, or closes.
    Toggle,
    Close,
    /// The status row: its choices show or go.
    Expand,
    Choose(&'static str),
    /// A status's chevron: how long it lasts shows, or goes.
    Durations(&'static str),
    /// A status for a while, in minutes, or Forever with none.
    ChooseFor(&'static str, Option<u64>),
    EditProfile,
    CustomStatus,
    CopyId,
    Settings,
    /// Plugins Shortcut: Settings' Plugins.
    Plugins,
    /// Switch Accounts: the accounts kept show or go.
    Accounts,
    /// A saved account, by its id, to switch to.
    SwitchTo(String),
    /// To the sign-in, for another account.
    AddAccount,
    /// To the sign-in, for the saved account with this id, which Discord
    /// signed out.
    LogInAgain(String),
    /// Forgets a saved account, by its id.
    ForgetAccount(String),
    /// Bot Accounts: Add a Bot Account's field shows or goes, what's
    /// written in it, its Add, and how adding went.
    BotField,
    BotToken(Hidden),
    AddBot,
    BotAdded(Result<String, String>),
    /// Account Windows: a saved account, by its id, in a window of its own.
    OpenWindow(String),
    /// Focus Mode's row: on, or off.
    FocusMode,
    /// The question turning Focus Mode on in Do Not Disturb asks: Okay
    /// switches to Online too, No thanks stays.
    FocusOnline(bool),
    /// Break Timer's row: its breaks show or go.
    Breaks,
    // The dialog.
    Text(String),
    /// The emoji's button, where it was pressed.
    Emoji,
    RemoveEmoji,
    ClearAfter(usize),
    Save,
    Clear,
    Cancel,
    /// Status Presets: a kept status set at once, the draft kept as one,
    /// and one forgotten, by its place.
    UsePreset(usize),
    /// Modes: one set, the state now kept as one, one forgotten.
    UseMode(usize),
    KeepMode,
    ForgetMode(usize),
    KeepPreset,
    ForgetPreset(usize),
}

/// Turns Focus Mode on or off and keeps it, as Settings → Notifications'
/// switch does.
fn set_focus_mode(cx: &mut Cx<'_>, on: bool) {
    cx.layout.prefs.focus_mode = on;
    cx.keep("focus_mode", on);
}

fn message(event: Event) -> Message {
    Message::Status(event)
}

/// A custom status's emoji as the editor and Discord's settings write it:
/// `name:id` for a server's, the character for a standard one.
fn emoji_key(custom: &backcord_core::chat::CustomStatus) -> Option<String> {
    match (&custom.emoji, &custom.emoji_id) {
        (Some(name), Some(id)) => Some(format!("{name}:{id}")),
        (Some(emoji), None) => Some(emoji.clone()),
        _ => None,
    }
}

/// Whether Bot Accounts is on, as the window's settings keep it.
fn bot_accounts(prefs: &crate::layout::Prefs) -> bool {
    prefs
        .tweaks
        .get(backcord_core::tweaks::Tweak::BotAccounts.key())
        .copied()
        .unwrap_or(false)
}

/// Bot Accounts: a token as it's typed, which no log line of an event tells.
#[derive(Clone)]
pub struct Hidden(pub String);

impl std::fmt::Debug for Hidden {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("..")
    }
}

/// The popover, while it's open.
#[derive(Default)]
pub struct AccountPopover {
    expanded: bool,
    /// The status whose durations show.
    durations: Option<&'static str>,
    /// Switch Accounts' list shows.
    accounts: bool,
    /// Turning Focus Mode on in Do Not Disturb asks about going Online.
    focus_asks: bool,
    /// Break Timer's breaks show.
    breaks: bool,
    /// Bot Accounts: the token being written, while its field shows; kept
    /// only here.
    bot: Option<String>,
}

/// The popover and the dialog, while each is open.
#[derive(Default)]
pub struct Status {
    pub popover: Option<AccountPopover>,
    pub draft: Option<Draft>,
}

/// What the dialog holds while it's open: the core keeps only its saving.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub text: String,
    /// A Unicode emoji, or a custom one's `name:id`, as the picker gives it.
    pub emoji: Option<String>,
    pub clear: usize,
}

impl Status {
    /// What's done in the popover and the dialog; User Settings and the
    /// emoji's button are the root's (`App::status_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::Toggle => {
                if self.popover.take().is_none() {
                    self.popover = Some(AccountPopover::default());
                    cx.dispatch(Action::LoadOwnProfile);
                    cx.dispatch(Action::LoadAccounts);
                }
            }
            Event::Close => self.popover = None,
            Event::Expand => {
                if let Some(popover) = &mut self.popover {
                    popover.expanded = !popover.expanded;
                }
                return Task::none();
            }
            Event::Choose(status) => {
                self.popover = None;
                cx.dispatch(Action::SetStatus(status.to_owned()));
            }
            Event::Durations(status) => {
                if let Some(popover) = &mut self.popover {
                    popover.durations = (popover.durations != Some(status)).then_some(status);
                }
                return Task::none();
            }
            Event::ChooseFor(status, minutes) => {
                self.popover = None;
                cx.dispatch(match minutes {
                    Some(minutes) => Action::SetStatusFor(status.to_owned(), minutes),
                    None => Action::SetStatus(status.to_owned()),
                });
            }
            Event::EditProfile => {
                self.popover = None;
                cx.dispatch(Action::EditProfile);
            }
            Event::CustomStatus => {
                self.popover = None;
                cx.dispatch(Action::OpenStatusEditor);
            }
            Event::CopyId => {
                self.popover = None;
                let id = cx.state().discord_user.clone().unwrap_or_default();
                return iced::clipboard::write(id);
            }
            // The root opens Settings.
            Event::Settings | Event::Plugins => self.popover = None,
            Event::Accounts => {
                if let Some(popover) = &mut self.popover {
                    popover.accounts = !popover.accounts;
                }
                return Task::none();
            }
            Event::SwitchTo(id) => {
                self.popover = None;
                cx.dispatch(Action::SwitchAccount(Some(id)));
            }
            Event::AddAccount => {
                self.popover = None;
                // One more would drop the least recently used.
                if cx.state().accounts_full() {
                    cx.dispatch(Action::Notice(backcord_iced_kit::i18n::t(format!(
                        "BACKCORD keeps {} accounts at most. Forget one in Switch Accounts first.",
                        backcord_core::backcord_discord::token::MOST_SAVED
                    ))));
                    return Task::none();
                }
                cx.dispatch(Action::SwitchAccount(None));
            }
            // The root types what it signs in with (`App::status_event`).
            Event::LogInAgain(_) => {
                self.popover = None;
                cx.dispatch(Action::SwitchAccount(None));
            }
            Event::ForgetAccount(id) => {
                cx.request(crate::ctx::Request::AccountForgotten(id.clone()));
                cx.dispatch(Action::ForgetAccount(id));
            }
            Event::BotField => {
                if let Some(popover) = &mut self.popover {
                    popover.bot = match popover.bot {
                        Some(_) => None,
                        None => Some(String::new()),
                    };
                    if popover.bot.is_some() {
                        return operation::focus(BOT_FIELD);
                    }
                }
                return Task::none();
            }
            Event::BotToken(Hidden(token)) => {
                if let Some(popover) = &mut self.popover
                    && popover.bot.is_some()
                {
                    popover.bot = Some(token);
                }
                return Task::none();
            }
            Event::AddBot => {
                let token = self
                    .popover
                    .as_mut()
                    .and_then(|popover| popover.bot.take())
                    .unwrap_or_default();
                if token.trim().is_empty() || !bot_accounts(&cx.layout.prefs) {
                    return Task::none();
                }
                cx.dispatch(Action::Notice(
                    backcord_iced_kit::i18n::tr("Checking the bot's token...").to_owned(),
                ));
                return Task::perform(backcord_core::botlogin::add(token), |added| {
                    message(Event::BotAdded(added))
                });
            }
            Event::BotAdded(added) => {
                cx.dispatch(Action::Notice(backcord_iced_kit::i18n::t(
                    added.unwrap_or_else(|error| error),
                )));
                cx.dispatch(Action::LoadAccounts);
                return Task::none();
            }
            Event::OpenWindow(id) => {
                self.popover = None;
                let notice = match open_window(cx.client.root(), &id) {
                    Ok(()) => {
                        backcord_iced_kit::i18n::tr("Opening the account in another window...")
                            .to_owned()
                    }
                    Err(error) => format!(
                        "{} {error}",
                        backcord_iced_kit::i18n::tr("Could not open another window:")
                    ),
                };
                cx.dispatch(Action::Notice(notice));
                return Task::none();
            }
            Event::FocusMode => {
                let on = !cx.layout.prefs.focus_mode;
                if on
                    && cx.state().do_not_disturb()
                    && let Some(popover) = &mut self.popover
                {
                    popover.focus_asks = true;
                    return Task::none();
                }
                set_focus_mode(cx, on);
            }
            Event::FocusOnline(online) => {
                if let Some(popover) = &mut self.popover {
                    popover.focus_asks = false;
                }
                set_focus_mode(cx, true);
                if online {
                    cx.dispatch(Action::SetStatus("online".into()));
                }
            }
            Event::Breaks => {
                if let Some(popover) = &mut self.popover {
                    popover.breaks = !popover.breaks;
                }
                return Task::none();
            }
            Event::Text(text) => {
                if let Some(draft) = &mut self.draft {
                    draft.text = text;
                }
                return Task::none();
            }
            // The root opens the picker beside it.
            Event::Emoji => {}
            Event::RemoveEmoji => {
                if let Some(draft) = &mut self.draft {
                    draft.emoji = None;
                }
                return Task::none();
            }
            Event::ClearAfter(index) => {
                if let Some(draft) = &mut self.draft {
                    draft.clear = index;
                }
                return Task::none();
            }
            Event::Save => {
                let Some(draft) = self.draft.clone() else {
                    return Task::none();
                };
                cx.dispatch(Action::SetCustomStatus {
                    emoji: draft.emoji,
                    text: draft.text,
                    clear_after: match draft.clear {
                        1 => ClearAfter::Minutes(30),
                        2 => ClearAfter::Minutes(60),
                        3 => ClearAfter::Minutes(240),
                        4 => ClearAfter::Today,
                        _ => ClearAfter::Never,
                    },
                });
            }
            Event::Clear => cx.dispatch(Action::ClearCustomStatus),
            Event::UseMode(at) => {
                let Some(mode) = cx.layout.prefs.modes.get(at).cloned() else {
                    return Task::none();
                };
                self.popover = None;
                cx.dispatch(Action::SetStatus(mode.status));
                match mode.custom {
                    Some((emoji, text)) => cx.dispatch(Action::SetCustomStatus {
                        emoji,
                        text,
                        clear_after: ClearAfter::Never,
                    }),
                    None => cx.dispatch(Action::ClearCustomStatus),
                }
                set_focus_mode(cx, mode.focus);
            }
            Event::KeepMode => {
                let state = cx.state();
                let status = state
                    .discord_presence
                    .clone()
                    .unwrap_or_else(|| "online".into());
                let custom = state
                    .custom_status
                    .as_ref()
                    .map(|custom| (emoji_key(custom), custom.text.clone()));
                let focus = cx.layout.prefs.focus_mode;
                let name = STATUSES
                    .iter()
                    .find(|(key, _, _)| *key == status)
                    .map_or("Online", |(_, name, _)| *name);
                let mut label = backcord_iced_kit::i18n::tr(name).to_owned();
                if let Some((_, words)) = &custom
                    && !words.is_empty()
                {
                    label = format!("{label} · {words}");
                }
                if focus {
                    label = format!("{label} · {}", backcord_iced_kit::i18n::tr("Focus Mode"));
                }
                let mode = crate::layout::Mode {
                    label,
                    status,
                    custom,
                    focus,
                };
                let modes = &mut cx.layout.prefs.modes;
                if modes.len() >= 12 || modes.contains(&mode) {
                    return Task::none();
                }
                modes.push(mode);
                let modes = modes.clone();
                cx.keep("modes", modes);
            }
            Event::ForgetMode(at) => {
                let modes = &mut cx.layout.prefs.modes;
                if at < modes.len() {
                    modes.remove(at);
                }
                let modes = modes.clone();
                cx.keep("modes", modes);
            }
            Event::UsePreset(at) => {
                let Some((emoji, text)) = cx.layout.prefs.status_presets.get(at).cloned() else {
                    return Task::none();
                };
                cx.dispatch(Action::SetCustomStatus {
                    emoji,
                    text,
                    clear_after: ClearAfter::Never,
                });
            }
            Event::KeepPreset => {
                let Some(draft) = &self.draft else {
                    return Task::none();
                };
                let kept = (draft.emoji.clone(), draft.text.trim().to_owned());
                let presets = &mut cx.layout.prefs.status_presets;
                if (kept.0.is_none() && kept.1.is_empty())
                    || presets.contains(&kept)
                    || presets.len() >= MOST_PRESETS
                {
                    return Task::none();
                }
                presets.push(kept);
                let presets = presets.clone();
                cx.keep("status_presets", presets);
            }
            Event::ForgetPreset(at) => {
                let presets = &mut cx.layout.prefs.status_presets;
                if at < presets.len() {
                    presets.remove(at);
                }
                let presets = presets.clone();
                cx.keep("status_presets", presets);
            }
            Event::Cancel => {
                cx.dispatch(Action::CloseStatusEditor);
                cx.request(Request::Focus(Focus::Default));
            }
        }
        cx.touch();
        Task::none()
    }

    /// Takes in the core's dialog: opening it starts from the status there
    /// is, and its field takes the keys.
    pub fn sync(&mut self, state: &AppState) -> Task<Message> {
        match (&state.status_editor, &self.draft) {
            (Some(_), None) => {
                let current = state.custom_status.as_ref();
                self.draft = Some(Draft {
                    text: current
                        .map(|status| status.text.clone())
                        .unwrap_or_default(),
                    emoji: current.and_then(emoji_key),
                    clear: 0,
                });
                operation::focus(FIELD)
            }
            (None, Some(_)) => {
                self.draft = None;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// The emoji the picker gave, for the status.
    pub fn emoji(&mut self, key: String) {
        if let Some(draft) = &mut self.draft {
            draft.emoji = Some(key);
        }
    }
}

/// The popover over the account card, its foot 4 px above it.
pub fn popover_view<'a>(status: &'a Status, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: status, cx }.popover()
}

impl<'a> View<'a> {
    fn popover(self) -> Option<Element<'a, Message>> {
        let popover = self.s.popover.as_ref()?;
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let account = self.cx.account;
        let profile = state.account_profile.as_deref();
        let inks = crate::profile::look::Inks::new(
            theme,
            profile.and_then(|profile| profile.theme),
            theme.panel,
        );
        let card = self.cx.profiles.account.as_ref().map(|(_, shown)| shown);
        let status = state.discord_presence.as_deref().unwrap_or("online");
        let mut body = column![].spacing(12).padding(Padding {
            top: 8.0,
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        });
        let custom = state.custom_status.is_some();
        // Discord's card says the custom status itself.
        if custom && card.is_none() {
            body = body.push(self.cx.status_line(
                &account.status,
                StatusInk::under_name(self.cx.look.theme, 1.0).playing(true),
            ));
        }
        // The card lists its activities itself; without it, what it plays.
        if let Some(playing) = state
            .discord_playing
            .as_ref()
            .filter(|_| card.is_none_or(|shown| shown.look.activities.is_empty()))
        {
            body = body.push(self.playing_card(playing));
        }
        let mut first = column![self.popover_row(
            backcord_iced_kit::i18n::tr("Edit Profile"),
            Icon::Pencil,
            message(Event::EditProfile)
        )]
        .spacing(4);
        let line = theme.line;
        first = first.push(
            container(Space::new())
                .width(Length::Fill)
                .height(1)
                .style(move |_| rounded(line, 0)),
        );
        first = first.push(self.status_row(status, popover.expanded));
        if popover.expanded {
            let mut options = column![].spacing(2);
            for (key, name, note) in STATUSES {
                options = options.push(self.status_option(
                    key,
                    backcord_iced_kit::i18n::tr(name),
                    backcord_iced_kit::i18n::tr(note),
                    key == status,
                    popover.durations == Some(key),
                ));
                if popover.durations == Some(key) {
                    for (label, minutes) in DURATIONS {
                        options = options.push(self.duration_option(key, label, minutes));
                    }
                }
            }
            first = first.push(options);
        }
        first = first.push(self.focus_row(popover.focus_asks));
        if alert_extras_page::is_on(&self.cx.layout.prefs, AlertExtras::BreakTimer) {
            first = first.push(self.break_row(popover.breaks));
        }
        // Modes: each kept mode, set with a click, and Save Current as Mode.
        if self.cx.layout.prefs.modes_on.unwrap_or(false) {
            let theme = self.cx.look.theme;
            for (at, mode) in self.cx.layout.prefs.modes.iter().enumerate() {
                let pick = button(
                    row![
                        self.cx.look.glyph(Icon::Users, 16, theme.secondary),
                        text(mode.label.as_str()).size(14).color(theme.secondary),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding([6, 8])
                .width(Length::Fill)
                .style(controls::lit_style(None, theme.active, 4.0))
                .on_press(message(Event::UseMode(at)));
                let pick = key_button(
                    mode.label.as_str(),
                    theme.text,
                    4.0,
                    Some(message(Event::UseMode(at))),
                    pick,
                );
                let forget = iced::widget::tooltip(
                    key_button(
                        backcord_iced_kit::i18n::tr("Remove"),
                        theme.text,
                        4.0,
                        Some(message(Event::ForgetMode(at))),
                        button(self.cx.look.glyph(Icon::X, 14, theme.muted).exact())
                            .padding(4)
                            .style(controls::lit_style(None, theme.active, 4.0))
                            .on_press(message(Event::ForgetMode(at))),
                    ),
                    controls::tip(theme, backcord_iced_kit::i18n::tr("Remove")),
                    iced::widget::tooltip::Position::Top,
                );
                first = first.push(row![pick, forget].align_y(Alignment::Center));
            }
            first = first.push(self.popover_row(
                backcord_iced_kit::i18n::tr("Save Current as Mode"),
                Icon::Plus,
                message(Event::KeepMode),
            ));
        }
        first = first.push(self.popover_row(
            if custom {
                backcord_iced_kit::i18n::tr("Change custom status")
            } else {
                backcord_iced_kit::i18n::tr("Set a custom status")
            },
            Icon::SmilePlus,
            message(Event::CustomStatus),
        ));
        let mut second = column![].spacing(4);
        if state.discord_user.is_some() {
            second = second.push(self.popover_row(
                backcord_iced_kit::i18n::tr("Copy User ID"),
                Icon::Copy,
                message(Event::CopyId),
            ));
        }
        second = second.push(self.popover_row(
            backcord_iced_kit::i18n::tr("User Settings"),
            Icon::Settings,
            message(Event::Settings),
        ));
        if backcord_core::tweaks::Tweak::PluginsButton.on() {
            second = second.push(self.popover_row(
                backcord_iced_kit::i18n::tr("Plugins"),
                Icon::CirclePlus,
                message(Event::Plugins),
            ));
        }
        if state.discord_user.is_some() {
            second = second.push(self.accounts_row(popover.accounts));
            if popover.accounts {
                let mut saved_list = column![].spacing(2);
                // Those Discord signed out keep their places among them.
                let mut ended = state.signed_out_accounts.iter().peekable();
                for (index, saved) in state.saved_accounts.iter().enumerate() {
                    while let Some(account) = ended.next_if(|account| account.before <= index) {
                        saved_list = saved_list.push(self.ended_account(account));
                    }
                    if state.discord_user.as_deref() != Some(saved.id.as_str()) {
                        saved_list = saved_list.push(self.saved_account(saved));
                    }
                }
                for account in ended {
                    saved_list = saved_list.push(self.ended_account(account));
                }
                // Many accounts scroll, by the wheel, under a few rows' height.
                let saved_list = iced::widget::scrollable(saved_list).direction(
                    iced::widget::scrollable::Direction::Vertical(crate::widgets::no_bar()),
                );
                let mut accounts =
                    column![container(saved_list).max_height(SAVED_LIST_HEIGHT)].spacing(2);
                accounts = accounts.push(self.popover_row(
                    backcord_iced_kit::i18n::tr("Add an Account"),
                    Icon::UserPlus,
                    message(Event::AddAccount),
                ));
                // Bot Accounts: a bot's token, kept beside the accounts.
                if bot_accounts(&self.cx.layout.prefs) {
                    accounts = accounts.push(self.popover_row(
                        backcord_iced_kit::i18n::tr("Add a Bot Account"),
                        Icon::CirclePlus,
                        message(Event::BotField),
                    ));
                    if let Some(token) = &popover.bot {
                        accounts = accounts.push(self.bot_field(token));
                    }
                }
                second = second.push(accounts);
            }
        }
        let raised = theme.raised;
        body = body.push(group(first, raised)).push(group(second, raised));
        // Its own card, as Discord's popover shows it; until the profile
        // comes, its banner, avatar and name.
        let card: Element<'a, Message> = match card {
            Some(shown) => crate::profile::account_card(self.cx, shown, POPOVER, body.into()),
            None => container(column![self.popover_header(None, &inks), body])
                .width(POPOVER)
                .style(crate::profile::frame_style(inks, theme.line, 8.0, true))
                .into(),
        };
        // Over the account panel, or under it at the top with Free
        // Layout, at its left edge; Place keeps it in the window.
        let layout = self.cx.layout;
        let left = crate::free_layout::card_column_x(layout, self.cx.look.window.width)
            + crate::account::INSET;
        let height = self.cx.look.window.height;
        let top = crate::free_layout::card_top(layout);
        let (at, room) = if top {
            let top = crate::account::HEIGHT + crate::account::INSET + 4.0;
            (top, height - top - 8.0)
        } else {
            let bottom = height - crate::account::HEIGHT - crate::account::INSET - 4.0;
            (bottom, bottom - 8.0)
        };
        // Taller than the window leaves it, the card scrolls by the wheel.
        let card = container(iced::widget::scrollable(card).direction(
            iced::widget::scrollable::Direction::Vertical(crate::widgets::no_bar()),
        ))
        // Where Tab's places in it begin.
        .id(iced::widget::Id::new(backcord_iced_kit::popover::POPUP))
        .max_height(room.max(120.0));
        // Out of the corner by the account it's of.
        let down = if top { 0.0 } else { 1.0 };
        let card = crate::widgets::motion::grow_from(opaque(card), 0.0, down);
        let place = Place::new(card, Point::new(left, at), 8.0);
        Some(if top {
            place.into()
        } else {
            place.anchor(Anchor::Bottom).into()
        })
    }

    /// The popover's top, as Discord's card: the banner (its picture, else
    /// its colour, the theme's, the avatar's or the sunken grey), the
    /// avatar with its decoration and status on a ring of the card's
    /// ground, and the name in its style with the server tag.
    fn popover_header(
        self,
        card: Option<&'a crate::profile::Shown>,
        inks: &crate::profile::look::Inks,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let account = self.cx.account;
        let profile = card.map(|shown| shown.look.profile());
        let ground = card
            .and_then(|shown| crate::profile::banner_ground(self.cx, shown))
            .map(hex)
            .or(inks.themed.then_some(inks.primary))
            .unwrap_or(theme.sunken);
        let top = corners([8.0, 8.0, 0.0, 0.0]);
        let mut banner = stack![
            container(Space::new())
                .width(Length::Fill)
                .height(BANNER)
                .style(move |_| rounded(ground, top))
        ];
        if let Some(picture) = card
            .zip(profile.and_then(|profile| profile.banner.as_deref()))
            .and_then(|(shown, url)| {
                crate::profile::profile_picture(
                    self.cx,
                    shown,
                    url,
                    POPOVER as u32,
                    BANNER as u32,
                    true,
                )
            })
        {
            banner = banner.push(
                Pic::new(picture, iced::Size::new(POPOVER, BANNER))
                    .radius_each([8.0, 8.0, 0.0, 0.0]),
            );
        }
        let ring = inks.ground;
        let mut face = stack![
            container(Space::new())
                .width(88)
                .height(88)
                .style(move |_| rounded(ring, 44)),
            container(
                self.cx.face(
                    crate::pictures::Face::new(account.avatar.as_deref(), &account.name, 80.0)
                        .decoration(
                            state
                                .cosmetics
                                .decoration(state.account_decoration.as_deref()),
                            true,
                        )
                )
            )
            .padding(4),
        ];
        let status = state.discord_presence.as_deref().unwrap_or("online");
        if let Some(dot) = self.cx.mark(Mark::Dot(presence(status), rgb(ring))) {
            face = face.push(placed(Pic::square(dot, DOT), 66.0, 65.0));
        }
        let mut name = row![match card {
            Some(shown) => crate::profile::body::profile_name(self.cx, shown, 20.0, inks.ink),
            None => crate::elide::elide(account.name.as_str())
                .size(20)
                .font(BOLD)
                .color(inks.ink)
                .into(),
        }]
        .spacing(6)
        .align_y(Alignment::Center);
        if let Some(tag) = profile.and_then(|profile| state.cosmetics.tag(profile.tag.as_ref())) {
            name = name.push(self.cx.tag_chip(
                &tag.text,
                tag.badge.as_deref(),
                crate::looks::Chip {
                    size: 12.0,
                    font: crate::fonts::SEMIBOLD,
                    height: 16.0,
                    pad: 4.0,
                    radius: 4.0,
                    fill: if inks.light {
                        crate::style::faded(iced::Color::WHITE, 0.24)
                    } else {
                        crate::style::MEMBER_HOVER
                    },
                    ink: if inks.themed { inks.ink } else { theme.text },
                },
                1.0,
            ));
        }
        stack![
            Space::new().width(Length::Fill).height(156),
            banner,
            placed(face, 12.0, 36.0),
            placed(
                // A long name is cut at the popover's edge.
                container(name)
                    .height(24)
                    .width(POPOVER - 32.0)
                    .clip(true)
                    .align_y(Alignment::Center),
                16.0,
                128.0
            ),
        ]
        .into()
    }

    /// The game this account plays, as Discord's popover shows it: what,
    /// and for how long when the game says when it started.
    fn playing_card(self, playing: &'a backcord_core::chat::Playing) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut lines = column![
            text(backcord_iced_kit::i18n::tr("Playing"))
                .size(12)
                .font(BOLD)
                .color(theme.secondary),
            crate::elide::elide(playing.name.as_str())
                .size(16)
                .font(crate::fonts::SEMIBOLD)
                .color(theme.text),
        ]
        .spacing(4);
        if let Some(started) = playing.started_ms {
            let lasted = played_for(self.cx.minute.saturating_mul(1000).saturating_sub(started));
            lines = lines.push(
                text(backcord_iced_kit::i18n::t(lasted))
                    .size(12)
                    .color(crate::style::good(theme)),
            );
        }
        let raised = theme.raised;
        container(lines)
            .padding(12)
            .height(80)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| rounded(raised, 8))
            .into()
    }

    /// A row of the popover's: its icon, its words.
    fn popover_row(self, label: &'a str, icon: Icon, pressed: Message) -> Element<'a, Message> {
        let row = self.cx.look.menu_item_sized(
            Item {
                picture: None,
                label: label.into(),
                icon: Some(icon),
                danger: false,
                slot: false,
                disabled: false,
                subtitle: None,
                check: Check::None,
            },
            Light::Pointer,
            pressed.clone(),
            ROW,
        );
        key_button(label, self.cx.look.theme.text, 4.0, Some(pressed), row)
    }

    /// Phoenix's Focus Mode, ticked while on; turned on in Do Not Disturb,
    /// it asks first whether to switch to Online, as Discord does.
    fn focus_row(self, asks: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let on = self.cx.layout.prefs.focus_mode;
        let row = self.cx.look.menu_item_sized(
            Item {
                picture: None,
                label: backcord_iced_kit::i18n::tr("Focus Mode").into(),
                icon: Some(Icon::BellOff),
                danger: false,
                slot: false,
                disabled: false,
                subtitle: Some(
                    backcord_iced_kit::i18n::tr("Disables desktop notifications & message sounds.")
                        .into(),
                ),
                check: Check::Box(on),
            },
            Light::Pointer,
            message(Event::FocusMode),
            ROW + 12.0,
        );
        let row = press(
            backcord_iced_kit::i18n::tr("Focus Mode"),
            Role::Switch(on),
            theme.text,
            Some(message(Event::FocusMode)),
        )
        .round(4.0, -1.0)
        .wrap(row);
        if !asks {
            return row;
        }
        let question = column![
            text(backcord_iced_kit::i18n::tr("Switch to Online?"))
                .size(14)
                .font(BOLD)
                .color(theme.text),
            text(backcord_iced_kit::i18n::tr(
                "With Focus Mode, BACKCORD will no longer show in-app, desktop notifications or play message sounds, just like with DND. Would you like to switch to Online?",
            ))
            .size(13)
            .color(theme.secondary),
            row![
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("No thanks"),
                    Kind::Plain,
                    Some(message(Event::FocusOnline(false))),
                )
                .small(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Okay"),
                    Kind::Primary,
                    Some(message(Event::FocusOnline(true))),
                )
                .small(),
            ]
            .spacing(8),
        ]
        .spacing(6)
        .padding([4, 8]);
        column![row, question].spacing(4).into()
    }

    /// Break Timer, which shows the breaks to take; while one goes, when it
    /// ends, and End the Break.
    fn break_row(self, expanded: bool) -> Element<'a, Message> {
        use crate::alert_extras;
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let label = backcord_iced_kit::i18n::tr("Break Timer");
        let ends = alert_extras::break_ends(prefs);
        let going = ends.is_some();
        let row = self.cx.look.menu_item_sized(
            Item {
                picture: None,
                label: label.into(),
                icon: Some(Icon::Clock),
                danger: false,
                slot: false,
                disabled: false,
                subtitle: Some(ends.map_or_else(
                    || backcord_iced_kit::i18n::tr("No notifications for a while").into(),
                    Into::into,
                )),
                check: Check::None,
            },
            Light::Pointer,
            message(Event::Breaks),
            ROW + 12.0,
        );
        let mut rows = column![key_button(
            label,
            theme.text,
            4.0,
            Some(message(Event::Breaks)),
            row,
        )]
        .spacing(2);
        if !expanded {
            return rows.into();
        }
        let option = |label: &'static str, event: alert_extras::Event| {
            let pressed = Message::AlertExtras(event);
            let row = button(text(label).size(14).color(theme.secondary))
                .padding(Padding {
                    top: 6.0,
                    right: 8.0,
                    bottom: 6.0,
                    left: 34.0,
                })
                .width(Length::Fill)
                .on_press(pressed.clone())
                .style(controls::lit_style(None, theme.active, 4.0));
            key_button(label, theme.text, 4.0, Some(pressed), row)
        };
        if going {
            rows = rows.push(option(
                backcord_iced_kit::i18n::tr("End the Break"),
                alert_extras::Event::EndBreak,
            ));
        } else {
            for (minutes, label) in alert_extras_page::BREAKS {
                rows = rows.push(option(
                    backcord_iced_kit::i18n::tr(label),
                    alert_extras::Event::Break(minutes),
                ));
            }
        }
        rows.into()
    }

    /// Switch Accounts, which shows the accounts kept and Add an Account.
    fn accounts_row(self, expanded: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let line = row![
            self.cx.look.glyph(Icon::Users, 18, theme.secondary),
            text(backcord_iced_kit::i18n::tr("Switch Accounts"))
                .size(16)
                .color(theme.secondary)
                .width(Length::Fill),
            self.cx.look.glyph(
                if expanded {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                16,
                theme.muted,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let active = theme.active;
        let row = button(
            container(line)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding([0, 8])
        .height(ROW)
        .width(Length::Fill)
        .on_press(message(Event::Accounts))
        .style(controls::lit_style(None, active, 4.0));
        key_button(
            backcord_iced_kit::i18n::tr("Switch Accounts"),
            theme.text,
            4.0,
            Some(message(Event::Accounts)),
            row,
        )
    }

    /// Bot Accounts: where a bot's token is written, hidden as it's typed,
    /// and its Add.
    fn bot_field(self, token: &'a str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !token.trim().is_empty();
        row![
            form::field(
                theme,
                BOT_FIELD,
                backcord_iced_kit::i18n::tr("Bot token"),
                token,
            )
            .secure(true)
            .on_input(|typed| message(Event::BotToken(Hidden(typed))))
            .on_submit(message(Event::AddBot))
            .size(14),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Add"),
                Kind::Primary,
                ready.then(|| message(Event::AddBot)),
            )
            .small(),
        ]
        .spacing(6)
        .padding([4, 8])
        .align_y(Alignment::Center)
        .into()
    }

    /// The cross that forgets a saved account.
    fn forget_account(self, id: &str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let forget = message(Event::ForgetAccount(id.to_owned()));
        iced::widget::tooltip(
            key_button(
                backcord_iced_kit::i18n::tr("Forget"),
                theme.text,
                4.0,
                Some(forget.clone()),
                button(self.cx.look.glyph(Icon::X, 14, theme.muted).exact())
                    .padding(4)
                    .on_press(forget)
                    .style(controls::lit_style(None, theme.active, 4.0)),
            ),
            controls::tip(theme, backcord_iced_kit::i18n::tr("Forget")),
            iced::widget::tooltip::Position::Top,
        )
        .into()
    }

    /// A saved account Discord signed out: pressed, the sign-in shows with
    /// what it signs in with typed.
    fn ended_account(
        self,
        account: &'a backcord_core::chat::SignedOutAccount,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = column![
            crate::elide::elide(account.name.as_str())
                .size(16)
                .color(theme.muted),
            crate::elide::elide(backcord_iced_kit::i18n::tr("Log in again"))
                .size(12)
                .color(theme.danger_text),
        ]
        .width(Length::Fill)
        .clip(true);
        let line = row![
            self.cx.face(crate::pictures::Face::new(
                account.avatar.as_deref(),
                &account.name,
                24.0
            )),
            words,
            self.forget_account(&account.id),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let again = message(Event::LogInAgain(account.id.clone()));
        let row = button(line)
            .padding([6, 8])
            .width(Length::Fill)
            .on_press(again.clone())
            .style(controls::lit_style(None, theme.active, 4.0));
        key_button(account.name.as_str(), theme.text, 4.0, Some(again), row)
    }

    /// A saved account: pressed, BACKCORD switches to it; its cross forgets
    /// it.
    fn saved_account(self, saved: &'a backcord_core::chat::SavedAccount) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let forget = self.forget_account(&saved.id);
        // Account Windows: this account in a window of its own, beside.
        let window = backcord_core::extras::account_windows().then(|| {
            let opens = message(Event::OpenWindow(saved.id.clone()));
            iced::widget::tooltip(
                key_button(
                    backcord_iced_kit::i18n::tr("Open in Another Window"),
                    theme.text,
                    4.0,
                    Some(opens.clone()),
                    button(self.cx.look.glyph(Icon::Plus, 14, theme.muted))
                        .padding(4)
                        .on_press(opens)
                        .style(controls::lit_style(None, theme.active, 4.0)),
                ),
                controls::tip(
                    theme,
                    backcord_iced_kit::i18n::tr("Open in Another Window").to_owned(),
                ),
                iced::widget::tooltip::Position::Top,
            )
        });
        // LarpCord: the name and avatar this computer shows it with.
        let larp = crate::larpcord::shown_in(&self.cx.layout.prefs, &saved.id);
        let name = larp
            .map(|larp| larp.display_name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(saved.name.as_str());
        let avatar = larp
            .map(|larp| larp.avatar.trim())
            .filter(|avatar| !avatar.is_empty())
            .or(saved.avatar.as_deref());
        let line = row![
            self.cx.face(crate::pictures::Face::new(avatar, name, 24.0)),
            // A long name is cut at the buttons, not drawn over them.
            container(crate::elide::elide(name).size(16).color(theme.secondary),)
                .width(Length::Fill)
                .clip(true),
        ];
        let mut line = line;
        // Bot Accounts: a bot wears its badge.
        if backcord_core::botlogin::is_bot_account(&saved.id) {
            line = line.push(self.cx.blurple_tag("BOT", 1.0));
        }
        if let Some(window) = window {
            line = line.push(window);
        }
        let line = line.push(forget).spacing(10).align_y(Alignment::Center);
        let active = theme.active;
        let switch = message(Event::SwitchTo(saved.id.clone()));
        let row = button(line)
            .padding([6, 8])
            .width(Length::Fill)
            .on_press(switch.clone())
            .style(controls::lit_style(None, active, 4.0));
        key_button(name, theme.text, 4.0, Some(switch), row)
    }

    /// The status as it is, which shows the others to choose.
    fn status_row(self, status: &str, expanded: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = STATUSES
            .iter()
            .find(|(key, ..)| *key == status)
            .map_or(backcord_iced_kit::i18n::tr("Online"), |(_, name, _)| {
                backcord_iced_kit::i18n::tr(name)
            });
        let mut line = row![].spacing(8).align_y(Alignment::Center);
        if let Some(dot) = self.cx.mark(Mark::Dot(presence(status), rgb(theme.raised))) {
            line = line.push(Pic::square(dot, 16.0));
        }
        let mut words = column![text(name).size(16).color(theme.secondary)]
            .spacing(2)
            .width(Length::Fill);
        if let Some(until) = self.cx.state.discord_status_until {
            let when =
                crate::place_menus::until(until / 1000, self.cx.layout.prefs.twelve_hour_clock);
            words = words.push(
                text(backcord_iced_kit::i18n::t(format!("Until {when}")))
                    .size(12)
                    .color(theme.muted),
            );
        }
        line = line.push(words).push(self.cx.look.glyph(
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            16,
            theme.muted,
        ));
        let active = theme.active;
        let row = button(
            container(line)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .padding([0, 8])
        .height(if self.cx.state.discord_status_until.is_some() {
            ROW + 12.0
        } else {
            ROW
        })
        .width(Length::Fill)
        .on_press(message(Event::Expand))
        .style(controls::lit_style(None, active, 4.0));
        key_button(name, theme.text, 4.0, Some(message(Event::Expand)), row)
    }

    /// One of Discord's statuses: its dot, its name and what it means, a
    /// tick on the one chosen.
    fn status_option(
        self,
        key: &'static str,
        name: &'a str,
        note: &'a str,
        checked: bool,
        durations: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut words = column![
            text(name)
                .size(16)
                .font(if checked { BOLD } else { iced::Font::default() })
                .color(if checked { theme.text } else { theme.secondary })
        ]
        .spacing(2)
        .width(Length::Fill);
        if !note.is_empty() {
            words = words.push(text(note).size(12).color(theme.muted));
        }
        let mut line = row![].spacing(10).align_y(Alignment::Center);
        if let Some(dot) = self.cx.mark(Mark::Dot(presence(key), rgb(theme.raised))) {
            line = line.push(Pic::square(dot, 16.0));
        }
        line = line.push(words);
        if checked {
            line = line.push(self.cx.look.glyph(Icon::Check, 16, theme.accent));
        }
        let active = theme.active;
        let chosen = button(line)
            .padding([6, 8])
            .width(Length::Fill)
            .on_press(message(Event::Choose(key)))
            .style(controls::lit_style(None, active, 4.0));
        let chosen = key_button(
            name,
            theme.text,
            4.0,
            Some(message(Event::Choose(key))),
            chosen,
        );
        if key == "online" {
            return chosen;
        }
        // How long it lasts, as Discord's submenu offers.
        let chevron = button(
            container(self.cx.look.glyph(
                if durations {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                16,
                theme.muted,
            ))
            .height(Length::Fill)
            .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .height(Length::Fill)
        .on_press(message(Event::Durations(key)))
        .style(controls::lit_style(None, active, 4.0));
        let chevron = key_button(
            backcord_iced_kit::i18n::tr("Duration"),
            theme.text,
            4.0,
            Some(message(Event::Durations(key))),
            chevron,
        );
        row![chosen, chevron]
            .spacing(2)
            .height(Length::Shrink)
            .into()
    }

    /// How long a status lasts, under it.
    fn duration_option(
        self,
        key: &'static str,
        label: &'static str,
        minutes: Option<u64>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let active = theme.active;
        let row = button(
            text(backcord_iced_kit::i18n::tr(label))
                .size(14)
                .color(theme.secondary),
        )
        .padding(Padding {
            top: 6.0,
            right: 8.0,
            bottom: 6.0,
            left: 34.0,
        })
        .width(Length::Fill)
        .on_press(message(Event::ChooseFor(key, minutes)))
        .style(controls::lit_style(None, active, 4.0));
        key_button(
            backcord_iced_kit::i18n::tr(label),
            theme.text,
            4.0,
            Some(message(Event::ChooseFor(key, minutes))),
            row,
        )
    }
}

/// Whether the popover shows how long a game has run, which the
/// minute's clock keeps up to date.
pub fn popover_playing(app: &App) -> bool {
    app.status.popover.is_some()
        && app
            .client
            .state()
            .discord_playing
            .as_ref()
            .is_some_and(|playing| playing.started_ms.is_some())
}

/// The custom status's dialog.
pub fn dialog_view<'a>(status: &'a Status, cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    View { s: status, cx }.view()
}

/// The dialog's draft and what it reads, as its parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Status,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    fn view(self) -> Option<Element<'a, Message>> {
        let editor = self.cx.state.status_editor.as_ref()?;
        let draft = self.s.draft.as_ref()?;
        let theme = self.cx.look.theme;
        let head = self.cx.look.dialog_head(
            backcord_iced_kit::i18n::tr("Set a custom status"),
            message(Event::Cancel),
        );
        let emoji = crate::dialogs::emoji_slot(
            self.cx,
            draft.emoji.as_deref(),
            message(Event::Emoji),
            message(Event::RemoveEmoji),
        );
        let field = form::field(
            theme,
            FIELD,
            backcord_iced_kit::i18n::tr("What's happening?"),
            &draft.text,
        )
        .padding(10)
        .on_input(|text| message(Event::Text(text)))
        .on_submit(message(Event::Save));
        let mut body = column![
            head,
            row![emoji, field].spacing(8).align_y(Alignment::Center),
            text(backcord_iced_kit::i18n::tr("CLEAR AFTER"))
                .size(12)
                .font(BOLD)
                .color(theme.muted),
            controls::choices(
                theme,
                &CLEAR.map(backcord_iced_kit::i18n::tr),
                draft.clear,
                |index| message(Event::ClearAfter(index))
            ),
        ];
        // Status Presets: the statuses kept, each set with a click.
        if self.cx.layout.prefs.status_presets_on.unwrap_or(false) {
            body = body.push(
                text(backcord_iced_kit::i18n::tr("SAVED STATUSES"))
                    .size(12)
                    .font(BOLD)
                    .color(theme.muted),
            );
            let mut presets = column![].spacing(4);
            for (at, (emoji, words)) in self.cx.layout.prefs.status_presets.iter().enumerate() {
                let shown = match emoji {
                    Some(emoji) => {
                        // A custom emoji (`name:id`) by its name.
                        let emoji = emoji
                            .split_once(':')
                            .map_or_else(|| emoji.clone(), |(name, _)| format!(":{name}:"));
                        format!("{emoji} {words}").trim_end().to_owned()
                    }
                    None => words.clone(),
                };
                let using = (!editor.saving).then(|| message(Event::UsePreset(at)));
                let pick = key_button(
                    shown.clone(),
                    theme.text,
                    4.0,
                    using.clone(),
                    button(text(shown).size(14).color(theme.text))
                        .padding([6, 10])
                        .width(Length::Fill)
                        .style(controls::lit_style(None, theme.active, 4.0))
                        .on_press_maybe(using),
                );
                let forget = iced::widget::tooltip(
                    key_button(
                        backcord_iced_kit::i18n::tr("Delete preset"),
                        theme.text,
                        4.0,
                        Some(message(Event::ForgetPreset(at))),
                        button(self.cx.look.glyph(Icon::X, 14, theme.muted).exact())
                            .padding(6)
                            .style(controls::lit_style(None, theme.active, 4.0))
                            .on_press(message(Event::ForgetPreset(at))),
                    ),
                    controls::tip(theme, backcord_iced_kit::i18n::tr("Delete preset")),
                    iced::widget::tooltip::Position::Top,
                );
                presets = presets.push(row![pick, forget].align_y(Alignment::Center));
            }
            body = body.push(presets).push(action(
                theme,
                backcord_iced_kit::i18n::tr("Save as preset"),
                Kind::Ghost,
                Some(message(Event::KeepPreset)),
            ));
        }
        // Under the presets, which scroll where there are more than fit.
        let mut under = column![].spacing(12);
        if let Some(error) = &editor.error {
            under = under.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let mut foot = row![].spacing(8).align_y(Alignment::Center);
        if self.cx.state.custom_status.is_some() {
            foot = foot.push(action(
                theme,
                backcord_iced_kit::i18n::tr("Clear status"),
                Kind::Ghost,
                (!editor.saving).then(|| message(Event::Clear)),
            ));
        }
        foot = foot
            .push(Space::new().width(Length::Fill))
            .push(action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(message(Event::Cancel)),
            ))
            .push(action(
                theme,
                if editor.saving {
                    backcord_iced_kit::i18n::tr("Saving...")
                } else {
                    backcord_iced_kit::i18n::tr("Save")
                },
                Kind::Primary,
                (!editor.saving).then(|| message(Event::Save)),
            ));
        under = under.push(container(foot).padding(Padding {
            top: 4.0,
            ..Padding::ZERO
        }));
        let body = crate::dialog::footed(body, under, 12.0, 20.0);
        let width = DIALOG.min(self.cx.look.window.width - 48.0);
        Some(dialog(theme, body, width, message(Event::Cancel)))
    }
}

/// The dot for a Discord status's key.
fn presence(key: &str) -> Presence {
    match key {
        "idle" => Presence::Idle,
        "dnd" => Presence::DoNotDisturb,
        "invisible" => Presence::Offline,
        _ => Presence::Online,
    }
}

/// A group of the popover's rows, on its raised ground.
fn group(rows: iced::widget::Column<'_, Message>, raised: iced::Color) -> Element<'_, Message> {
    container(rows)
        .padding(8)
        .width(Length::Fill)
        .style(move |_| rounded(raised, 8))
        .into()
}

/// How long a game has run, in Discord's words.
fn played_for(elapsed_ms: u64) -> String {
    let minutes = elapsed_ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "less than a minute".into(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} hr"),
        (hours, minutes) => format!("{hours} hr {minutes} min"),
    }
}

/// The data folder of the saved account `id`'s own window.
pub(crate) fn account_folder(root: &std::path::Path, id: &str) -> std::path::PathBuf {
    root.join("windows").join(id)
}

/// Account Windows: starts another BACKCORD for the saved account `id`,
/// pinned to it, on a data folder of its own beside this one's. Double
/// Call (`call_tools.rs`) opens one too.
pub(crate) fn open_window(root: &std::path::Path, id: &str) -> std::io::Result<()> {
    let folder = account_folder(root, id);
    let started = backcord_core::program_path().and_then(|program| {
        tracing::info!(program = %program.display(), folder = %folder.display(), "opening an account in another window");
        std::process::Command::new(program)
            .arg("--data-dir")
            .arg(&folder)
            .env(backcord_core::backcord_discord::token::WINDOW_ACCOUNT, id)
            .env_remove("BACKCORD_RESTARTED")
            .env_remove("BACKCORD_GPU_FALLBACK_REASON")
            // This one's proxy or tunnel, unless it has its own (`tunnel.rs`).
            .env_remove("BACKCORD_WORKER_NETWORK")
            .envs(backcord_core::discord::network_env())
            .spawn()
    });
    if let Err(error) = &started {
        tracing::warn!(%error, "could not open the account in another window");
    }
    if started.is_ok() {
        crate::account_lock::opened();
    }
    started.map(drop)
}
