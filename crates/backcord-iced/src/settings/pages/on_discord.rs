//! The pages of Discord's settings that only its own site and apps can
//! change: Family Center, whose links between a parent and a teen have no
//! documented route, and Nitro, Subscriptions and Billing, where Discord
//! takes payments. Each says what's there and opens it in the browser;
//! Nitro shows the account's plan as Discord gives it. Nothing here is
//! bought or changed.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::{AccountEvent, account_message};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::{Kind, action},
    form,
    pictures::Icon,
};

/// Discord's own pages of these settings.
const FAMILY_CENTER: &str = "https://discord.com/settings/family-center";
const NITRO: &str = "https://discord.com/settings/premium";
const SUBSCRIPTIONS: &str = "https://discord.com/settings/subscriptions";
const BILLING: &str = "https://discord.com/settings/billing";

impl<'a> Page<'a> {
    pub(in crate::settings) fn family_center_page(self) -> Element<'a, Message> {
        self.on_discord(
            tr("Family Center"),
            tr(
                "Family Center links a parent's account with their teen's. Discord sets it up and shows its activity only on its own site and apps.",
            ),
            None,
            FAMILY_CENTER,
        )
    }

    pub(in crate::settings) fn nitro_page(self) -> Element<'a, Message> {
        self.on_discord(
            tr("Nitro"),
            tr("Your plan, as Discord has it. Subscribing or changing plan is done on Discord."),
            Some(self.nitro_card()),
            NITRO,
        )
    }

    pub(in crate::settings) fn subscriptions_page(self) -> Element<'a, Message> {
        self.on_discord(
            tr("Subscriptions"),
            tr(
                "What you subscribe to, when it renews and how to cancel it are on Discord. Your Boosts are in Server Boost.",
            ),
            None,
            SUBSCRIPTIONS,
        )
    }

    pub(in crate::settings) fn billing_page(self) -> Element<'a, Message> {
        self.on_discord(
            tr("Billing"),
            tr(
                "Your payment methods and purchases are on Discord. BACKCORD never sees your card and doesn't keep payment details.",
            ),
            None,
            BILLING,
        )
    }

    /// A page with `words` on what's there, `shown` if the account says
    /// something of it, and the button that opens it on Discord.
    fn on_discord(
        self,
        title: &'static str,
        words: &'static str,
        shown: Option<Element<'a, Message>>,
        address: &'static str,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::title(theme, title)];
        if let Some(note) = self.needs_discord() {
            parts.push(note);
            return form::page(parts);
        }
        parts.push(form::note(theme, words));
        parts.extend(shown);
        parts.push(form::buttons([action(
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
        .into()]));
        form::page(parts)
    }
}
