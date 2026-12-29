//! Server Boost and Gift Inventory, Discord's settings pages for what the
//! account bought. Server Boost: each boost, on a server since a day or
//! unused, its cooldown or its cancellation; Transfer Boost (or Select a
//! Server for an unused one) chooses a server, searched by name, and asks
//! before moving it; Cancel and Uncancel Boost Subscription ask first.
//! Gift Inventory: a code typed by hand opened as a gift link's dialog, and
//! the gifts bought by kind, each with how many there are, its links
//! (hidden, copied, revoked, with when they expire) and Generate Link while
//! a gift has none. The core reads both (`AppState::inventory`) as their
//! page shows. Nothing is bought here.

use backcord_core::application::{BoostNotice, BoostQuestion, InventoryInput, NitroSquad};
use backcord_core::chat::{BoostSlot, BoostTerm, Gift, GiftLink};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, container, row, text},
};

use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
};

/// The field Gift Inventory's code is typed in, and Server Boost's search
/// for a server, which takes the keys as the server is to be chosen.
const REDEEM_FIELD: &str = "gift-redeem-code";
pub const BOOST_SEARCH: &str = "boost-server-search";

/// How long Discord keeps a boost from moving again after it moved, as its
/// page says.
const COOLDOWN_DAYS: u32 = 7;

/// How many servers the choice of one lists at a time; the search finds
/// the rest.
const SHOWN_SERVERS: usize = 8;

fn inventory(input: InventoryInput) -> Message {
    Message::Settings(Event::Inventory(input))
}

/// The code in what was typed in Redeem Codes: a gift link's or the code
/// itself, letters, digits and dashes; none for anything else.
pub fn typed_code(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let code = [
        "https://discord.gift/",
        "http://discord.gift/",
        "discord.gift/",
        "https://discord.com/gifts/",
        "discord.com/gifts/",
        "https://discordapp.com/gifts/",
        "discordapp.com/gifts/",
    ]
    .iter()
    .find_map(|prefix| typed.strip_prefix(prefix))
    .unwrap_or(typed)
    .trim_end_matches('/');
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| code.to_owned())
}

/// The link a gift code is shared as.
pub fn gift_link(code: &str) -> String {
    format!("https://discord.gift/{code}")
}

/// How long until `until` from `now`, both in Unix milliseconds, in the
/// words of a boost's cooldown.
fn cooldown_words(until: u64, now: u64) -> String {
    let t = backcord_iced_kit::i18n::t;
    let minutes = until.saturating_sub(now).div_ceil(60_000);
    let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    match (days, hours) {
        (1, _) => t("Cooldown! Boost cannot be moved for 1 day.".to_owned()),
        (2.., _) => t(format!("Cooldown! Boost cannot be moved for {days} days.")),
        (0, 0) if minutes == 1 => t("Cooldown! Boost cannot be moved for 1 minute.".to_owned()),
        (0, 0) => t(format!(
            "Cooldown! Boost cannot be moved for {minutes} minutes."
        )),
        (0, hours) => t(format!(
            "Cooldown! Boost cannot be moved for {hours} hours and {minutes} minutes."
        )),
    }
}

/// A day as the page writes it.
fn day(at: u64) -> String {
    backcord_core::clock::profile_day(at / 1000)
}

