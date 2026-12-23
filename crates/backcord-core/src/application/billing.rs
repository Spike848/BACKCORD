//! Nitro, Subscriptions and Billing, Discord's settings pages for what the
//! account pays for: its subscriptions, canceled, kept again or changed to
//! another plan; Nitro subscribed to with a saved method; the methods; and
//! the payments made.
//!
//! Money goes only from an [`OrderDialog`] that shows what Discord's own
//! preview said, by [`BillingInput::Confirm`], which only that dialog's button
//! sends: once, and nothing while an answer is waited for. What's read is
//! kept in memory only while Settings is open. See docs/discord/billing.md.

use super::shop::{BILLING_PAGE, checkout_id};
use super::*;
use crate::chat::{
    BillingAddress, BillingAnswer, BillingAsk, BillingMethod, BillingOrder, BillingOverview,
    BillingPurpose, BillingQuote, BillingWent, PAYMENTS_READ, Payment, Subscription,
};

const PREVIEW: &str = "The preview can't change a Discord account.";
const OFFLINE: &str = "Discord isn't connected, so nothing about payments can change.";
const SHOWN: &str = "Nothing about payments changes while BACKCORD is locked or shown to others.";

/// Where an order is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderStage {
    /// Showing the price, waiting for its button.
    Review,
    /// Sent; its button is locked until Discord answers.
    Sending,
    Done,
    /// The bank or Discord wants another step, on this page of theirs.
    Elsewhere(String),
    /// Refused, with why: nothing was charged.
    Refused(String),
    /// No answer came. `looked`: the account read again shows nothing of it.
    Unanswered {
        looked: bool,
    },
}

/// An order being looked over.
#[derive(Clone, Debug)]
pub struct OrderDialog {
    pub purpose: BillingPurpose,
    /// The saved method that pays.
    pub source: Option<String>,
    pub quote: Loaded<BillingQuote>,
    /// The price changed since it was confirmed: it's asked again.
    pub repriced: bool,
    pub stage: OrderStage,
    load_id: String,
}

/// A question before a change that charges nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BillingQuestion {
    /// Cancels a subscription at its period's end.
    Cancel(String),
    /// Takes a saved method off the account.
    RemoveMethod(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingNotice {
    Canceled,
    DefaultMade,
    MethodRemoved,
}

/// The pages' state.
#[derive(Clone, Debug, Default)]
pub struct Billing {
    pub overview: Loaded<BillingOverview>,
    pub payments: Loaded<Vec<Payment>>,
    /// Discord has older payments than those read.
    pub older: bool,
    /// The method whose address was asked for, and the address.
    pub address: Option<(String, Loaded<BillingAddress>)>,
    pub order: Option<OrderDialog>,
    pub asking: Option<BillingQuestion>,
    /// Waiting for Discord to do what a question confirmed, or to make a
    /// method the default.
    pub busy: bool,
    pub error: Option<String>,
    pub notice: Option<BillingNotice>,
    /// The last order without an answer, and its checkout's id: ordered
    /// again it's the same checkout, which Discord charges once.
    unanswered: Option<(BillingPurpose, String)>,
}

/// Something done on these pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BillingInput {
    /// A page showed, or Retry was pressed.
    Load,
    LoadPayments,
    /// The payments before the last shown.
    LoadOlder,
    /// Shows a method's billing address, or with none hides it.
    Address(Option<String>),
    /// Opens the dialog of an order; nothing is sent but its preview.
    Order(BillingPurpose),
    /// Pays the open order through this method.
    Source(String),
    /// The order's button, which says the amount: sends it.
    Confirm,
    Ask(BillingQuestion),
    /// The question's button.
    ConfirmAsked,
    MakeDefault(String),
    /// Closes the dialog, unless it waits for an answer.
    Close,
    /// Opens Discord's page: the one a payment goes on at, else Billing.
    OpenPage,
    /// Another page shows: the address and the dialogs go.
    Leave,
    /// Settings closed: everything read goes.
    Forget,
    /// The window held back a change: it's locked, or shown to others.
    Held,
}

