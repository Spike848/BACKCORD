//! Family Center: the accounts linked with this one, a parent's or a teen's,
//! the requests sent and received, linking with a teen's code, and what
//! Discord says of the last 7 days: how many, and who or where. A parent's
//! page takes the link of the code the teen shows, as text or as a picture
//! of its QR code; a teen's shows that code on a press, and never while the
//! screen is shared. Each change is asked about first. The core holds it
//! all while the page is open (`AppState::family`); no picture is asked for
//! the people listed, as pictures are kept on disk. What Discord documents
//! no route for is on its own page, a press away.

use backcord_core::application::{Action, FamilyInput, SecurityInput};
use backcord_core::chat::{
    AgeGroup, FamilyChange, FamilyEntry, FamilyKind, FamilyLink, FamilyLinkState, FamilyOverview,
    FamilyTally, FamilyWeek, MOST_FAMILY_LINKS, family_link_address,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, row, text},
};

use super::{AccountEvent, account_message};
use crate::settings::{Event, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    fonts::BOLD,
    form,
    pictures::Icon,
    widgets::{Pic, come},
};

/// Discord's own page of it.
const ON_DISCORD: &str = "https://discord.com/settings/family-center";
/// The field a teen's link is written in.
const LINK_FIELD: &str = "family-link";
/// How many of a list show at first, and how many more each press adds.
const SHOWN: usize = 5;
const MORE: usize = 10;

/// What the page keeps of its own, dropped as it closes.
#[derive(Default)]
pub struct FamilyView {
    /// How many rows show of the lists opened further.
    shown: Vec<(FamilyKind, usize)>,
    /// Why no code was read from the picture copied.
    picture_error: Option<String>,
}

/// Something pressed on the page.
#[derive(Clone)]
pub enum FamilyEvent {
    Core(FamilyInput),
    /// Shows more of a list.
    More(FamilyKind),
    /// Reads the QR code of the picture in the clipboard.
    PasteQr,
    QrRead(Result<String, String>),
}

/// Never a link, which has a code in it.
impl std::fmt::Debug for FamilyEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FamilyEvent")
    }
}

fn family(input: FamilyInput) -> Message {
    Message::Settings(Event::Family(FamilyEvent::Core(input)))
}

/// The page shows: Discord is asked, and the account's age group with it,
/// which says whose side of a link this account can be.
pub(in crate::settings) fn enter(cx: &mut Cx<'_>) {
    cx.dispatch(Action::Family(FamilyInput::Open));
    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
}

/// The page closes: everything it showed is dropped.
pub(in crate::settings) fn leave(settings: &mut Settings, cx: &mut Cx<'_>) {
    settings.family = FamilyView::default();
    settings.qr.take();
    cx.dispatch(Action::Family(FamilyInput::Close));
}

pub(in crate::settings) fn update(
    settings: &mut Settings,
    event: FamilyEvent,
    cx: &mut Cx<'_>,
) -> Task<Message> {
    let view = &mut settings.family;
    match event {
        // The account changed under the open page: its age is read again too.
        FamilyEvent::Core(FamilyInput::Load) if !cx.state().family.open => {
            enter(cx);
            cx.touch();
        }
        FamilyEvent::Core(input) => {
            view.picture_error = None;
            cx.dispatch(Action::Family(input));
            // A dialog may show.
            cx.touch();
        }
        FamilyEvent::More(kind) => match view.shown.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, shown)) => *shown += MORE,
            None => view.shown.push((kind, SHOWN + MORE)),
        },
        FamilyEvent::PasteQr => {
            view.picture_error = None;
            return Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::look_more::family_qr_in_clipboard)
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()))
                },
                |read| Message::Settings(Event::Family(FamilyEvent::QrRead(read))),
            );
        }
        FamilyEvent::QrRead(Ok(link)) => {
            cx.dispatch(Action::Family(FamilyInput::WriteLink(link)));
            cx.dispatch(Action::Family(FamilyInput::AskRequest));
            cx.touch();
        }
        // Read after the page closed: there's nowhere to say it.
        FamilyEvent::QrRead(Err(error)) => {
            if cx.state().family.open {
                view.picture_error = Some(error);
            }
        }
    }
    Task::none()
}

