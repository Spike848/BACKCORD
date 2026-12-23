# Nitro, Subscriptions and Billing

Settings' three pages for what the account pays for
(`backcord-discord/src/billing.rs`, `service/billing.rs`, `api/billing.rs`;
`discord_text/billing.rs` and `application/billing.rs` in the core;
`settings/pages/billing.rs` in the window). The routes and fields are those
of docs.discord.food's Subscription, Billing, Payment and Store pages. None
was tried against real Discord.

## What's read

- `GET /users/@me/billing/subscriptions`, and for each that renews
  `GET .../subscriptions/{id}/preview`, its next invoice.
- `GET /users/@me/billing/payment-sources`: brand, last four digits, expiry,
  default, invalid. An email is left out. The address is asked with
  `GET .../payment-sources/{id}` only by Show Billing Address, and dropped as
  it's hidden or the page is left; Discord may give only part of it.
- `GET /users/@me/billing/payments`, 25 at a time.
- `GET /store/published-listings/skus/{sku}/subscription-plans` of Nitro
  Basic and Nitro: the plans of one month and one year.

All of it stays in memory while Settings is open. Nothing is written to disk,
backups or logs: Developer Tools and the log have `/billing/` requests without
their ids, query or bodies (`devtools.rs`).

## What's changed

- **Subscribe** (`POST .../subscriptions`) and **Change Plan** (`PATCH
  .../subscriptions/{id}`, the Nitro item replaced and the Boosts kept).
- **Resume** (`PATCH` with `status` 1), for one canceled whose period isn't
  over. Nothing is charged until the renewal.
- **Cancel** (`PATCH` with `status` 3). It works until the period's end, whose
  date the question says. `DELETE` exists too, but when it takes effect isn't
  documented, so it isn't used. That a `PATCH` of `status` does both is read
  from the documented field and its values, not stated outright: check it
  first against real Discord.
- **Make Default** and **Remove** a method.

A subscription another store bills (`payment_gateway` of Apple, Google and
others) changes only there. Adding a method, trials, offers, gifts, pausing and
changing a subscription's method are left to Discord's page. There's no card
form: a card's number never passes through BACKCORD.

## Money

1. The dialog asks Discord's preview for what's charged now and at each
   renewal (`renewal` false, then true), taxes included, through the chosen
   method. It names the item, the total and currency, how often it renews,
   the date and the method. Without all of them there's no button.
2. The button says the amount. Enter doesn't press it. Nothing is chosen
   beforehand but the default method.
3. Confirming asks the preview again. Another total or currency sends
   nothing: the new price shows and is confirmed anew.
4. The order goes once, with `expected_invoice_price` and
   `expected_renewal_price`, so Discord refuses another total. It goes a
   second time only after the two-factor dialog, as Discord held the first
   back.
5. A 4xx is a refusal: nothing was charged. A `payment_id` or a captcha opens
   Discord's or the bank's page.
6. No answer, or a 5xx, is never sent again. The subscriptions and the
   payments are read once more after 3 seconds, to learn whether it went.
   If they show nothing, the dialog says so. The same order opened again
   keeps its `load_id`.

Nothing changes in the preview, offline, while the screen is shared, while
Stream Proof is on or while App Lock is locked. Only the page's own button
sends `BillingInput::Confirm`: a test reads the sources and fails if a plug-in,
the command line, MCP, the socket or a macro names it.

`testing/fake_discord.ts` answers these routes ("Billing"), and
`POST /_control/billing?mode=` makes orders fail in each way;
`tests/fake_server/billing.rs` runs them.
