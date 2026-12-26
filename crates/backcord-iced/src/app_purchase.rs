//! An app's store's purchase dialog, as a premium button opens it: the
//! SKU with its app, the saved payment methods, Discord's total through
//! the one chosen, and Buy, which only opens a confirmation with that total;
//! its Confirm Purchase is the one thing that buys. A subscription, or a
//! SKU without a price, isn't bought here: the dialog says so and opens
//! Discord's store page. Every word wraps inside the dialog. See "App
//! purchases" in docs/discord/shop.md.

use backcord_core::application::{AppPurchase, AppPurchaseInput, CheckoutStage};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{button, column, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind},
    ctx::Ctx,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    shop::{button_row, close_button, dialog_width, method_words, money, paragraph, total_line},
    style::outlined,
    widgets::scroll_view,
};

/// The dialog's width at most.
const WIDTH: f32 = 440.0;

fn input(input: AppPurchaseInput) -> Message {
    Message::AppPurchase(input)
}

/// The dialog, over the dimmed window, while a purchase is open.
pub fn view(ctx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let purchase = ctx.state.app_purchase.as_ref()?;
    let width = dialog_width(WIDTH, ctx.look.window.width);
    Some(crate::dialog::dialog(
        ctx.look.theme,
        body(ctx, purchase),
        width,
        input(AppPurchaseInput::Close),
    ))
}