/// Which sides of a new link the page offers: a teen's code, and a
/// parent's request. An account is on one side only, by the links it has,
/// else by its age group; one Discord says nothing of is offered both.
fn sides(links: &[FamilyLink], age: AgeGroup) -> (bool, bool) {
    if links.iter().any(|link| link.parent) {
        return (false, true);
    }
    if !links.is_empty() {
        return (true, false);
    }
    match age {
        AgeGroup::Teen => (true, false),
        AgeGroup::Adult | AgeGroup::AssignedAdult => (false, true),
        AgeGroup::Unknown | AgeGroup::Unconfirmed => (true, true),
    }
}

/// What a tally counts.
fn counted(kind: FamilyKind) -> &'static str {
    match kind {
        FamilyKind::FriendsAdded => tr("New friends"),
        FamilyKind::PeopleMessaged => tr("People messaged"),
        FamilyKind::PeopleCalled => tr("People called"),
        FamilyKind::ServersJoined => tr("Servers joined"),
        FamilyKind::ServersActive => tr("Servers taken part in"),
        FamilyKind::VoiceMinutes => tr("Minutes in voice"),
        FamilyKind::Purchases => tr("Purchases"),
        FamilyKind::Gifts => tr("Gifts"),
    }
}

fn state_words(state: FamilyLinkState) -> &'static str {
    match state {
        FamilyLinkState::Pending => tr("Pending"),
        FamilyLinkState::Connected => tr("Connected"),
        FamilyLinkState::Disconnected => tr("Unlinked"),
        FamilyLinkState::Declined => tr("Declined"),
        FamilyLinkState::Expired => tr("Expired##link"),
    }
}

