//! Nitro, Subscriptions and Billing, Discord's settings pages for what the
//! account pays for. Nitro: its plan, and those on sale at this country's
//! prices, subscribed to or changed to. Subscriptions: each with its
//! renewal and method, canceled at its period's end or kept again. Billing:
//! the saved methods and the payments made. The core does it all
//! (`AppState::billing`); here are the pages and their dialog.
//!
//! Money goes only by the dialog's button, which says the amount and which
//! Enter doesn't press. A method is added on Discord's page: a card's
//! number never passes through BACKCORD. See docs/discord/billing.md.

use backcord_core::application::{
    BillingInput, BillingNotice, BillingQuestion, OrderDialog, OrderStage,
};
use backcord_core::chat::{
    BillingInvoice, BillingMethod, BillingPurpose, BillingQuote, NITRO_BASIC_SKU, NITRO_SKU,
    NitroPlan, Payment, PaymentMethod, PaymentState, SavedMethod, Subscription, SubscriptionKind,
    SubscriptionStatus,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    advanced::Shell,
    keyboard,
    widget::{column, container, row, text},
};

use super::{AccountEvent, account_message};
use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::BOLD,
    form,
    pictures::Icon,
    shop::{method_words, money, paragraph, total_line},
    widgets::{At, Hooks, Inner, Wrap},
};

fn billing(input: BillingInput) -> Message {
    Message::Settings(Event::Billing(input))
}

/// A day as the pages write it.
fn day(at: u64) -> String {
    backcord_core::clock::profile_day(at / 1000)
}

/// An amount with its currency's code, as several share a sign.
fn exact(amount: i64, currency: &str, exponent: u8) -> String {
    let shown = money(amount, currency, exponent);
    let code = currency.to_uppercase();
    if shown.ends_with(&code) {
        shown
    } else {
        format!("{shown} {code}")
    }
}

fn total(invoice: &BillingInvoice) -> String {
    exact(invoice.total, &invoice.currency, invoice.exponent)
}

/// A saved method: its brand and last four digits.
fn method_name(method: &SavedMethod) -> String {
    method_words(&PaymentMethod {
        id: String::new(),
        kind: method.kind,
        brand: method.brand.clone(),
        last_4: method.last_4.clone(),
        email: None,
        invalid: method.invalid,
        default: method.default,
    })
}

/// Whether a card's last month is over in `month`, as "2026-12".
fn expired((ends, year): (u32, u32), month: &str) -> bool {
    format!("{year:04}-{ends:02}").as_str() < month
}

/// Nitro's name by its SKU.
fn nitro_name(sku: &str) -> &'static str {
    tr(if sku == NITRO_BASIC_SKU {
        "Nitro Basic"
    } else {
        "Nitro"
    })
}

/// A plan's name with how often it's paid.
fn plan_name(plan: &NitroPlan) -> String {
    let name = nitro_name(&plan.sku);
    if plan.yearly {
        t(format!("{name}, yearly"))
    } else {
        t(format!("{name}, monthly"))
    }
}

/// How an order renews: at what, how often and from when.
fn renewal_words(quote: &BillingQuote, yearly: Option<bool>) -> String {
    let (amount, from) = (total(&quote.renewal), day(quote.renews));
    match yearly {
        Some(false) => t(format!("Renews at {amount} every month from {from}.")),
        Some(true) => t(format!("Renews at {amount} every year from {from}.")),
        None => t(format!("Renews at {amount} each period from {from}.")),
    }
}

/// Whether what an invoice pays for is a year long, by its dates.
fn spans_year(invoice: &BillingInvoice) -> Option<bool> {
    let days = invoice.until?.checked_sub(invoice.from?)? / 86_400_000;
    match days {
        27..=32 => Some(false),
        360..=370 => Some(true),
        _ => None,
    }
}

fn state_words(status: SubscriptionStatus) -> &'static str {
    tr(match status {
        SubscriptionStatus::Active => "Active",
        SubscriptionStatus::Unpaid => "Unpaid",
        SubscriptionStatus::PastDue | SubscriptionStatus::Retrying => "Payment overdue",
        SubscriptionStatus::OnHold => "On hold: the payment failed",
        SubscriptionStatus::Canceled => "Canceled",
        SubscriptionStatus::Paused => "Paused",
        SubscriptionStatus::PausePending => "Pauses at the end of the period",
        SubscriptionStatus::Ended | SubscriptionStatus::Unknown => "Ended",
    })
}

/// Around the button that pays: Enter, which a hand rests on, doesn't press
/// it, though the keys are on it; a click or Space does.
///
/// Nor does anything for a moment after its price shows or changes: a
/// second click meant for what was there before would pay it unread.
struct NoEnter {
    words: String,
}