fn body<'a>(ctx: Ctx<'a>, purchase: &'a AppPurchase) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let sending = purchase.stage == CheckoutStage::Sending;
    let close = (!sending).then(|| input(AppPurchaseInput::Close));
    let mut part = column![
        row![
            text(tr("Checkout"))
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill),
            close_button(ctx, close.clone()),
        ]
        .spacing(8),
    ]
    .spacing(14)
    .padding(20)
    .width(Length::Fill);
    if let Some(error) = &purchase.listing.error {
        part = part
            .push(paragraph(t(error.clone()), 14, theme.danger_text))
            .push(button_row(vec![
                controls::action(
                    theme,
                    tr("Open in Discord"),
                    Kind::Plain,
                    Some(input(AppPurchaseInput::OpenPage)),
                )
                .into(),
            ]));
        return scrolled(part);
    }
    let Some((sku, methods)) = purchase.listing.value.as_ref() else {
        return scrolled(part.push(crate::form::coming(theme, tr("Loading..."))));
    };
    let exponent = sku.price.as_ref().map_or(2, |price| price.exponent);
    // The SKU, its app beside it, wrapping.
    let mut what = column![
        text(sku.name.clone())
            .size(16)
            .font(SEMIBOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph),
        text(t(format!("From {}", sku.app_name)))
            .size(12)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(2)
    .width(Length::Fill);
    if !sku.summary.is_empty() {
        what = what.push(paragraph(sku.summary.clone(), 14, theme.secondary));
    }
    part = part.push(
        row![
            ctx.avatar(sku.app_icon.as_deref(), &sku.app_name, 40.0, 10.0, 1.0),
            what,
        ]
        .spacing(12)
        .align_y(Alignment::Start),
    );
    if !sku.one_time() {
        return scrolled(
            part.push(paragraph(
                tr("BACKCORD buys only one-time purchases from apps. Subscribe on Discord's own store page."),
                14,
                theme.text,
            ))
            .push(button_row(vec![
                controls::action(theme, tr("Close"), Kind::Ghost, close).into(),
                controls::action(
                    theme,
                    tr("Open in Discord"),
                    Kind::Primary,
                    Some(input(AppPurchaseInput::OpenPage)),
                )
                .into(),
            ])),
        );
    }
    if let CheckoutStage::Done { .. } = &purchase.stage {
        return scrolled(
            part.push(paragraph(tr("Purchase Complete!"), 16, theme.text))
                .push(paragraph(
                    tr("The app gives you what you bought; it may take a moment."),
                    14,
                    theme.secondary,
                ))
                .push(button_row(vec![
                    controls::action(theme, tr("Close"), Kind::Primary, close).into(),
                ])),
        );
    }
    let amount = |value: i64, currency: &str| money(value, currency, exponent);
    // The confirmation: the total once more, and Confirm Purchase.
    if purchase.confirming
        && let Some(invoice) = purchase.invoice.value.as_ref()
    {
        let total = format!(
            "{} ({})",
            amount(invoice.total, &invoice.currency),
            invoice.currency.to_uppercase()
        );
        return scrolled(
            part.push(
                text(tr("Confirm your purchase"))
                    .size(16)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .push(paragraph(
                t(format!(
                    "You'll be charged {total} for {} from {}. Discord charges it once, and it can't be refunded.",
                    sku.name, sku.app_name
                )),
                14,
                theme.text,
            ))
            .push(total_line(ctx, tr("Total Due"), total, true))
            .push(button_row(vec![
                controls::action(
                    theme,
                    tr("Back"),
                    Kind::Ghost,
                    Some(input(AppPurchaseInput::Back)),
                )
                .into(),
                controls::action(
                    theme,
                    tr("Confirm Purchase"),
                    Kind::Primary,
                    purchase
                        .ready()
                        .then(|| input(AppPurchaseInput::Confirm)),
                )
                .into(),
            ])),
        );
    }
    // The payment methods.
    part = part.push(
        text(tr("PAYMENT METHOD"))
            .size(12)
            .font(BOLD)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
    );
    let mut list = column![].spacing(6);
    if methods.is_empty() {
        list = list.push(paragraph(
            tr("You have no saved payment method."),
            14,
            theme.muted,
        ));
    }
    for method in methods {
        let chosen = purchase.source.as_deref() == Some(method.id.as_str());
        let mut words = method_words(method);
        if method.invalid {
            words = format!("{words} · {}", tr("Invalid"));
        }
        let (ground, hover, accent) = (theme.sunken, theme.hover, theme.accent);
        let named = words.clone();
        let dot = if chosen { Icon::Check } else { Icon::Square };
        list = list.push(
            button(
                row![
                    ctx.look
                        .glyph(dot, 16, if chosen { theme.accent } else { theme.muted }),
                    paragraph(words, 14, theme.text),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .on_press_maybe(
                (!method.invalid && !sending)
                    .then(|| input(AppPurchaseInput::Source(method.id.clone()))),
            )
            .style(move |_, status| {
                let fill = if controls::lights(status) {
                    hover
                } else {
                    ground
                };
                let face = outlined(
                    fill,
                    if chosen {
                        accent
                    } else {
                        iced::Color::TRANSPARENT
                    },
                    8.0,
                );
                button::Style {
                    background: face.background,
                    border: face.border,
                    ..button::Style::default()
                }
            })
            .by_keys_as(
                named,
                crate::widgets::press::Role::Option { chosen },
                theme.text,
                !method.invalid && !sending,
            ),
        );
    }
    list = list.push(controls::action(
        theme,
        tr("Add Payment Method"),
        Kind::Ghost,
        Some(input(AppPurchaseInput::AddMethod)),
    ));
    part = part.push(list);
    // Discord's total through the method chosen.
    if purchase.source.is_some() {
        if let Some(why) = &purchase.invoice.error {
            part = part.push(paragraph(t(why.clone()), 14, theme.danger_text));
        } else if let Some(invoice) = purchase
            .invoice
            .value
            .as_ref()
            .filter(|_| !purchase.invoice.loading)
        {
            let currency = invoice.currency.as_str();
            part = part
                .push(total_line(
                    ctx,
                    tr("Subtotal"),
                    amount(invoice.subtotal, currency),
                    false,
                ))
                .push(total_line(
                    ctx,
                    if invoice.tax_inclusive {
                        tr("Taxes included")
                    } else {
                        tr("Tax")
                    },
                    amount(invoice.tax, currency),
                    false,
                ))
                .push(total_line(
                    ctx,
                    tr("Total Due"),
                    format!(
                        "{} ({})",
                        amount(invoice.total, currency),
                        currency.to_uppercase()
                    ),
                    true,
                ));
        } else {
            part = part.push(paragraph(tr("Getting the price..."), 14, theme.muted));
        }
    }
    match &purchase.stage {
        CheckoutStage::Sending => {
            part = part.push(paragraph(tr("Waiting for Discord..."), 14, theme.secondary));
        }
        CheckoutStage::Authenticate { .. } => {
            part = part.push(paragraph(
                tr("Your bank needs to confirm this payment. Finish it on Discord's page in your browser; BACKCORD doesn't charge again."),
                14,
                theme.text,
            ))
            .push(controls::action(
                theme,
                tr("Open Discord's Page"),
                Kind::Plain,
                Some(input(AppPurchaseInput::OpenPage)),
            ));
        }
        CheckoutStage::Failed { why, unsure } => {
            part = part.push(paragraph(t(why.clone()), 14, theme.danger_text));
            if *unsure {
                part = part.push(paragraph(
                    tr("Discord didn't answer, so it may have gone through. Check your email or billing history before buying again: a new Buy here is this same purchase, which Discord charges once."),
                    14,
                    theme.secondary,
                ));
            }
        }
        CheckoutStage::Review | CheckoutStage::Done { .. } => {}
    }
    part = part.push(paragraph(
        tr("By clicking 'Buy', you agree to Discord's Paid Services Terms. The app gives what you buy; this purchase is non-refundable."),
        12,
        theme.muted,
    ));
    part = part.push(button_row(vec![
        controls::action(theme, tr("Cancel"), Kind::Ghost, close).into(),
        controls::action(
            theme,
            tr("Buy"),
            Kind::Primary,
            purchase.ready().then(|| input(AppPurchaseInput::Buy)),
        )
        .into(),
    ]));
    scrolled(part)
}

fn scrolled<'a>(part: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    scroll_view(part).height(Length::Shrink).into()
}

/// The app's icon, for the pictures to fetch.
pub fn pictures(ctx: Ctx<'_>) -> Option<String> {
    let (sku, _) = ctx.state.app_purchase.as_ref()?.listing.value.as_ref()?;
    sku.app_icon.clone()
}