/// How someone a change is about is called.
fn person(links: &[FamilyLink], id: &str) -> String {
    links
        .iter()
        .map(|link| &link.other)
        .find(|other| other.id == id && !other.name.is_empty())
        .map_or_else(|| tr("Unknown User").to_owned(), |other| other.name.clone())
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn family_center_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.family;
        let mut parts = vec![form::title(theme, tr("Family Center"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(form::note(
            theme,
            tr(
                "Family Center links a parent's account with their teen's, so the parent sees who the teen talks to and where, never what they write. Alerts, limits and the other settings of a link are on Discord.",
            ),
        ));
        parts.push(form::buttons([
            action(
                theme,
                tr("Refresh"),
                Kind::Plain,
                (!shown.overview.loading).then(|| family(FamilyInput::Load)),
            )
            .into(),
            action(
                theme,
                tr("Open on Discord"),
                Kind::Plain,
                Some(account_message(AccountEvent::Open(ON_DISCORD))),
            )
            .icon(
                self.cx
                    .look
                    .icon(Icon::Globe, 18, crate::theme::rgb(theme.text)),
            )
            .into(),
        ]));
        if shown.refused {
            parts.push(form::note(
                theme,
                tr("Discord doesn't offer Family Center to this account."),
            ));
            return form::page(parts);
        }
        let failed = shown.overview.error.is_some();
        if failed || (shown.overview.value.is_none() && !shown.overview.loading) {
            parts.push(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(
                    theme,
                    tr("Try Again"),
                    Kind::Plain,
                    Some(family(FamilyInput::Load)),
                ),
            ));
        }
        match &shown.overview.value {
            Some(found) => parts.push(come::appear(
                form::page(self.family_groups(found)),
                come::How::Rise(6.0),
            )),
            None if shown.overview.loading => parts.push(form::coming(theme, tr("Loading..."))),
            None => {}
        }
        form::page(parts)
    }

    fn family_groups(self, found: &'a FamilyOverview) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let of = |wanted: fn(&FamilyLink) -> bool| -> Vec<Element<'a, Message>> {
            found
                .links
                .iter()
                .filter(|link| wanted(link))
                .map(|link| self.family_link(link))
                .collect()
        };
        let mut linked = of(|link| link.state == FamilyLinkState::Connected);
        if linked.is_empty() {
            linked.push(form::note(theme, tr("No account is linked yet.")));
        }
        linked.insert(0, form::heading(theme, tr("LINKED ACCOUNTS")));
        let mut groups = vec![form::group(linked)];
        for (label, mut rows) in [
            (
                tr("REQUESTS RECEIVED"),
                of(|link| link.state == FamilyLinkState::Pending && !link.parent),
            ),
            (
                tr("REQUESTS SENT"),
                of(|link| link.state == FamilyLinkState::Pending && link.parent),
            ),
            (
                tr("PAST LINKS"),
                of(|link| {
                    !matches!(
                        link.state,
                        FamilyLinkState::Pending | FamilyLinkState::Connected
                    )
                }),
            ),
        ] {
            if !rows.is_empty() {
                rows.insert(0, form::heading(theme, label));
                groups.push(form::group(rows));
            }
        }
        groups.extend(self.family_week(found));
        let age = self
            .cx
            .state
            .security
            .info
            .value
            .as_ref()
            .map_or(AgeGroup::Unknown, |info| info.age);
        let (teen, parent) = sides(&found.links, age);
        if teen {
            groups.push(self.family_code());
        }
        if parent {
            groups.push(self.family_request(found));
        }
        groups
    }

    /// Someone's or a server's picture, if it's in memory, or initials.
    fn family_face(self, entry: &FamilyEntry, name: &str, size: f32) -> Element<'a, Message> {
        self.cx
            .avatar(entry.picture.as_deref(), name, size, size / 2.0, 1.0)
    }

    /// A link: who, how it stands, and what can be done with it.
    fn family_link(self, link: &'a FamilyLink) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = if link.other.name.is_empty() {
            tr("Unknown User")
        } else {
            link.other.name.as_str()
        };
        let role = if link.parent {
            tr("Teen")
        } else {
            tr("Parent")
        };
        let connected = link.state == FamilyLinkState::Connected;
        let ink = if connected {
            crate::style::good(theme)
        } else {
            theme.muted
        };
        let mut line = row![
            self.family_face(&link.other, name, 40.0),
            column![
                crate::elide::elide(name)
                    .size(16.0)
                    .font(BOLD)
                    .color(theme.text),
                row![
                    text(role).size(14).color(theme.muted),
                    text(state_words(link.state)).size(14).color(ink),
                ]
                .spacing(8),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let id = || link.other.id.clone();
        let button = |label, kind, change: FamilyChange| {
            action(
                theme,
                label,
                kind,
                Some(family(FamilyInput::Ask(Some(change)))),
            )
            .small()
        };
        match (link.state, link.parent) {
            (FamilyLinkState::Connected, _) => {
                line = line.push(button(
                    tr("Unlink"),
                    Kind::Danger,
                    FamilyChange::Unlink(id()),
                ));
            }
            (FamilyLinkState::Pending, false) => {
                line = line
                    .push(button(
                        tr("Accept"),
                        Kind::Primary,
                        FamilyChange::Accept(id()),
                    ))
                    .push(button(
                        tr("Decline"),
                        Kind::Plain,
                        FamilyChange::Decline(id()),
                    ));
            }
            (FamilyLinkState::Pending, true) => {
                line = line.push(button(
                    tr("Cancel request"),
                    Kind::Plain,
                    FamilyChange::Cancel(id()),
                ));
            }
            _ => {}
        }
        form::card(theme, line)
    }

    /// The last 7 days, of the one teen Discord says them of.
    fn family_week(self, found: &'a FamilyOverview) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let heading = form::heading(theme, tr("LAST 7 DAYS"));
        let teens = found
            .links
            .iter()
            .filter(|link| link.parent && link.state == FamilyLinkState::Connected)
            .count();
        let Some(week) = &found.week else {
            return found
                .links
                .iter()
                .any(|link| link.state == FamilyLinkState::Connected)
                .then(|| {
                    form::group([
                        heading,
                        form::note(theme, tr("Discord has no activity to show yet.")),
                    ])
                });
        };
        let mut parts = vec![heading];
        if let Some(whose) = self.family_whose(found, week) {
            parts.push(form::note(theme, whose));
        }
        if teens > 1 {
            parts.push(form::note(
                theme,
                tr("Discord gives the activity of one teen here. The others' is on Discord."),
            ));
        }
        parts.extend(week.tallies.iter().map(|tally| self.family_tally(tally)));
        Some(form::group(parts))
    }

    /// Whose the activity is, and since when.
    fn family_whose(self, found: &FamilyOverview, week: &FamilyWeek) -> Option<String> {
        let teen = week.teen.as_deref()?;
        let since = week
            .since
            .map(|since| backcord_core::clock::profile_day(since / 1000));
        let named = found
            .links
            .iter()
            .any(|link| link.parent && link.other.id == teen);
        Some(match (named, since) {
            (true, Some(since)) => {
                let name = person(&found.links, teen);
                t(format!("What {} did since {}", name, since))
            }
            (true, None) => person(&found.links, teen),
            (false, _) => tr("What a parent linked with you sees.").to_owned(),
        })
    }

    /// One kind of activity: how many, then who or where, a few at a time.
    fn family_tally(self, tally: &'a FamilyTally) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = column![
            row![
                text(counted(tally.kind))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                text(tally.total.to_string())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text),
            ]
            .spacing(12)
        ]
        .spacing(8);
        let shown = self
            .s
            .family
            .shown
            .iter()
            .find(|(kind, _)| *kind == tally.kind)
            .map_or(SHOWN, |(_, shown)| *shown);
        let server = matches!(
            tally.kind,
            FamilyKind::ServersJoined | FamilyKind::ServersActive
        );
        for entry in tally.entries.iter().take(shown) {
            let name = match (entry.name.as_str(), server) {
                ("", true) => tr("Unknown"),
                // People have names: one without is a group's.
                ("", false) => tr("Group DM"),
                (name, _) => name,
            };
            parts = parts.push(
                row![
                    self.family_face(entry, name, 24.0),
                    crate::elide::elide(name).color(theme.text),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        if tally.entries.len() > shown {
            parts = parts.push(
                action(
                    theme,
                    tr("Show more"),
                    Kind::Ghost,
                    Some(Message::Settings(Event::Family(FamilyEvent::More(
                        tally.kind,
                    )))),
                )
                .small(),
            );
        } else if tally.kind.listed() && tally.total > tally.entries.len() as u64 {
            parts = parts.push(form::note(
                theme,
                tr("Discord listed only some of them. The rest are on Discord."),
            ));
        }
        form::card(theme, parts)
    }

    /// A teen's side of linking: the code, from a press.
    fn family_code(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.family;
        let mut parts = vec![
            form::heading(theme, tr("LINK A PARENT")),
            form::note(
                theme,
                tr(
                    "Your parent or guardian scans this code with Discord's app on their phone, and you accept their request here. Show it to nobody else.",
                ),
            ),
        ];
        // Also while Stream Proof only hides: the code isn't drawn at all.
        let hidden = self.cx.stream_proof || self.cx.state.voice.sharing.is_some();
        let now = backcord_core::clock::now_ms();
        let code = shown
            .code
            .as_ref()
            .filter(|code| !hidden && code.expires > now)
            .zip(self.cx.state.discord_user.as_deref());
        let drawn = code.and_then(|(code, user)| {
            let (picture, side) = self.s.qr_code(&family_link_address(user, &code.code))?;
            Some((picture, side, code.expires))
        });
        if let Some((picture, side, expires)) = drawn {
            parts.push(container(Pic::square(picture, side)).padding(8).into());
            parts.push(form::note(
                theme,
                t(format!(
                    "Works until {}",
                    backcord_core::clock::time(expires / 1000)
                )),
            ));
            parts.push(form::buttons([action(
                theme,
                tr("Hide"),
                Kind::Plain,
                Some(family(FamilyInput::HideCode)),
            )
            .into()]));
            return form::group(parts);
        }
        // The picture of a code that's hidden goes too.
        self.s.qr.take();
        if hidden {
            parts.push(form::note(
                theme,
                tr("The code stays hidden while you share your screen."),
            ));
            return form::group(parts);
        }
        if let Some(error) = &shown.code_error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        let label = if shown.code_loading {
            tr("Loading...")
        } else {
            tr("Show code")
        };
        parts.push(form::buttons([action(
            theme,
            label,
            Kind::Plain,
            (!shown.code_loading).then(|| family(FamilyInput::ShowCode)),
        )
        .into()]));
        form::group(parts)
    }

    /// A parent's side of linking: the link a teen's code carries.
    fn family_request(self, found: &FamilyOverview) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.family;
        let heading = form::heading(theme, tr("LINK A TEEN"));
        let linked = found
            .links
            .iter()
            .filter(|link| link.parent && link.state == FamilyLinkState::Connected)
            .count();
        if linked >= MOST_FAMILY_LINKS {
            return form::group([
                heading,
                form::note(theme, tr("A parent can link up to 8 teens.")),
            ]);
        }
        let mut parts = vec![
            heading,
            form::note(
                theme,
                tr(
                    "Your teen shows a QR code in their Family Center. Paste its link, or copy a picture of it and read it from the clipboard.",
                ),
            ),
            form::field(
                theme,
                LINK_FIELD,
                tr("Family Center link"),
                shown.link.as_str(),
            )
            // The link has a code in it, which a stream mustn't show.
            .secure(true)
            .on_input(|link| family(FamilyInput::WriteLink(link)))
            .on_submit(family(FamilyInput::AskRequest))
            .into(),
        ];
        let error = shown
            .link_error
            .as_ref()
            .or(self.s.family.picture_error.as_ref());
        if let Some(error) = error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        parts.push(form::buttons([
            action(
                theme,
                tr("Send request"),
                Kind::Primary,
                (!shown.link.is_empty()).then(|| family(FamilyInput::AskRequest)),
            )
            .into(),
            action(
                theme,
                tr("Read the copied picture"),
                Kind::Plain,
                Some(Message::Settings(Event::Family(FamilyEvent::PasteQr))),
            )
            .into(),
        ]));
        form::group(parts)
    }

    /// The question before a change.
    pub(in crate::settings) fn family_dialog(self) -> Option<Element<'a, Message>> {
        let shown = &self.cx.state.family;
        let asking = shown.asking.as_ref()?;
        let look = self.cx.look;
        let theme = look.theme;
        let links = shown
            .overview
            .value
            .as_ref()
            .map_or(&[][..], |found| found.links.as_slice());
        let (title, words, confirm, kind) = match asking {
            FamilyChange::Request { .. } => (
                tr("Send request").to_owned(),
                tr("The teen this code belongs to gets a request from your account. Nothing is shared until they accept.").to_owned(),
                tr("Send request"),
                Kind::Primary,
            ),
            FamilyChange::Accept(id) => (
                tr("Accept request").to_owned(),
                t(format!(
                    "{} will see your new friends, who you message and call, and the servers you join and take part in, never what you write.",
                    person(links, id)
                )),
                tr("Accept"),
                Kind::Primary,
            ),
            FamilyChange::Decline(id) => (
                tr("Decline request").to_owned(),
                t(format!("{} won't be linked with you.", person(links, id))),
                tr("Decline"),
                Kind::Danger,
            ),
            FamilyChange::Cancel(id) => (
                tr("Cancel request").to_owned(),
                t(format!(
                    "{} won't be able to accept it any more.",
                    person(links, id)
                )),
                tr("Cancel request"),
                Kind::Danger,
            ),
            FamilyChange::Unlink(id) => (
                t(format!("Unlink {}", person(links, id))),
                tr("Activity is no longer shared between the two accounts. Linking them again takes a new code.").to_owned(),
                tr("Unlink"),
                Kind::Danger,
            ),
        };
        let close = family(FamilyInput::Ask(None));
        let open = !shown.busy;
        let mut parts = vec![
            look.dialog_head(title, close.clone()),
            form::note(theme, words),
        ];
        if let Some(error) = &shown.error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        // "Cancel" beside "Cancel request" would say two things.
        let keep = if matches!(asking, FamilyChange::Cancel(_)) {
            tr("Close")
        } else {
            tr("Cancel")
        };
        parts.push(backcord_iced_kit::dialog::buttons(vec![
            action(theme, keep, Kind::Ghost, open.then(|| close.clone())).into(),
            action(
                theme,
                confirm,
                kind,
                open.then(|| family(FamilyInput::Confirm)),
            )
            .into(),
        ]));
        let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH);
        Some(look.framed(parts, width, if open { close } else { Message::Nothing }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_offered_its_own_side_of_a_link() {
        let link = |parent| FamilyLink {
            other: FamilyEntry {
                id: "2".into(),
                name: String::new(),
                picture: None,
            },
            parent,
            state: FamilyLinkState::Connected,
            since: None,
        };
        assert_eq!(sides(&[link(true)], AgeGroup::Teen), (false, true));
        assert_eq!(sides(&[link(false)], AgeGroup::Adult), (true, false));
        assert_eq!(sides(&[], AgeGroup::Teen), (true, false));
        assert_eq!(sides(&[], AgeGroup::AssignedAdult), (false, true));
        assert_eq!(sides(&[], AgeGroup::Unknown), (true, true));
    }
}