const UNREAD: std::time::Duration =
    std::time::Duration::from_millis(if cfg!(test) { 0 } else { 700 });

/// The price shown, and since when.
#[derive(Default)]
struct Shown(Option<(String, std::time::Instant)>);

impl Hooks<Message> for NoEnter {
    type State = Shown;

    fn update(
        &mut self,
        state: &mut Shown,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if state
            .0
            .as_ref()
            .is_none_or(|(words, _)| *words != self.words)
        {
            state.0 = Some((self.words.clone(), std::time::Instant::now()));
        }
        let unread = state
            .0
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() < UNREAD);
        if unread
            && matches!(
                event,
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
                    | iced::Event::Touch(iced::touch::Event::FingerPressed { .. })
                    | iced::Event::Keyboard(keyboard::Event::KeyPressed { .. })
            )
        {
            return;
        }
        if let iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            ..
        }) = event
        {
            return;
        }
        child.update(shell);
    }
}

impl<'a> Page<'a> {
    /// The plan of Nitro `id`, if it's on sale.
    fn sold(self, id: &str) -> Option<&'a NitroPlan> {
        let overview = self.cx.state.billing.overview.value.as_ref()?;
        overview.plans.iter().find(|plan| plan.id == id)
    }

    /// The plan of Nitro a subscription has, or has from its renewal.
    fn sold_in(self, items: &[backcord_core::chat::SubscriptionItem]) -> Option<&'a NitroPlan> {
        items.iter().find_map(|item| self.sold(&item.plan))
    }

    fn subscription_name(self, found: &Subscription) -> String {
        if let Some(plan) = self.sold_in(&found.items) {
            return plan_name(plan);
        }
        found.name.clone().unwrap_or_else(|| {
            tr(match found.kind {
                SubscriptionKind::Nitro => "Nitro",
                SubscriptionKind::Server => "Server Boost",
                SubscriptionKind::App => "App subscription",
            })
            .to_owned()
        })
    }

    /// What the pages say above all: a change done, or why one wasn't.
    fn billing_said(self, parts: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.billing;
        if let Some(notice) = shown.notice {
            let words = tr(match notice {
                BillingNotice::Canceled => {
                    "Canceled. It works until the end of the period paid for."
                }
                BillingNotice::DefaultMade => "Default payment method changed.",
                BillingNotice::MethodRemoved => "Payment method removed.",
            });
            parts.push(text(words).size(14).color(crate::style::good(theme)).into());
        }
        if let Some(error) = &shown.error
            && shown.asking.is_none()
            && shown.order.is_none()
        {
            parts.push(paragraph(t(error.clone()), 14, theme.danger_text));
        }
    }

    /// A list's error with Retry, or Loading..., before it's read.
    fn billing_waiting(
        self,
        error: bool,
        loading: bool,
        retry: BillingInput,
    ) -> Option<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        if error {
            return Some(form::beside(
                form::error(theme, tr("Something went wrong...")),
                action(theme, tr("Retry"), Kind::Plain, Some(billing(retry))),
            ));
        }
        loading.then(|| form::coming(theme, tr("Loading...")))
    }

    /// Whether the overview is still to be read, and what says so.
    fn overview_waiting(self) -> Option<Element<'a, Message>> {
        let overview = &self.cx.state.billing.overview;
        self.billing_waiting(
            overview.error.is_some(),
            overview.value.is_none(),
            BillingInput::Load,
        )
    }

    /// Discord's own page, for what isn't done here.
    fn open_on_discord(self, address: &'static str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        form::buttons([action(
            theme,
            tr("Open on Discord"),
            Kind::Plain,
            Some(account_message(AccountEvent::Open(address))),
        )
        .icon(
            self.cx
                .look
                .icon(Icon::Globe, 18, crate::theme::rgb(theme.text)),
        )
        .into()])
    }

    pub(in crate::settings) fn nitro_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::title(theme, tr("Nitro"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(self.nitro_card());
        self.billing_said(&mut parts);
        parts.extend(self.overview_waiting());
        if let Some(overview) = &self.cx.state.billing.overview.value {
            let own = overview
                .subscriptions
                .iter()
                .find(|found| found.kind == SubscriptionKind::Nitro);
            if let Some(own) = own {
                parts.push(self.subscription_card(own));
            }
            if overview.plans.is_empty() {
                parts.push(form::note(
                    theme,
                    tr("Discord didn't say its prices. They are on its own page."),
                ));
            } else {
                parts.push(form::heading(theme, tr("Plans")));
            }
            for sku in [NITRO_BASIC_SKU, NITRO_SKU] {
                let plans: Vec<&NitroPlan> = overview
                    .plans
                    .iter()
                    .filter(|plan| plan.sku == sku)
                    .collect();
                if !plans.is_empty() {
                    parts.push(self.plan_card(sku, plans, own));
                }
            }
        }
        parts.push(form::note(
            theme,
            tr("Trials, offers, gifts and Nitro Squads are on Discord's page."),
        ));
        parts.push(self.open_on_discord("https://discord.com/settings/premium"));
        form::page(parts)
    }

    /// One of the kinds of Nitro: what it has, and each plan of it with its
    /// price and what can be done with it.
    fn plan_card(
        self,
        sku: &str,
        plans: Vec<&'a NitroPlan>,
        own: Option<&'a Subscription>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let has = if sku == NITRO_BASIC_SKU {
            "Custom emoji and stickers in every server, and uploads up to 50 MB."
        } else {
            "Custom emoji and stickers in every server, uploads up to 500 MB, messages up to 4,000 characters, HD streaming, more for your profile, and 2 Boosts."
        };
        let mut card = column![
            row![
                self.cx.look.glyph(Icon::Gem, 24, theme.accent),
                text(nitro_name(sku)).size(16).font(BOLD).color(theme.text)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            paragraph(tr(has), 14, theme.muted),
        ]
        .spacing(10)
        .width(Length::Fill);
        for plan in plans {
            let Some(price) = &plan.price.money else {
                continue;
            };
            let amount = i64::try_from(price.amount).unwrap_or(i64::MAX);
            let amount = exact(amount, &price.currency, price.exponent);
            let words = if plan.yearly {
                t(format!("{amount} every year"))
            } else {
                t(format!("{amount} every month"))
            };
            let has = |items: &[backcord_core::chat::SubscriptionItem]| {
                items.iter().any(|item| item.plan == plan.id)
            };
            let act: Element<'a, Message> = match own {
                Some(own) if has(&own.items) => text(tr("Your plan"))
                    .size(14)
                    .color(crate::style::good(theme))
                    .into(),
                Some(own) if has(&own.next_items) => text(tr("From the next renewal"))
                    .size(14)
                    .color(theme.muted)
                    .into(),
                Some(own) => {
                    // Only one paid for as it should be, whose plan is
                    // known, changes here.
                    let can = own.status == SubscriptionStatus::Active
                        && !own.elsewhere
                        && self.sold_in(&own.items).is_some();
                    action(
                        theme,
                        tr("Change Plan"),
                        Kind::Plain,
                        can.then(|| {
                            billing(BillingInput::Order(BillingPurpose::Change {
                                subscription: own.id.clone(),
                                plan: plan.id.clone(),
                            }))
                        }),
                    )
                    .small()
                    .into()
                }
                None => action(
                    theme,
                    tr("Subscribe"),
                    Kind::Plain,
                    Some(billing(BillingInput::Order(BillingPurpose::Subscribe {
                        plan: plan.id.clone(),
                    }))),
                )
                .small()
                .into(),
            };
            card = card.push(form::rule(theme));
            card = card.push(form::beside(paragraph(words, 14, theme.text), act));
        }
        form::card(theme, card)
    }

    pub(in crate::settings) fn subscriptions_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::title(theme, tr("Subscriptions"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        self.billing_said(&mut parts);
        parts.extend(self.overview_waiting());
        if let Some(overview) = &self.cx.state.billing.overview.value {
            if overview.subscriptions.is_empty() {
                parts.push(form::note(theme, tr("You have no subscriptions.")));
            }
            parts.extend(
                overview
                    .subscriptions
                    .iter()
                    .map(|found| self.subscription_card(found)),
            );
        }
        parts.push(form::note(
            theme,
            tr("Pausing a subscription and changing its payment method are on Discord's page."),
        ));
        parts.push(self.open_on_discord("https://discord.com/settings/subscriptions"));
        form::page(parts)
    }

    /// A subscription: its plan, how it stands, what it renews at and
    /// when, what pays it, and what can be done with it.
    fn subscription_card(self, found: &'a Subscription) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.billing;
        let now = backcord_core::clock::now_ms();
        let mut card = column![
            text(self.subscription_name(found))
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
            text(state_words(found.status))
                .size(14)
                .color(match found.status {
                    SubscriptionStatus::Active => crate::style::good(theme),
                    SubscriptionStatus::Unpaid
                    | SubscriptionStatus::PastDue
                    | SubscriptionStatus::Retrying
                    | SubscriptionStatus::OnHold => theme.danger_text,
                    _ => theme.muted,
                }),
        ]
        .spacing(6)
        .width(Length::Fill);
        if let Some(trial) = found.trial_ends.filter(|ends| *ends > now) {
            let until = day(trial);
            card = card.push(paragraph(
                t(format!("Free trial until {until}")),
                14,
                theme.text,
            ));
        }
        if let Some(ends) = found.ends {
            let date = day(ends);
            let words = match (&found.renewal, found.status) {
                (_, SubscriptionStatus::Canceled) => t(format!("Works until {date}")),
                (_, SubscriptionStatus::Paused | SubscriptionStatus::PausePending) => {
                    t(format!("Paid until {date}"))
                }
                (Some(renewal), _) => {
                    let amount = total(renewal);
                    t(format!("Renews on {date} for {amount}"))
                }
                (None, _) => t(format!("Renews on {date}")),
            };
            card = card.push(paragraph(words, 14, theme.text));
        }
        if let Some(next) = self.sold_in(&found.next_items) {
            let name = plan_name(next);
            card = card.push(paragraph(
                t(format!("Changes to {name} at the renewal")),
                14,
                theme.muted,
            ));
        }
        if let Some(method) = found.source.as_deref().and_then(|id| shown.method(id)) {
            card = card.push(paragraph(method_name(&method.source), 14, theme.muted));
        }
        if found.elsewhere {
            card = card.push(paragraph(
                tr("Another store bills this one: it changes only there."),
                14,
                theme.muted,
            ));
        }
        let mut buttons: Vec<Element<'a, Message>> = Vec::new();
        if found.resumable(now) {
            buttons.push(
                action(
                    theme,
                    tr("Resume"),
                    Kind::Primary,
                    Some(billing(BillingInput::Order(BillingPurpose::Resume {
                        subscription: found.id.clone(),
                    }))),
                )
                .small()
                .into(),
            );
        }
        if found.cancelable() {
            buttons.push(
                action(
                    theme,
                    tr("Cancel Subscription"),
                    Kind::Danger,
                    (!shown.busy).then(|| {
                        billing(BillingInput::Ask(BillingQuestion::Cancel(found.id.clone())))
                    }),
                )
                .small()
                .into(),
            );
        }
        if !buttons.is_empty() {
            card = card.push(form::buttons(buttons));
        }
        form::card(theme, card)
    }

    pub(in crate::settings) fn billing_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::title(theme, tr("Billing"))];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        let shown = &self.cx.state.billing;
        parts.push(form::note(
            theme,
            tr("Discord keeps your cards: BACKCORD sees only their brand, last four digits and expiry, and keeps nothing of this page."),
        ));
        self.billing_said(&mut parts);
        parts.push(form::heading(theme, tr("Payment Methods")));
        parts.extend(self.overview_waiting());
        if let Some(overview) = &shown.overview.value {
            if overview.methods.is_empty() {
                parts.push(form::note(theme, tr("You have no saved payment method.")));
            }
            let today = backcord_core::clock::date(backcord_core::clock::now_ms() / 1000)
                .map(|date| date.format("%Y-%m").to_string())
                .unwrap_or_default();
            parts.extend(
                overview
                    .methods
                    .iter()
                    .map(|method| self.method_card(method, &today)),
            );
        }
        parts.push(form::note(
            theme,
            tr("A new method is added on Discord's page, in your browser."),
        ));
        parts.push(form::buttons([action(
            theme,
            tr("Add Payment Method"),
            Kind::Plain,
            Some(billing(BillingInput::OpenPage)),
        )
        .into()]));
        parts.push(form::heading(theme, tr("Payment History")));
        let payments = &shown.payments;
        if let Some(list) = &payments.value {
            if list.is_empty() {
                parts.push(form::note(theme, tr("No payments yet.")));
            }
            parts.extend(list.iter().map(|payment| self.payment_card(payment)));
        }
        parts.extend(self.billing_waiting(
            payments.error.is_some(),
            payments.value.is_none(),
            if payments.value.is_some() {
                BillingInput::LoadOlder
            } else {
                BillingInput::LoadPayments
            },
        ));
        if shown.older && payments.error.is_none() && payments.value.is_some() {
            parts.push(form::buttons([action(
                theme,
                tr("Show more"),
                Kind::Plain,
                (!payments.loading).then(|| billing(BillingInput::LoadOlder)),
            )
            .into()]));
        }
        form::page(parts)
    }

    /// A saved method: what it is, when it ends, its address once asked
    /// for, and what can be done with it.
    fn method_card(self, method: &'a BillingMethod, today: &str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.billing;
        let source = &method.source;
        let mut words = column![
            text(method_name(source))
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
        ]
        .spacing(4)
        .width(Length::Fill);
        if let Some((month, year)) = method.expires {
            let over = expired((month, year), today);
            let date = format!("{month:02}/{year}");
            words = words.push(paragraph(
                if over {
                    t(format!("Expired {date}"))
                } else {
                    t(format!("Expires {date}"))
                },
                14,
                if over { theme.danger_text } else { theme.muted },
            ));
        }
        if source.invalid {
            words = words.push(paragraph(
                tr("Discord can't charge it any more"),
                14,
                theme.danger_text,
            ));
        }
        if source.default {
            words = words.push(paragraph(tr("Default"), 14, crate::style::good(theme)));
        }
        let address = shown
            .address
            .as_ref()
            .filter(|(asked, _)| {
                *asked == source.id
                    && !self.cx.stream_proof
                    && self.cx.state.voice.sharing.is_none()
            })
            .map(|(_, address)| address);
        if let Some(address) = address {
            if let Some(found) = &address.value {
                if found.0.is_empty() {
                    words = words.push(paragraph(
                        tr("Discord gives no address for it."),
                        14,
                        theme.muted,
                    ));
                }
                for line in &found.0 {
                    words = words.push(paragraph(line.as_str(), 14, theme.text));
                }
            } else if let Some(error) = &address.error {
                words = words.push(paragraph(t(error.clone()), 14, theme.danger_text));
            } else {
                words = words.push(paragraph(tr("Loading..."), 14, theme.muted));
            }
        }
        let mut buttons: Vec<Element<'a, Message>> = Vec::new();
        if !source.default && !source.invalid {
            buttons.push(
                action(
                    theme,
                    tr("Make Default"),
                    Kind::Plain,
                    (!shown.busy).then(|| billing(BillingInput::MakeDefault(source.id.clone()))),
                )
                .small()
                .into(),
            );
        }
        buttons.push(
            action(
                theme,
                if address.is_some() {
                    tr("Hide Billing Address")
                } else {
                    tr("Show Billing Address")
                },
                Kind::Plain,
                Some(billing(BillingInput::Address(
                    address.is_none().then(|| source.id.clone()),
                ))),
            )
            .small()
            .into(),
        );
        buttons.push(
            action(
                theme,
                tr("Remove"),
                Kind::Danger,
                (!shown.busy).then(|| {
                    billing(BillingInput::Ask(BillingQuestion::RemoveMethod(
                        source.id.clone(),
                    )))
                }),
            )
            .small()
            .into(),
        );
        form::card(
            theme,
            column![words, form::buttons(buttons)]
                .spacing(12)
                .width(Length::Fill),
        )
    }

    /// A payment: its day, item, amount, state and refund.
    fn payment_card(self, payment: &'a Payment) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let amount = |of: i64| exact(of, &payment.currency, payment.exponent);
        let (state, bad) = match payment.state {
            PaymentState::Pending => ("Pending", false),
            PaymentState::Completed => ("Paid", false),
            PaymentState::Failed => ("Failed", true),
            PaymentState::Reversed => ("Reversed", true),
            PaymentState::Refunded => ("Refunded", false),
            PaymentState::Canceled => ("Canceled", true),
            PaymentState::Unknown => ("Unknown state", false),
        };
        let mut line = tr(state).to_owned();
        if let Some(at) = payment.at {
            line = format!("{} · {line}", t(day(at)));
        }
        if payment.gift {
            line = format!("{line} · {}", tr("Gift"));
        }
        if let Some(source) = &payment.source {
            line = format!("{line} · {}", method_name(source));
        }
        let item = if payment.item.is_empty() {
            tr("Payment")
        } else {
            payment.item.as_str()
        };
        let mut words = column![
            paragraph(item, 14, theme.text),
            paragraph(line, 12, if bad { theme.danger_text } else { theme.muted }),
        ]
        .spacing(2)
        .width(Length::Fill);
        if payment.refunded > 0 {
            let refunded = amount(payment.refunded);
            words = words.push(paragraph(
                t(format!("Refunded: {refunded}")),
                12,
                theme.muted,
            ));
        }
        form::card(
            theme,
            form::beside(
                words,
                text(amount(payment.amount))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::None),
            ),
        )
    }

    /// These pages' dialog over the card: an order's, or a question.
    pub(in crate::settings) fn billing_dialog(self) -> Option<Element<'a, Message>> {
        let shown = &self.cx.state.billing;
        if let Some(order) = &shown.order {
            return Some(self.order_dialog(order));
        }
        let asking = shown.asking.as_ref()?;
        let look = self.cx.look;
        let theme = look.theme;
        let open = !shown.busy;
        let close = billing(BillingInput::Close);
        let mut parts = Vec::new();
        let (confirm, back) = match asking {
            BillingQuestion::Cancel(id) => {
                let found = shown.subscription(id)?;
                parts.push(look.dialog_head(tr("Cancel Subscription"), close.clone()));
                let name = self.subscription_name(found);
                parts.push(form::note(
                    theme,
                    match found.ends.map(day) {
                        Some(date) => t(format!(
                            "{name} keeps working until {date}, then ends and isn't charged again."
                        )),
                        None => t(format!(
                            "{name} ends with the period you paid for and isn't charged again."
                        )),
                    },
                ));
                if found.items.len() > 1 {
                    parts.push(form::note(
                        theme,
                        tr("The Boosts paid with this subscription end with it."),
                    ));
                }
                (tr("Cancel Subscription"), tr("Never Mind"))
            }
            BillingQuestion::RemoveMethod(id) => {
                let method = shown.method(id)?;
                parts.push(look.dialog_head(tr("Remove Payment Method"), close.clone()));
                let name = method_name(&method.source);
                parts.push(form::note(
                    theme,
                    t(format!("Remove {name} from your Discord account?")),
                ));
                (tr("Remove"), tr("Cancel"))
            }
        };
        if let Some(error) = &shown.error {
            parts.push(paragraph(t(error.clone()), 14, theme.danger_text));
        }
        parts.push(backcord_iced_kit::dialog::buttons([
            action(theme, back, Kind::Ghost, open.then(|| close.clone())).into(),
            action(
                theme,
                confirm,
                Kind::Danger,
                open.then(|| billing(BillingInput::ConfirmAsked)),
            )
            .into(),
        ]));
        Some(self.billing_frame(parts, open))
    }

    fn billing_frame(self, parts: Vec<Element<'a, Message>>, open: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH);
        let close = if open {
            billing(BillingInput::Close)
        } else {
            Message::Nothing
        };
        look.framed(parts, width, close)
    }

    /// An order: its item, what Discord's preview charges now and at each
    /// renewal, from when, and through which method; and the button that
    /// says the amount.
    fn order_dialog(self, order: &'a OrderDialog) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let shown = &self.cx.state.billing;
        let sending = order.stage == OrderStage::Sending;
        let close = billing(BillingInput::Close);
        let (title, plan, old) = match &order.purpose {
            BillingPurpose::Subscribe { plan } => (tr("Subscribe"), self.sold(plan), None),
            BillingPurpose::Change { subscription, plan } => (
                tr("Change Plan"),
                self.sold(plan),
                shown.subscription(subscription),
            ),
            BillingPurpose::Resume { subscription } => (
                tr("Resume Subscription"),
                shown
                    .subscription(subscription)
                    .and_then(|found| self.sold_in(&found.items)),
                shown.subscription(subscription),
            ),
        };
        let item = match (plan, old) {
            (Some(plan), _) => plan_name(plan),
            (None, Some(old)) => self.subscription_name(old),
            (None, None) => tr("Subscription").to_owned(),
        };
        let mut parts = vec![
            look.dialog_head(
                title,
                if sending {
                    Message::Nothing
                } else {
                    close.clone()
                },
            ),
            text(item)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        ];
        let last = |label: &'static str| {
            backcord_iced_kit::dialog::buttons([action(
                theme,
                label,
                Kind::Plain,
                Some(close.clone()),
            )
            .into()])
        };
        match &order.stage {
            OrderStage::Done => {
                parts.push(form::note(theme, tr("Done. Discord has taken your order.")));
                parts.push(last(tr("Close")));
                return self.billing_frame(parts, true);
            }
            OrderStage::Elsewhere(_) => {
                parts.push(form::note(
                    theme,
                    tr("Your bank or Discord asks for another step, which goes on in your browser. Nothing is sent again from here."),
                ));
                parts.push(backcord_iced_kit::dialog::buttons([
                    action(
                        theme,
                        tr("Open Discord"),
                        Kind::Plain,
                        Some(billing(BillingInput::OpenPage)),
                    )
                    .into(),
                    action(theme, tr("Close"), Kind::Ghost, Some(close.clone())).into(),
                ]));
                return self.billing_frame(parts, true);
            }
            OrderStage::Unanswered { looked } => {
                parts.push(paragraph(
                    if *looked {
                        tr("Discord didn't answer. Read again, your account shows no change and no new payment. Nothing is sent again by itself: look at Payment History before trying again.")
                    } else {
                        tr("Discord didn't answer, so this may have gone through. Nothing is sent again by itself: look at Payment History before trying again.")
                    },
                    14,
                    theme.danger_text,
                ));
                parts.push(last(tr("Close")));
                return self.billing_frame(parts, true);
            }
            OrderStage::Review | OrderStage::Sending | OrderStage::Refused(_) => {}
        }
        parts.push(self.order_methods(order, sending));
        let quote = order.quote.value.as_ref().filter(|_| !order.quote.loading);
        let yearly = plan
            .map(|plan| plan.yearly)
            .or_else(|| quote.and_then(|quote| spans_year(&quote.renewal)));
        if order.source.is_some() {
            if let Some(why) = &order.quote.error {
                parts.push(paragraph(t(why.clone()), 14, theme.danger_text));
            } else if let Some(quote) = quote {
                parts.push(self.order_price(quote, yearly));
            } else {
                parts.push(paragraph(tr("Getting the price..."), 14, theme.muted));
            }
        }
        if order.repriced {
            parts.push(paragraph(
                tr("The price changed and nothing was charged. Look at the new one before you confirm."),
                14,
                theme.danger_text,
            ));
        }
        if let OrderStage::Refused(why) = &order.stage {
            let why = t(why.clone());
            parts.push(paragraph(
                t(format!("Nothing was charged. {why}")),
                14,
                theme.danger_text,
            ));
        }
        if let Some(error) = &shown.error {
            parts.push(paragraph(t(error.clone()), 14, theme.danger_text));
        }
        if sending {
            parts.push(paragraph(tr("Waiting for Discord..."), 14, theme.muted));
        }
        let mut buttons: Vec<Element<'a, Message>> = vec![
            action(
                theme,
                tr("Cancel"),
                Kind::Ghost,
                (!sending).then(|| close.clone()),
            )
            .into(),
        ];
        // Without a price there's no amount to say, so no button.
        if let Some(quote) = quote {
            let label = match &quote.now {
                Some(now) => {
                    let amount = total(now);
                    t(format!("Pay {amount}"))
                }
                None => {
                    let amount = total(&quote.renewal);
                    t(format!("Resume at {amount}"))
                }
            };
            let words = format!("{label} {}", renewal_words(quote, yearly));
            let pay = action(
                theme,
                label,
                Kind::Primary,
                shown.ready().then(|| billing(BillingInput::Confirm)),
            );
            buttons.push(Wrap::new(pay, NoEnter { words }).into());
        }
        parts.push(backcord_iced_kit::dialog::buttons(buttons));
        self.billing_frame(parts, !sending)
    }

    /// What Discord's preview says: what's charged now, taxes and all, and
    /// each renewal.
    fn order_price(self, quote: &'a BillingQuote, yearly: Option<bool>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut lines = column![].spacing(6).width(Length::Fill);
        let invoice = quote.now.as_ref().unwrap_or(&quote.renewal);
        let amount = |of: i64| exact(of, &invoice.currency, invoice.exponent);
        if !invoice.tax_inclusive {
            lines = lines.push(total_line(
                self.cx,
                tr("Subtotal"),
                amount(invoice.subtotal),
                false,
            ));
        }
        lines = lines.push(total_line(
            self.cx,
            if invoice.tax_inclusive {
                tr("Taxes included")
            } else {
                tr("Tax")
            },
            amount(invoice.tax),
            false,
        ));
        if quote.now.is_some() {
            lines = lines.push(total_line(
                self.cx,
                tr("Charged now"),
                amount(invoice.total),
                true,
            ));
        } else {
            lines = lines.push(total_line(
                self.cx,
                tr("Each renewal"),
                amount(invoice.total),
                true,
            ));
            lines = lines.push(paragraph(tr("Nothing is charged now."), 14, theme.text));
        }
        lines = lines.push(paragraph(renewal_words(quote, yearly), 14, theme.text));
        lines = lines.push(paragraph(
            tr("It renews by itself until you cancel it in Subscriptions."),
            12,
            theme.muted,
        ));
        lines.into()
    }

    /// The saved methods an order can be paid with, the chosen one marked;
    /// or that there's none.
    fn order_methods(self, order: &'a OrderDialog, sending: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let methods = self
            .cx
            .state
            .billing
            .overview
            .value
            .as_ref()
            .map_or(&[][..], |overview| &overview.methods);
        let mut list = column![form::heading(theme, tr("PAYMENT METHOD"))]
            .spacing(6)
            .width(Length::Fill);
        if order.source.is_none() {
            list = list.push(paragraph(
                tr("You have no saved payment method."),
                14,
                theme.danger_text,
            ));
            list = list.push(action(
                theme,
                tr("Add Payment Method"),
                Kind::Plain,
                Some(billing(BillingInput::OpenPage)),
            ));
        }
        for method in methods.iter().filter(|method| !method.source.invalid) {
            let id = &method.source.id;
            let chosen = order.source.as_ref() == Some(id);
            let name = method_name(&method.source);
            let line: Element<'a, Message> = if chosen {
                row![
                    self.cx.look.glyph(Icon::Check, 16, theme.accent),
                    paragraph(name, 14, theme.text)
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            } else {
                form::beside(
                    paragraph(name, 14, theme.muted),
                    action(
                        theme,
                        tr("Use This"),
                        Kind::Plain,
                        (!sending).then(|| billing(BillingInput::Source(id.clone()))),
                    )
                    .small(),
                )
            };
            list = list.push(container(line).width(Length::Fill));
        }
        list.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoice(total: i64, currency: &str) -> BillingInvoice {
        BillingInvoice {
            subtotal: total,
            tax: 0,
            total,
            currency: currency.into(),
            exponent: 2,
            tax_inclusive: true,
            from: Some(0),
            until: Some(30 * 86_400_000),
        }
    }

    #[test]
    fn amounts_name_their_currency() {
        assert_eq!(total(&invoice(1219, "eur")), "€12.19 EUR");
        assert_eq!(total(&invoice(1219, "cad")), "$12.19 CAD");
        assert_eq!(total(&invoice(1219, "pln")), "12.19 PLN");
        assert_eq!(spans_year(&invoice(1, "eur")), Some(false));
    }

    #[test]
    fn a_card_is_good_through_its_month() {
        assert!(!expired((12, 2026), "2026-12"));
        assert!(expired((11, 2026), "2026-12"));
        assert!(!expired((1, 2027), "2026-12"));
    }

    /// Says it had a key, as the button with the keys on it does.
    struct Keys;

    impl Hooks<Message> for Keys {
        type State = crate::widgets::Stateless;

        fn update(
            &mut self,
            _state: &mut crate::widgets::Stateless,
            event: &iced::Event,
            _at: At,
            shell: &mut Shell<'_, Message>,
            _child: &mut Inner<'_, '_, Message>,
        ) {
            if let iced::Event::Keyboard(keyboard::Event::KeyPressed { .. }) = event {
                shell.publish(Message::Nothing);
            }
        }
    }

    #[test]
    fn enter_never_pays() {
        use keyboard::key::Named;
        let pressed = |named: Named| {
            let button: Element<'_, Message> = Wrap::new(text("Pay"), Keys).into();
            let guarded: Element<'_, Message> = Wrap::new(
                button,
                NoEnter {
                    words: String::new(),
                },
            )
            .into();
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(200.0, 100.0),
                guarded,
            );
            ui.tap_key(keyboard::Key::Named(named));
            ui.into_messages().count()
        };
        assert_eq!(pressed(Named::Enter), 0);
        assert_eq!(pressed(Named::Space), 1);
    }

    /// Plug-ins, the command line, MCP, the socket, commands and macros
    /// have no way to money: only this page and its hook name what pays.
    #[test]
    fn only_this_page_reaches_what_pays() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder)
                .expect("a source folder")
                .flatten()
            {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|kind| kind == "rs") {
                    found.push(path);
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for of in ["backcord-iced/src", "backcord-core/src"] {
            sources(&crates.join(of), &mut files);
        }
        // Core's own; the settings' hook; the page; and tests.
        const MAY: [&str; 11] = [
            "backcord-core/src/application.rs",
            "backcord-core/src/chat.rs",
            "backcord-core/src/chat/billing.rs",
            "backcord-core/src/application/action.rs",
            "backcord-core/src/application/billing.rs",
            "backcord-core/src/application/dispatch.rs",
            "backcord-core/src/discord_text/billing.rs",
            "backcord-iced/src/settings/mod.rs",
            "backcord-iced/src/settings/events.rs",
            "backcord-iced/src/settings/pages/billing.rs",
            "backcord-iced/src/app/settle.rs",
        ];
        for file in files {
            let name = file.to_string_lossy().replace('\\', "/");
            if name.contains("/tests/") || MAY.iter().any(|may| name.ends_with(may)) {
                continue;
            }
            let source = std::fs::read_to_string(&file).expect("a source file");
            for pays in [
                "BillingInput",
                "Action::Billing",
                "BillingAsk",
                "Discord::pay",
            ] {
                assert!(!source.contains(pays), "{name} names {pays}");
            }
        }
    }
}
