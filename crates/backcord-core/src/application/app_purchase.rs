//! Buying from an app's store through a premium button on an app's
//! message: the SKU's listing (its name, app and price) with the saved
//! payment methods, Discord's preview of the total through the method
//! chosen, then Buy, and a second, explicit confirmation showing that
//! total before the one purchase goes. Nothing is bought without it. A
//! subscription, or a SKU without a price, isn't bought here: the dialog
//! says so and offers Discord's store page. See "App purchases" in
//! docs/discord/shop.md.

use super::shop::{BILLING_PAGE, CheckoutStage, UNANSWERED, checkout_id};
use super::*;
use crate::chat::{
    AppPurchaseAnswer, AppPurchaseAsk, AppSku, PaymentMethod, ShopInvoice, ShopOutcome,
    ShopPurchase,
};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";

/// A purchase from an app's store, from its button's press to its end.
#[derive(Clone, Debug)]
pub struct AppPurchase {
    pub sku: String,
    /// The app whose message's button it was, for its store's page.
    pub app: String,
    /// The SKU and the payment methods.
    pub listing: Loaded<(AppSku, Vec<PaymentMethod>)>,
    pub source: Option<String>,
    /// This checkout's id, which Discord tells a purchase sent twice by.
    pub load_id: String,
    /// A try with this id may have gone through: Discord gave no final
    /// answer for it. The id stays until one comes.
    pub unanswered: bool,
    pub invoice: Loaded<ShopInvoice>,
    pub stage: CheckoutStage,
    /// Buy was pressed: the confirmation, with the total, shows.
    pub confirming: bool,
}

impl AppPurchase {
    /// Discord's own page of the app's store, for what isn't bought here.
    pub fn store_page(&self) -> String {
        format!(
            "https://discord.com/application-directory/{}/store/{}",
            self.app, self.sku
        )
    }

    /// Whether Buy may be pressed: a one-time SKU, a method Discord can
    /// charge, and the total from its preview, with nothing under way.
    pub fn ready(&self) -> bool {
        let Some((sku, methods)) = self.listing.value.as_ref() else {
            return false;
        };
        let charged = self
            .source
            .as_ref()
            .and_then(|source| methods.iter().find(|method| method.id == *source))
            .is_some_and(|method| !method.invalid);
        sku.one_time()
            && charged
            && self.invoice.value.is_some()
            && !self.invoice.loading
            && matches!(
                self.stage,
                CheckoutStage::Review | CheckoutStage::Failed { .. }
            )
    }
}

/// Something done in an app purchase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppPurchaseInput {
    /// A premium button pressed: the app's id and the SKU.
    Open {
        app: String,
        sku: String,
    },
    /// Pay through this saved method.
    Source(String),
    /// Buy: the confirmation shows, nothing is sent yet.
    Buy,
    /// The confirmation's Back.
    Back,
    /// The confirmation's Confirm Purchase: the one thing that sends it.
    Confirm,
    /// Open Discord's page: the store's, the bank's confirmation's, or
    /// billing, to add a payment method.
    OpenPage,
    AddMethod,
    Close,
}

fn ask(ask: AppPurchaseAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(
        DiscordCommand::AppPurchase(ask),
    ))]
}