impl<'a> Page<'a> {
    /// The server a boost is on, by BACKCORD's id, if this account is in it.
    fn boosted(self, server: Option<&str>) -> Option<&'a backcord_core::chat::ChatServer> {
        let server = server?;
        self.cx
            .state
            .servers
            .iter()
            .find(|found| found.id == server)
            .map(|found| &**found)
    }

    /// A server's name, or Discord's words for one this account isn't in.
    fn server_name(self, server: Option<&str>) -> String {
        self.boosted(server).map_or_else(
            || backcord_iced_kit::i18n::tr("Unknown Server").to_owned(),
            |found| found.name.clone(),
        )
    }

    /// A list's error with Retry, or Loading..., before it's read.
    fn waiting(
        self,
        error: bool,
        loading: bool,
        retry: InventoryInput,
    ) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        if error {
            return Some(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(theme, tr("Retry"), Kind::Plain, Some(inventory(retry))),
            ));
        }
        loading.then(|| form::coming(theme, tr("Loading...")))
    }

    /// The account's Nitro, as READY says it: its plan, and whether it
    /// comes from a Nitro Squad, as its owner or a member. Read only: the
    /// squad's members and invites have no documented endpoint, and
    /// Discord ends Nitro Squads after December 2026.
    pub(super) fn nitro_card(&self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let app = self.cx.app;
        let plan = match app.premium_type() {
            1 => tr("Nitro Classic"),
            2 => tr("Nitro"),
            3 => tr("Nitro Basic"),
            _ => tr("No Nitro"),
        };
        let mut words = column![
            text(tr("YOUR PLAN")).size(12).font(BOLD).color(theme.muted),
            text(plan).size(16).color(theme.text),
        ]
        .spacing(2);
        let squad = match app.nitro_squad() {
            Some(NitroSquad::Owner) => Some(tr(
                "From your Nitro Squad, which you pay for and share with up to 5 friends. Discord's app manages its members and invites.",
            )),
            Some(NitroSquad::Member) => Some(tr(
                "From a Nitro Squad you are in: its owner's plan gives you Nitro, without Boosts. Discord's app manages the squad.",
            )),
            None => None,
        };
        if let Some(squad) = squad {
            words = words.push(text(squad).size(14).color(theme.muted));
        }
        form::card(theme, words)
    }

    pub(in crate::settings) fn server_boost_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let shown = &self.cx.state.inventory;
        let mut parts = vec![form::title(theme, tr("Server Boost"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(form::note(
            theme,
            tr(
                "Boosting a server unlocks perks for everyone in that server. You can manage your Boosts here (add, subtract, cancel — just beware the 7 day cooldown).",
            ),
        ));
        parts.push(self.nitro_card());
        if let Some(notice) = &shown.notice {
            let words = match notice {
                BoostNotice::Boosted(name) if name.is_empty() => {
                    tr("You just Boosted the server.").to_owned()
                }
                BoostNotice::Boosted(name) => t(format!("You just Boosted {name}.")),
                BoostNotice::Canceled => tr("Boost Canceled!").to_owned(),
                BoostNotice::Saved => {
                    tr("This Server Boost is saved from cancellation! Keep on Boosting!").to_owned()
                }
            };
            parts.push(text(words).size(14).color(crate::style::good(theme)).into());
        }
        let boosts = &shown.boosts;
        if let Some(waiting) = self.waiting(
            boosts.error.is_some(),
            boosts.value.is_none(),
            InventoryInput::LoadBoosts,
        ) {
            parts.push(waiting);
        }
        let Some(list) = boosts.value.as_deref() else {
            return form::page(parts);
        };
        if list.is_empty() {
            parts.push(form::note(
                theme,
                tr("Nitro users get 2 Boosts included with their membership."),
            ));
        }
        let now = backcord_core::clock::now_ms();
        let unused: Vec<&BoostSlot> = list.iter().filter(|slot| slot.server.is_none()).collect();
        if !unused.is_empty() {
            let heading = match unused.len() {
                1 => tr("You have 1 unused Boost").to_owned(),
                count => t(format!("You have {count} unused Boosts")),
            };
            parts.push(form::heading(theme, heading));
            parts.extend(unused.into_iter().map(|slot| self.boost_card(slot, now)));
        }
        let applied: Vec<&BoostSlot> = list.iter().filter(|slot| slot.server.is_some()).collect();
        if !applied.is_empty() {
            parts.push(form::group([
                form::heading(theme, tr("Active Boosts")),
                form::note(
                    theme,
                    tr("These are your purchased Boosts, powering your favorite servers."),
                ),
            ]));
            parts.extend(applied.into_iter().map(|slot| self.boost_card(slot, now)));
        }
        form::page(parts)
    }

    /// A boost's card: the server it's on, since when, when it renews or
    /// ends, from when it can move, and what can be done with it; for an
    /// unused one, a new home to choose.
    fn boost_card(self, slot: &'a BoostSlot, now: u64) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let cooling = slot.cooling(now);
        let (picture, name): (Element<'a, Message>, String) = match slot.server.as_deref() {
            Some(server) => {
                let found = self.boosted(Some(server));
                let name = self.server_name(Some(server));
                (
                    self.cx.avatar(
                        found.and_then(|found| found.icon.as_deref()),
                        &name,
                        40.0,
                        12.0,
                        1.0,
                    ),
                    name,
                )
            }
            None => (
                container(look.glyph(Icon::Gem, 24, theme.accent))
                    .center(40)
                    .into(),
                tr("Looks like this Boost could use a new home!").to_owned(),
            ),
        };
        let since = slot
            .since
            .map(|since| (t(format!("Since {}", day(since))), theme.muted));
        let canceled = slot
            .canceled
            .then(|| (tr("Pending Cancellation").to_owned(), theme.danger_text));
        let term = (
            crate::boost_ends::term_words(slot, now),
            if matches!(slot.term, BoostTerm::Ends(_) | BoostTerm::Paid(_)) {
                theme.danger_text
            } else {
                theme.muted
            },
        );
        let moves = crate::boost_ends::move_words(slot, now).map(|words| (words, theme.muted));
        let lines = [since, canceled, Some(term), moves].into_iter().flatten();
        let mut words = column![
            text(name)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
        ]
        .spacing(2);
        for (line, ink) in lines {
            words = words.push(text(line).size(14).color(ink));
        }
        let head = row![picture, container(words).width(Length::Fill).clip(true)]
            .spacing(12)
            .align_y(Alignment::Center);
        let mut card = column![head].spacing(12);
        if let Some(until) = slot.cooldown.filter(|_| cooling) {
            card = card.push(text(cooldown_words(until, now)).size(14).color(theme.muted));
        }
        let (move_label, move_kind) = if slot.server.is_some() {
            (tr("Transfer Boost"), Kind::Plain)
        } else {
            (tr("Select a Server"), Kind::Primary)
        };
        let pick = (!cooling).then(|| {
            inventory(InventoryInput::Ask(Some(BoostQuestion::Pick {
                slot: slot.id.clone(),
            })))
        });
        let (cancel_label, cancel_kind, question) = if slot.canceled {
            (
                tr("Uncancel Boost Subscription"),
                Kind::Primary,
                BoostQuestion::Uncancel {
                    slot: slot.id.clone(),
                },
            )
        } else {
            (
                tr("Cancel Boost Subscription"),
                Kind::Danger,
                BoostQuestion::Cancel {
                    slot: slot.id.clone(),
                },
            )
        };
        card = card.push(
            row![
                action(theme, move_label, move_kind, pick).small(),
                action(
                    theme,
                    cancel_label,
                    cancel_kind,
                    Some(inventory(InventoryInput::Ask(Some(question)))),
                )
                .small()
            ]
            .spacing(8)
            .wrap()
            .vertical_spacing(8),
        );
        form::card(theme, card.width(Length::Fill))
    }

    /// Server Boost's dialog over the card: the server a boost goes to,
    /// moving it there, or canceling it or keeping it again.
    pub(in crate::settings) fn boost_dialog(self) -> Option<Element<'a, Message>> {
        let shown = &self.cx.state.inventory;
        let asking = shown.asking.as_ref()?;
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let open = !shown.busy;
        let cancel = inventory(InventoryInput::Ask(None));
        let slot_of = |id: &str| {
            shown
                .boosts
                .value
                .iter()
                .flatten()
                .find(|slot| slot.id == id)
        };
        let warning = || -> Element<'a, Message> {
            form::note(
                theme,
                t(format!(
                    "Boosting this server will prevent transferring this Boost to another server for {COOLDOWN_DAYS} days."
                )),
            )
        };
        let mut parts = Vec::new();
        let (confirm, kind, back): (Option<&str>, Kind, &str) = match asking {
            BoostQuestion::Pick { slot } => {
                let from = slot_of(slot).and_then(|slot| slot.server.clone());
                let title = if from.is_some() {
                    tr("Select a server to transfer to")
                } else {
                    tr("Select a Server")
                };
                parts.push(look.dialog_head(title.to_owned(), cancel.clone()));
                parts.push(
                    form::field(
                        theme,
                        BOOST_SEARCH,
                        tr("Search servers"),
                        &self.s.boost_search,
                    )
                    .on_input(|query| Message::Settings(Event::BoostSearch(query)))
                    .into(),
                );
                parts.push(self.server_choices(slot, from.as_deref()));
                (None, Kind::Primary, tr("Cancel"))
            }
            BoostQuestion::Move { slot, server } => {
                let from = slot_of(slot).and_then(|slot| slot.server.clone());
                let to = self.server_name(Some(server));
                if let Some(from) = from {
                    parts.push(look.dialog_head(tr("Transfer Boost").to_owned(), cancel.clone()));
                    parts.push(form::note(
                        theme,
                        tr(
                            "Are you sure you want to transfer this Server Boost? The current server will lose progress if you continue.",
                        ),
                    ));
                    parts.push(self.server_line(tr("Current server"), Some(&from)));
                    parts.push(self.server_line(tr("Move boost to"), Some(server)));
                    parts.push(warning());
                    (Some(tr("Transfer Boost")), Kind::Primary, tr("Cancel"))
                } else {
                    parts.push(
                        look.dialog_head(
                            tr("Ready to Boost this server?").to_owned(),
                            cancel.clone(),
                        ),
                    );
                    parts.push(text(to).size(16).font(BOLD).color(theme.text).into());
                    parts.push(warning());
                    (Some(tr("Boost")), Kind::Primary, tr("Cancel"))
                }
            }
            BoostQuestion::Cancel { .. } => {
                parts.push(look.dialog_head(tr("Cancel Server Boost").to_owned(), cancel.clone()));
                parts.push(form::note(
                    theme,
                    tr(
                        "Are you sure you want to cancel this Server Boost? We'll smash this gem to pieces.",
                    ),
                ));
                parts.push(form::note(
                    theme,
                    tr(
                        "It will be removed from associated servers and canceled from your subscription at the end of your billing period.",
                    ),
                ));
                (Some(tr("Yes, Cancel Boost")), Kind::Danger, tr("Cancel"))
            }
            BoostQuestion::Uncancel { .. } => {
                parts.push(
                    look.dialog_head(tr("Uncancel Boost Subscription").to_owned(), cancel.clone()),
                );
                parts.push(form::note(
                    theme,
                    tr("Would you like to uncancel this Server Boost?"),
                ));
                (
                    Some(tr("Yes, Uncancel Now")),
                    Kind::Primary,
                    tr("Never Mind"),
                )
            }
        };
        if let Some(error) = &shown.error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        let mut buttons =
            vec![action(theme, back, Kind::Ghost, open.then(|| cancel.clone())).into()];
        if let Some(confirm) = confirm {
            buttons.push(
                action(
                    theme,
                    confirm,
                    kind,
                    open.then(|| inventory(InventoryInput::Confirm)),
                )
                .into(),
            );
        }
        parts.push(backcord_iced_kit::dialog::buttons(buttons));
        let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH);
        Some(look.framed(parts, width, if open { cancel } else { Message::Nothing }))
    }

    /// A server named in the question before moving a boost, under what it
    /// is to the move.
    fn server_line(self, label: &'a str, server: Option<&str>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = self.server_name(server);
        let icon = self.boosted(server).and_then(|found| found.icon.as_deref());
        column![
            text(label).size(12).font(BOLD).color(theme.muted),
            row![
                self.cx.avatar(icon, &name, 24.0, 8.0, 1.0),
                text(name).size(14).color(theme.text)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ]
        .spacing(4)
        .into()
    }

    /// The Discord servers a boost can go to, all but the one it's on,
    /// the first [`SHOWN_SERVERS`] whose names hold the search; a click
    /// asks before moving it.
    fn server_choices(self, slot: &str, from: Option<&str>) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let query = self.s.boost_search.trim().to_lowercase();
        let preview = self.cx.state.preview;
        let rows: Vec<Element<'a, Message>> = self
            .cx
            .state
            .servers
            .iter()
            .filter(|server| (server.discord || preview) && Some(server.id.as_str()) != from)
            .filter(|server| query.is_empty() || server.name.to_lowercase().contains(&query))
            .take(SHOWN_SERVERS)
            .map(|server| {
                let (hover, ink) = (theme.hover, theme.text);
                crate::widgets::press::key_button(
                    server.name.as_str(),
                    theme.text,
                    6.0,
                    Some(inventory(InventoryInput::Ask(Some(BoostQuestion::Move {
                        slot: slot.to_owned(),
                        server: server.id.clone(),
                    })))),
                    button(
                        row![
                            self.cx
                                .avatar(server.icon.as_deref(), &server.name, 32.0, 10.0, 1.0),
                            crate::elide::elide(server.name.as_str())
                                .size(15)
                                .color(ink)
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 8])
                    .width(Length::Fill)
                    .on_press(inventory(InventoryInput::Ask(Some(BoostQuestion::Move {
                        slot: slot.to_owned(),
                        server: server.id.clone(),
                    }))))
                    .style(move |_, status| button::Style {
                        background: matches!(
                            status,
                            button::Status::Hovered | button::Status::Pressed
                        )
                        .then(|| hover.into()),
                        border: iced::Border::default().rounded(6),
                        ..button::Style::default()
                    }),
                )
            })
            .collect();
        if rows.is_empty() {
            return form::note(
                theme,
                backcord_iced_kit::i18n::tr("Couldn't find any guilds by that name."),
            );
        }
        iced::widget::Column::from_vec(rows)
            .spacing(2)
            .width(Length::Fill)
            .into()
    }

    pub(in crate::settings) fn gift_inventory_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let shown = &self.cx.state.inventory;
        let mut parts = vec![form::title(theme, tr("Gift Inventory"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        let redeem = Message::Settings(Event::Redeem);
        let mut codes = vec![
            form::heading(theme, tr("Redeem Codes")),
            form::note(theme, tr("Received a code for Nitro or a game?")),
            form::beside(
                form::field(
                    theme,
                    REDEEM_FIELD,
                    "WUMP-AAAAA-BBBBB-CCCCC",
                    &self.s.redeem,
                )
                .on_input(|typed| Message::Settings(Event::RedeemTyped(typed)))
                .on_submit(redeem.clone())
                .width(Length::Fill),
                action(theme, tr("Redeem"), Kind::Primary, Some(redeem)),
            ),
        ];
        if self.s.redeem_invalid {
            codes.push(form::error(theme, tr("Invalid code entered")).into());
        }
        parts.push(form::group(codes));
        parts.push(form::heading(theme, tr("Gifts I Purchased")));
        if let Some(error) = &shown.gift_error {
            parts.push(
                form::error(theme, t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        let gifts = &shown.gifts;
        if let Some(waiting) = self.waiting(
            gifts.error.is_some(),
            gifts.value.is_none(),
            InventoryInput::LoadGifts,
        ) {
            parts.push(waiting);
        }
        if let Some(list) = gifts.value.as_deref() {
            if list.is_empty() {
                parts.push(form::group([
                    form::note(theme, tr("There are no gifts.")),
                    form::note(
                        theme,
                        tr("Feeling generous? Give someone the gift of Nitro and make their day!"),
                    ),
                ]));
            }
            let now = backcord_core::clock::now_ms();
            parts.extend(list.iter().map(|gift| self.gift_card(gift, now)));
        }
        form::page(parts)
    }

    /// A kind of gift's card: what it grants and for how long, how many
    /// there are, each link that still works, and Generate Link while a
    /// gift has none.
    fn gift_card(self, gift: &'a Gift, now: u64) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let name = &gift.name;
        let title = match gift.interval {
            Some((1, 1)) => t(format!("{name} (1 month)")),
            Some((1, count)) => t(format!("{name} ({count} months)")),
            Some((2, 1)) => t(format!("{name} (1 year)")),
            Some((2, count)) => t(format!("{name} ({count} years)")),
            _ => name.clone(),
        };
        let copies = match gift.copies {
            1 => tr("1 copy").to_owned(),
            count => t(format!("{count} copies")),
        };
        let mut card = column![
            row![
                self.cx.look.glyph(Icon::Gem, 24, theme.accent),
                column![
                    text(title).size(16).font(BOLD).color(theme.text),
                    text(copies).size(14).color(theme.muted)
                ]
                .spacing(2)
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        ]
        .spacing(10);
        for link in &gift.codes {
            card = card.push(form::rule(theme));
            card = card.push(self.gift_link_row(link, now));
        }
        if gift.copies > gift.codes.len() {
            let kind = (gift.sku.clone(), gift.plan.clone());
            let making = self.cx.state.inventory.making.contains(&kind);
            if !gift.codes.is_empty() {
                card = card.push(form::note(
                    theme,
                    tr("You have more gifts! Make another link?"),
                ));
            }
            card = card.push(
                action(
                    theme,
                    tr("Generate Link"),
                    Kind::Primary,
                    (!making).then(|| {
                        inventory(InventoryInput::MakeLink {
                            sku: kind.0,
                            plan: kind.1,
                        })
                    }),
                )
                .small(),
            );
        }
        form::card(theme, card.width(Length::Fill))
    }

    /// A gift link: hidden, Copy and Revoke, and when it stops working.
    fn gift_link_row(self, link: &'a GiftLink, now: u64) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let mut words = column![
            text(tr("Gift code hidden. Use copy button."))
                .size(14)
                .color(theme.text)
        ]
        .spacing(2);
        if let Some(expires) = link.expires {
            let hours = expires.saturating_sub(now).div_ceil(3_600_000);
            words = words.push(
                text(match hours {
                    1 => tr("Link expires in 1 hour").to_owned(),
                    hours => t(format!("Link expires in {hours} hours")),
                })
                .size(12)
                .color(theme.muted),
            );
        }
        row![
            container(words).width(Length::Fill),
            action(
                theme,
                tr("Copy"),
                Kind::Plain,
                Some(Message::Settings(Event::CopyGiftLink(link.code.clone()))),
            )
            .small(),
            action(
                theme,
                tr("Revoke"),
                Kind::Danger,
                Some(inventory(InventoryInput::Revoke(link.code.clone()))),
            )
            .small()
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_code_or_its_link() {
        assert_eq!(typed_code(" AbCd-1234 ").as_deref(), Some("AbCd-1234"));
        assert_eq!(
            typed_code("https://discord.gift/2CG6SV9QtRxerJTgCYNDnU7M").as_deref(),
            Some("2CG6SV9QtRxerJTgCYNDnU7M")
        );
        assert_eq!(typed_code("discord.com/gifts/abc/").as_deref(), Some("abc"));
        assert_eq!(typed_code(""), None);
        assert_eq!(typed_code("not a code"), None);
    }

    #[test]
    fn words_a_cooldown_by_what_is_left() {
        const MINUTE: u64 = 60_000;
        assert_eq!(
            cooldown_words(3 * 1440 * MINUTE, 0),
            "Cooldown! Boost cannot be moved for 3 days."
        );
        assert_eq!(
            cooldown_words(125 * MINUTE, 0),
            "Cooldown! Boost cannot be moved for 2 hours and 5 minutes."
        );
        assert_eq!(
            cooldown_words(MINUTE, 0),
            "Cooldown! Boost cannot be moved for 1 minute."
        );
    }
}