impl BillingInput {
    /// Whether it changes something on Discord.
    pub fn changes(&self) -> bool {
        matches!(
            self,
            Self::Confirm | Self::ConfirmAsked | Self::MakeDefault(_)
        )
    }
}

impl Billing {
    pub fn subscription(&self, id: &str) -> Option<&Subscription> {
        self.overview
            .value
            .as_ref()?
            .subscriptions
            .iter()
            .find(|found| found.id == id)
    }

    pub fn method(&self, id: &str) -> Option<&BillingMethod> {
        self.overview
            .value
            .as_ref()?
            .methods
            .iter()
            .find(|found| found.source.id == id)
    }

    /// Whether the open order's button may be pressed: its price is there,
    /// through a method Discord can charge, and nothing is under way.
    pub fn ready(&self) -> bool {
        self.order.as_ref().is_some_and(|order| {
            matches!(order.stage, OrderStage::Review | OrderStage::Refused(_))
                && !order.quote.loading
                && order.quote.value.is_some()
                && order
                    .source
                    .as_deref()
                    .and_then(|source| self.method(source))
                    .is_some_and(|method| !method.source.invalid)
        })
    }

    /// Whether an order waits for Discord's answer.
    fn sending(&self) -> bool {
        self.order
            .as_ref()
            .is_some_and(|order| order.stage == OrderStage::Sending)
    }

    /// No answer can come any more.
    pub(super) fn stopped(&mut self) {
        self.overview.stopped();
        self.payments.stopped();
        if let Some((_, address)) = &mut self.address {
            address.stopped();
        }
        if std::mem::take(&mut self.busy) {
            self.error = Some(OFFLINE.into());
        }
        let Some(order) = &mut self.order else {
            return;
        };
        order.quote.stopped();
        if order.stage == OrderStage::Sending {
            order.stage = OrderStage::Unanswered { looked: false };
            self.unanswered = Some((order.purpose.clone(), order.load_id.clone()));
        }
    }
}

fn ask(ask: BillingAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Billing(
        ask,
    )))]
}