impl Application {
    /// [`Action::AppPurchase`].
    pub(super) fn app_purchase_input(&mut self, input: AppPurchaseInput) -> Vec<Effect> {
        match input {
            AppPurchaseInput::Open { app, sku } => {
                if self
                    .state
                    .app_purchase
                    .as_ref()
                    .is_some_and(|open| open.stage == CheckoutStage::Sending)
                {
                    return vec![];
                }
                // Another left open is closed, its id kept if it may have
                // gone through.
                self.app_purchase_input(AppPurchaseInput::Close);
                let kept = self.state.app_purchase_unsure.remove(&sku);
                let unanswered = kept.is_some();
                let mut purchase = AppPurchase {
                    sku: sku.clone(),
                    app,
                    listing: Loaded::default(),
                    source: None,
                    load_id: kept.unwrap_or_else(checkout_id),
                    unanswered,
                    invoice: Loaded::default(),
                    stage: if unanswered {
                        CheckoutStage::Failed {
                            why: UNANSWERED.into(),
                            unsure: true,
                        }
                    } else {
                        CheckoutStage::Review
                    },
                    confirming: false,
                };
                if self.state.preview {
                    purchase.listing.value = Some(preview_listing(&sku));
                    purchase.source = Some("preview-card".into());
                    purchase.invoice.value = Some(ShopInvoice {
                        subtotal: 199,
                        tax: 44,
                        total: 243,
                        currency: "eur".into(),
                        tax_inclusive: false,
                    });
                    self.state.app_purchase = Some(purchase);
                    return vec![];
                }
                purchase.listing.start();
                self.state.app_purchase = Some(purchase);
                ask(AppPurchaseAsk::Load { sku })
            }
            AppPurchaseInput::Source(source) => {
                let Some(purchase) = self.state.app_purchase.as_mut() else {
                    return vec![];
                };
                if purchase.confirming || purchase.stage == CheckoutStage::Sending {
                    return vec![];
                }
                purchase.source = Some(source);
                self.preview_app_purchase()
            }
            AppPurchaseInput::Buy => {
                if let Some(purchase) = self
                    .state
                    .app_purchase
                    .as_mut()
                    .filter(|purchase| purchase.ready())
                {
                    purchase.confirming = true;
                }
                vec![]
            }
            AppPurchaseInput::Back => {
                if let Some(purchase) = self.state.app_purchase.as_mut() {
                    purchase.confirming = false;
                }
                vec![]
            }
            AppPurchaseInput::Confirm => self.confirm_app_purchase(),
            AppPurchaseInput::OpenPage => {
                let Some(purchase) = self.state.app_purchase.as_ref() else {
                    return vec![];
                };
                let page = match &purchase.stage {
                    CheckoutStage::Authenticate { url } => {
                        url.clone().unwrap_or_else(|| BILLING_PAGE.to_owned())
                    }
                    _ => purchase.store_page(),
                };
                vec![Effect::OpenPage(page)]
            }
            AppPurchaseInput::AddMethod => vec![Effect::OpenPage(BILLING_PAGE.to_owned())],
            AppPurchaseInput::Close => {
                if self
                    .state
                    .app_purchase
                    .as_ref()
                    .is_some_and(|purchase| purchase.stage != CheckoutStage::Sending)
                    && let Some(purchase) = self.state.app_purchase.take()
                    && purchase.unanswered
                    && !matches!(purchase.stage, CheckoutStage::Done { .. })
                {
                    self.state
                        .app_purchase_unsure
                        .insert(purchase.sku, purchase.load_id);
                }
                vec![]
            }
        }
    }

    /// Asks what the chosen method would be charged.
    fn preview_app_purchase(&mut self) -> Vec<Effect> {
        let Some(purchase) = self.state.app_purchase.as_mut() else {
            return vec![];
        };
        let (Some(source), Some((sku, _))) =
            (purchase.source.clone(), purchase.listing.value.as_ref())
        else {
            return vec![];
        };
        if !sku.one_time() {
            return vec![];
        }
        let currency = sku.price.as_ref().map(|price| price.currency.clone());
        purchase.invoice = Loaded::default();
        purchase.invoice.start();
        ask(AppPurchaseAsk::Preview {
            sku: purchase.sku.clone(),
            source,
            currency,
            load_id: purchase.load_id.clone(),
        })
    }

    /// The confirmation's Confirm Purchase: one purchase, at the total the
    /// person saw twice.
    fn confirm_app_purchase(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(purchase) = self
            .state
            .app_purchase
            .as_mut()
            .filter(|purchase| purchase.confirming && purchase.ready())
        else {
            return vec![];
        };
        purchase.confirming = false;
        if preview {
            purchase.stage = CheckoutStage::Failed {
                why: PREVIEW.into(),
                unsure: false,
            };
            return vec![];
        }
        let (Some(invoice), Some(source)) =
            (purchase.invoice.value.as_ref(), purchase.source.clone())
        else {
            return vec![];
        };
        let bought = ShopPurchase {
            sku: purchase.sku.clone(),
            source,
            amount: invoice.total,
            currency: invoice.currency.clone(),
            gift_to: None,
            load_id: purchase.load_id.clone(),
        };
        purchase.stage = CheckoutStage::Sending;
        ask(AppPurchaseAsk::Buy(Box::new(bought)))
    }

