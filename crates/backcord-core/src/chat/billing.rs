//! Nitro, Subscriptions and Billing: what the window asks of Discord and
//! what came back. What they hold is read by
//! `backcord_discord::billing`. See docs/discord/billing.md.

pub use backcord_discord::billing::{
    Address as BillingAddress, Invoice as BillingInvoice, Item as SubscriptionItem,
    Kind as SubscriptionKind, Method as BillingMethod, Order as BillingOrder,
    Overview as BillingOverview, Payment, PaymentState, Plan as NitroPlan,
    Purpose as BillingPurpose, Quote as BillingQuote, Status as SubscriptionStatus, Subscription,
    Went as BillingWent,
};
pub use backcord_discord::billing::{NITRO as NITRO_SKU, NITRO_BASIC as NITRO_BASIC_SKU};
pub use backcord_discord::shop::PaymentSource as SavedMethod;

/// What Nitro, Subscriptions and Billing ask of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BillingAsk {
    /// The subscriptions, the saved methods and Nitro's plans.
    Overview,
    /// The latest payments, or those before one.
    Payments {
        before: Option<String>,
    },
    /// A method's billing address.
    Address(String),
    /// What an order would cost, for the checkout `load_id`.
    Quote {
        purpose: BillingPurpose,
        source: String,
        load_id: String,
    },
    /// The order as confirmed, sent once.
    Pay(Box<BillingOrder>),
    /// Cancels a subscription at its period's end.
    Cancel(String),
    MakeDefault(String),
    RemoveMethod(String),
}

/// What Discord answered a [`BillingAsk`] with, by the same names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BillingAnswer {
    Overview(Result<Box<BillingOverview>, String>),
    Payments {
        before: Option<String>,
        result: Result<Vec<Payment>, String>,
    },
    Address {
        method: String,
        result: Result<BillingAddress, String>,
    },
    Quote {
        source: String,
        load_id: String,
        result: Result<BillingQuote, String>,
    },
    Paid {
        load_id: String,
        went: BillingWent,
    },
    Canceled {
        subscription: String,
        went: BillingWent,
    },
    DefaultMade(Result<(), String>),
    MethodRemoved {
        method: String,
        result: Result<(), String>,
    },
}

/// How many payments are read at a time.
pub const PAYMENTS_READ: u8 = 25;