impl Application {
    /// Why nothing about payments can change now, if it can't.
    fn billing_held(&self) -> Option<&'static str> {
        if self.state.preview {
            Some(PREVIEW)
        } else if !self.state.discord_online {
            Some(OFFLINE)
        } else if self.state.voice.sharing.is_some() {
            Some(SHOWN)
        } else {
            None
        }
    }

    /// [`Action::Billing`].
    pub(super) fn billing_input(&mut self, input: BillingInput) -> Vec<Effect> {
        if input.changes()
            && let Some(why) = self.billing_held()
        {
            self.state.billing.error = Some(why.into());
            return vec![];
        }
        if matches!(input, BillingInput::Address(Some(_))) && self.state.voice.sharing.is_some() {
            self.state.billing.error = Some(SHOWN.into());
            return vec![];
        }
        let preview = self.state.preview;
        let billing = &mut self.state.billing;
        match input {
            BillingInput::Load => {
                if preview {
                    billing.overview.value.get_or_insert_with(preview_overview);
                    return vec![];
                }
                if !billing.overview.start() {
                    return vec![];
                }
                ask(BillingAsk::Overview)
            }
            BillingInput::LoadPayments => {
                if preview {
                    billing.payments.value.get_or_insert_with(Vec::new);
                    return vec![];
                }
                if !billing.payments.start() {
                    return vec![];
                }
                ask(BillingAsk::Payments { before: None })
            }
            BillingInput::LoadOlder => {
                let last = billing
                    .payments
                    .value
                    .as_ref()
                    .and_then(|payments| payments.last())
                    .map(|payment| payment.id.clone());
                if preview || last.is_none() || !billing.older || !billing.payments.start() {
                    return vec![];
                }
                ask(BillingAsk::Payments { before: last })
            }
            BillingInput::Address(method) => {
                billing.address = None;
                let Some(method) = method.filter(|_| !preview) else {
                    return vec![];
                };
                let mut address = Loaded::default();
                address.start();
                billing.address = Some((method.clone(), address));
                ask(BillingAsk::Address(method))
            }
            BillingInput::Order(purpose) => self.open_order(purpose),
            BillingInput::Source(source) => {
                if billing
                    .method(&source)
                    .is_none_or(|found| found.source.invalid)
                {
                    return vec![];
                }
                let Some(order) = billing.order.as_mut().filter(|order| {
                    matches!(order.stage, OrderStage::Review | OrderStage::Refused(_))
                }) else {
                    return vec![];
                };
                order.source = Some(source);
                order.stage = OrderStage::Review;
                order.repriced = false;
                self.quote_order()
            }
            BillingInput::Confirm => self.confirm_order(),
            BillingInput::Ask(question) => {
                if !billing.busy && !billing.sending() {
                    billing.asking = Some(question);
                    billing.error = None;
                    billing.notice = None;
                }
                vec![]
            }
            BillingInput::ConfirmAsked => {
                let Some(question) = billing.asking.clone().filter(|_| !billing.busy) else {
                    return vec![];
                };
                billing.busy = true;
                billing.error = None;
                ask(match question {
                    BillingQuestion::Cancel(id) => BillingAsk::Cancel(id),
                    BillingQuestion::RemoveMethod(id) => BillingAsk::RemoveMethod(id),
                })
            }
            BillingInput::MakeDefault(method) => {
                if billing.busy || billing.method(&method).is_none() {
                    return vec![];
                }
                billing.busy = true;
                billing.error = None;
                billing.notice = None;
                ask(BillingAsk::MakeDefault(method))
            }
            BillingInput::Close => {
                if !billing.sending() {
                    billing.order = None;
                }
                if !billing.busy {
                    billing.asking = None;
                    billing.error = None;
                }
                vec![]
            }
            BillingInput::OpenPage => {
                let page = match billing.order.as_ref().map(|order| &order.stage) {
                    Some(OrderStage::Elsewhere(page)) => page.clone(),
                    _ => BILLING_PAGE.to_owned(),
                };
                vec![Effect::OpenPage(page)]
            }
            BillingInput::Leave => {
                billing.address = None;
                billing.notice = None;
                self.billing_input(BillingInput::Close)
            }
            BillingInput::Forget => {
                // An order on its way keeps its dialog, for its answer.
                let old = std::mem::take(billing);
                billing.unanswered = old.unanswered.clone();
                if old.sending() {
                    billing.order = old.order;
                    billing.overview.value = old.overview.value;
                }
                vec![]
            }
            BillingInput::Held => {
                billing.error = Some(SHOWN.into());
                vec![]
            }
        }
    }

    fn open_order(&mut self, purpose: BillingPurpose) -> Vec<Effect> {
        let billing = &mut self.state.billing;
        if billing.sending() || billing.busy {
            return vec![];
        }
        let Some(overview) = &billing.overview.value else {
            return vec![];
        };
        let source = overview
            .methods
            .iter()
            .find(|method| !method.source.invalid)
            .map(|method| method.source.id.clone());
        let load_id = billing
            .unanswered
            .as_ref()
            .filter(|(last, _)| *last == purpose)
            .map_or_else(checkout_id, |(_, load_id)| load_id.clone());
        billing.error = None;
        billing.notice = None;
        billing.asking = None;
        billing.order = Some(OrderDialog {
            purpose,
            source,
            quote: Loaded::default(),
            repriced: false,
            stage: OrderStage::Review,
            load_id,
        });
        self.quote_order()
    }

    /// Asks what the open order would cost.
    fn quote_order(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(order) = self.state.billing.order.as_mut() else {
            return vec![];
        };
        let Some(source) = order.source.clone() else {
            return vec![];
        };
        order.quote = Loaded::default();
        if preview {
            order.quote.value = Some(preview_quote());
            return vec![];
        }
        order.quote.start();
        ask(BillingAsk::Quote {
            purpose: order.purpose.clone(),
            source,
            load_id: order.load_id.clone(),
        })
    }

    /// Sends the open order, at the price it shows.
    fn confirm_order(&mut self) -> Vec<Effect> {
        let billing = &mut self.state.billing;
        if !billing.ready() {
            return vec![];
        }
        let Some(order) = billing.order.as_mut() else {
            return vec![];
        };
        let (Some(source), Some(quote)) = (order.source.clone(), order.quote.value.clone()) else {
            return vec![];
        };
        order.stage = OrderStage::Sending;
        order.repriced = false;
        billing.error = None;
        ask(BillingAsk::Pay(Box::new(BillingOrder {
            purpose: order.purpose.clone(),
            source,
            quote,
            load_id: order.load_id.clone(),
        })))
    }

    /// [`Event::Billing`].
    pub(super) fn billing_answered(&mut self, answer: BillingAnswer) -> Vec<Effect> {
        let billing = &mut self.state.billing;
        match answer {
            BillingAnswer::Overview(result) => {
                // Settings closed meanwhile: nothing is kept.
                if billing.overview.loading {
                    billing.overview.finish(result.map(|found| *found));
                }
            }
            BillingAnswer::Payments { before, result } => {
                if !billing.payments.loading {
                    return vec![];
                }
                if let Ok(read) = &result {
                    billing.older = read.len() >= usize::from(PAYMENTS_READ);
                }
                let mut known = match before {
                    Some(_) => billing.payments.value.take().unwrap_or_default(),
                    None => Vec::new(),
                };
                match result {
                    Ok(read) => {
                        known.extend(read);
                        billing.payments.finish(Ok(known));
                    }
                    Err(why) => {
                        if before.is_some() {
                            billing.payments.value = Some(known);
                        }
                        billing.payments.finish(Err(why));
                    }
                }
            }
            BillingAnswer::Address { method, result } => {
                if let Some((asked, address)) = &mut billing.address
                    && *asked == method
                {
                    address.finish(result);
                }
            }
            BillingAnswer::Quote {
                source,
                load_id,
                result,
            } => {
                if let Some(order) = &mut billing.order
                    && order.load_id == load_id
                    && order.source.as_deref() == Some(source.as_str())
                    && order.quote.loading
                {
                    order.quote.finish(result);
                }
            }
            BillingAnswer::Paid { load_id, went } => return self.order_went(&load_id, went),
            BillingAnswer::Canceled { subscription, went } => {
                billing.busy = false;
                let error = match went {
                    BillingWent::Done => {
                        billing.asking = None;
                        billing.notice = Some(BillingNotice::Canceled);
                        return self.billing_input(BillingInput::Load);
                    }
                    BillingWent::Elsewhere { url } => {
                        return vec![Effect::OpenPage(
                            url.unwrap_or_else(|| BILLING_PAGE.to_owned()),
                        )];
                    }
                    BillingWent::Refused(why) | BillingWent::Unsent(why) => why,
                    BillingWent::NotSeen(_) => {
                        "Discord didn't answer, and the subscription isn't canceled.".to_owned()
                    }
                    BillingWent::Unsure(_) | BillingWent::Repriced(_) => {
                        "Discord didn't answer. Check the subscription before trying again."
                            .to_owned()
                    }
                };
                // Its question may have closed with Settings.
                if billing.asking == Some(BillingQuestion::Cancel(subscription)) {
                    billing.error = Some(error);
                } else {
                    self.state.notice = Some(error);
                }
            }
            BillingAnswer::DefaultMade(result) => {
                billing.busy = false;
                match result {
                    Ok(()) => {
                        billing.notice = Some(BillingNotice::DefaultMade);
                        return self.billing_input(BillingInput::Load);
                    }
                    Err(why) => billing.error = Some(why),
                }
            }
            BillingAnswer::MethodRemoved { method, result } => {
                billing.busy = false;
                match result {
                    Ok(()) => {
                        billing.asking = None;
                        billing.notice = Some(BillingNotice::MethodRemoved);
                        if let Some(overview) = &mut billing.overview.value {
                            overview.methods.retain(|found| found.source.id != method);
                        }
                        return self.billing_input(BillingInput::Load);
                    }
                    Err(why) => billing.error = Some(why),
                }
            }
        }
        vec![]
    }

    /// How the order `load_id` went.
    fn order_went(&mut self, load_id: &str, went: BillingWent) -> Vec<Effect> {
        let billing = &mut self.state.billing;
        let Some(order) = billing
            .order
            .as_mut()
            .filter(|order| order.load_id == load_id && order.stage == OrderStage::Sending)
        else {
            return vec![];
        };
        let mut effects = Vec::new();
        // One before this may still go through while this one wasn't sent.
        if !matches!(went, BillingWent::Repriced(_) | BillingWent::Unsent(_)) {
            billing.unanswered = None;
        }
        match went {
            BillingWent::Done => {
                order.stage = OrderStage::Done;
            }
            BillingWent::Repriced(quote) => {
                order.quote.finish(Ok(quote));
                order.repriced = true;
                order.stage = OrderStage::Review;
                return vec![];
            }
            BillingWent::Elsewhere { url } => {
                let page = url.unwrap_or_else(|| BILLING_PAGE.to_owned());
                order.stage = OrderStage::Elsewhere(page.clone());
                effects.push(Effect::OpenPage(page));
            }
            BillingWent::Unsent(why) => {
                order.stage = OrderStage::Refused(why);
                return self.quote_order();
            }
            BillingWent::Refused(why) => {
                order.stage = OrderStage::Refused(why);
                // A next press is a new order, at the price now.
                order.load_id = checkout_id();
                return self.quote_order();
            }
            BillingWent::NotSeen(_) | BillingWent::Unsure(_) => {
                order.stage = OrderStage::Unanswered {
                    looked: matches!(went, BillingWent::NotSeen(_)),
                };
                billing.unanswered = Some((order.purpose.clone(), load_id.to_owned()));
            }
        }
        effects.extend(self.billing_input(BillingInput::Load));
        if self.state.billing.payments.value.is_some() {
            effects.extend(self.billing_input(BillingInput::LoadPayments));
        }
        effects
    }
}