    /// [`Event::AppPurchase`].
    pub(super) fn app_purchase_answered(&mut self, answer: AppPurchaseAnswer) -> Vec<Effect> {
        let Some(purchase) = self.state.app_purchase.as_mut() else {
            return match answer {
                AppPurchaseAnswer::Captcha(page) => vec![Effect::OpenPage(page)],
                _ => vec![],
            };
        };
        match answer {
            AppPurchaseAnswer::Loaded { sku, result } => {
                if sku != purchase.sku {
                    return vec![];
                }
                let result = result.map(|found| *found);
                // The default method Discord can charge, chosen for it.
                if let Ok((_, methods)) = &result {
                    purchase.source = methods
                        .iter()
                        .filter(|method| !method.invalid)
                        .max_by_key(|method| method.default)
                        .map(|method| method.id.clone());
                }
                purchase.listing.finish(result);
                self.preview_app_purchase()
            }
            AppPurchaseAnswer::Previewed {
                load_id,
                source,
                result,
            } => {
                if load_id == purchase.load_id && purchase.source.as_deref() == Some(&source) {
                    purchase.invoice.finish(result);
                }
                vec![]
            }
            AppPurchaseAnswer::Bought { load_id, outcome } => {
                if load_id != purchase.load_id || purchase.stage != CheckoutStage::Sending {
                    return vec![];
                }
                match outcome {
                    ShopOutcome::Done { gift_code } => {
                        purchase.stage = CheckoutStage::Done { gift_code };
                        vec![]
                    }
                    ShopOutcome::Authenticate { url } => {
                        let page = url.clone().unwrap_or_else(|| BILLING_PAGE.to_owned());
                        purchase.stage = CheckoutStage::Authenticate { url };
                        purchase.unanswered = true;
                        vec![Effect::OpenPage(page)]
                    }
                    ShopOutcome::Refused(why) => {
                        purchase.stage = CheckoutStage::Failed { why, unsure: false };
                        // Discord's own answer for this id: a next Buy is a
                        // new purchase, at the price now.
                        purchase.load_id = checkout_id();
                        purchase.unanswered = false;
                        self.preview_app_purchase()
                    }
                    ShopOutcome::Unsent(why) => {
                        // It says nothing of a try before it: the id stays.
                        let unsure = purchase.unanswered;
                        purchase.stage = CheckoutStage::Failed { why, unsure };
                        vec![]
                    }
                    ShopOutcome::Unsure(why) => {
                        // The same id goes with a next try: charged once.
                        purchase.stage = CheckoutStage::Failed { why, unsure: true };
                        purchase.unanswered = true;
                        vec![]
                    }
                }
            }
            AppPurchaseAnswer::Captcha(page) => vec![Effect::OpenPage(page)],
        }
    }
}

/// The preview's store: a pack of dice from Dicey, its price in euros.
fn preview_listing(sku: &str) -> (AppSku, Vec<PaymentMethod>) {
    (
        AppSku {
            id: sku.to_owned(),
            application: "1450000000000000001".into(),
            app_name: "Dicey".into(),
            app_icon: None,
            name: "Dice Pack".into(),
            summary: "Twenty more dice for every roll.".into(),
            kind: crate::chat::AppSkuKind::Durable,
            price: Some(crate::chat::AppSkuPrice {
                amount: 199,
                currency: "eur".into(),
                exponent: 2,
            }),
        },
        vec![PaymentMethod {
            id: "preview-card".into(),
            kind: 1,
            brand: Some("visa".into()),
            last_4: Some("4242".into()),
            email: None,
            invalid: false,
            default: true,
        }],
    )
}