/// The preview's plans, one card and no subscription.
fn preview_overview() -> BillingOverview {
    use backcord_discord::{billing, shop};
    let plan = |sku: &str, yearly: bool, amount: u64| billing::Plan {
        id: format!("preview-{sku}-{yearly}"),
        sku: sku.to_owned(),
        yearly,
        price: shop::Tier {
            money: Some(shop::Price {
                amount,
                currency: "eur".into(),
                exponent: 2,
            }),
            ..shop::Tier::default()
        },
    };
    BillingOverview {
        subscriptions: Vec::new(),
        methods: vec![BillingMethod {
            source: shop::PaymentSource {
                id: "preview-card".into(),
                kind: 1,
                brand: Some("visa".into()),
                last_4: Some("4242".into()),
                email: None,
                invalid: false,
                default: true,
            },
            expires: Some((12, 2030)),
        }],
        plans: vec![
            plan(billing::NITRO_BASIC, false, 299),
            plan(billing::NITRO_BASIC, true, 2999),
            plan(billing::NITRO, false, 999),
            plan(billing::NITRO, true, 9999),
        ],
    }
}

/// The preview's price of any order.
fn preview_quote() -> BillingQuote {
    let invoice = crate::chat::BillingInvoice {
        subtotal: 999,
        tax: 180,
        total: 999,
        currency: "eur".into(),
        exponent: 2,
        tax_inclusive: true,
        from: None,
        until: None,
    };
    BillingQuote {
        now: Some(invoice.clone()),
        renewal: invoice,
        renews: crate::clock::now_ms() + 30 * 86_400_000,
    }
}
