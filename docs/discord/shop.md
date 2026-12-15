# The Shop

Discord's Shop, where avatar decorations, profile effects, nameplates,
profile frames and bundles of them are bought, with money or Orbs, for
oneself or as a gift. BACKCORD has it where Discord's desktop client
does: a **Shop** row under Friends and Requests at the top of the DM list.

| Layer | File |
| --- | --- |
| Discord's API and its answers | `crates/backcord-discord/src/shop.rs`, `api.rs` (`shop_catalog`, `orbs_balance`, `payment_sources`, `purchase_preview`, `purchase`, `redeem_orbs`, `gift_recipient`), `service.rs` (`shop`, `buy`, `redeem_orbs`) |
| The core's commands and answers | `crates/backcord-core/src/chat/shop.rs` (`ShopAsk`, `ShopAnswer`), `discord_text/shop.rs` |
| The Shop's state | `crates/backcord-core/src/application/shop.rs` (`AppState::shop`, `ShopInput`) |
| The screen, details and checkout | `crates/backcord-iced/src/shop.rs` |
| Tests | `backcord-discord/tests/fake_server/account.rs` (`buys_from_the_shop_once_at_the_price_it_showed`), `application/tests/shop.rs` (its pictures kept while it shows; the catalog read ahead; the moving versions), `backcord-discord/src/cache.rs` (the kept catalog's expiry), `backcord-iced/src/pictures.rs` and `animated.rs` (thrifty players and their reels), `backcord-iced/src/tests/shop.rs` (a card's picture made once and kept through filters; the checkout's words inside it in a narrow window, in English and Italian); the fake Discord's `--- Shop ---` section in `testing/fake_discord.ts` |

## What it reads

Ahead of the Shop, once a session, 20 seconds after Discord connects (not
in the preview, nor once the Shop has read it itself): the catalog alone
(`ShopAsk::Precache`), from the disk at once
(`discord-shop-catalog.json`, the answer as it came, used for a week at
most and deleted after), then from Discord unless what's kept is under six
hours old, each kept for the next start. It shows until the Shop's own read
comes (`ShopAnswer::Kept`), so the Shop opens on its cards at once, and
while the Shop isn't shown the first 48 of its pictures, in Discord's order
(its first screens), go to the disk cache through the background prefetch,
behind every picture shown, not into memory. What this account owns, its
Orbs and its payment methods are never read ahead.

As the Shop opens (again only after five minutes, or with its Refresh):

- `GET /collectibles-categories/v2?include_bundles=true&variants_return_style=1`:
  the categories in Discord's order, each with its products. A product's
  `type` says its kind (0 decoration, 1 effect, 2 nameplate, 3 frame,
  1000 bundle; 2000, a group of variants, is shown by its first). Its
  `prices` are keyed by premium type, `"0"` without Nitro, each with
  `country_prices.prices` (`amount` in the currency's smallest unit with its
  `exponent`) and `payment_source_prices` for prices a payment method has of
  its own; the currency `discord_orb` is the Orbs price.
- `GET /users/@me/collectibles-purchases`: what's owned, shown as Owned.
- `GET /users/@me/virtual-currency/balance`: the Orbs, `{balance}`.
- `GET /users/@me/billing/payment-sources`: the saved payment methods, of
  which BACKCORD keeps only the id, the brand, the last four digits or
  PayPal's email, and whether Discord says it's invalid or the default.
  Card numbers never reach BACKCORD, and nothing is stored.

Only the catalog must come; without the rest the Shop shows no Orbs or
methods rather than failing.

## The screen

A search (by name, category or description), filters as Discord's (Shop
All, Avatar Decorations, Profile Effects, Nameplates, Profile Frames,
Bundles, Orbs), and Sort by: Featured (Discord's categories), Price: Low
to High, Price: High to Low. Each product is a card previewed on the
account's own avatar (a decoration) or name (a nameplate), else its
picture, with its price for this account (Nitro's when it has Nitro) and
in Orbs, or Owned. A card opens its details: the larger preview, what a
bundle holds, the price, the Nitro price, the Orbs price and balance, how
long it's sold, and Buy, Claim with Orbs, Buy Gift, or Use Now for one
owned.

### Pictures

As the Shop opens, or its catalog comes, every product's preview picture
is asked for (`ShopProduct::preview_picture`: its first item's still,
else a bundle's own): the open product's first, then the cards in view,
then the rest of the catalog's, so a filter, a search or another order
shows its cards' pictures at once. The core keeps them all while the Shop
or its dialogs show (`AppState::shop_shown`), past its usual trim of
pictures off screen and a profile frame's layer with them, which would
otherwise go and be asked for again, blinking; it lets go of them as the
Shop closes (`let_go_of_shop_pictures`). The window fits each to its room
once, at the screen's pixels, and keeps the copy with the picture; a large
picture's copy, made off the view, is kept for every product while the
Shop shows, those a filter or a search hides too (`keep_stills`). Each
preview has a fixed room on its card, in the details and in the checkout,
the picture's shape kept in it; until the picture comes the Shop's glyph
shows in the same room, so nothing round it moves.

### Moving previews

As in Discord's Shop, a card's preview plays while the pointer is on it,
and the open details' and checkout's play: a decoration's
`/collectibles-shop/{sku}/animated` (an APNG) round the avatar (and the
account's own moving avatar), a nameplate's behind the name, both looped
as Discord loops them; a bundle's own art and its `fg_animated`, else
`fg_video` (a WebM with alpha, which `native/video.c` decodes as a
moving picture; Discord's bundles have only that), else the
background's (`ShopProduct::moving_picture`). A profile effect's
`thumbnailPreviewSrc` is a still (a PNG of one frame): its preview plays
the effect's layers (`ShopProduct::effect`, the item's `effects`: APNGs
of 450 by 880 decoded at half that, `#effect-preview`) over a profile
card's ground, each from its `start` for its `duration` and again after
its `loopDelay` when it loops, as on a profile; one without a looping
layer starts again once played out. Its clock (`shop::EffectClock`)
asks for a tick only when a layer shows or goes, none while pictures
don't play, and stops as the card is left, the details close or the Shop
doesn't show. Frames are stills: Discord serves only their `/static`
layers. Each moving preview shows its still until its first frame, so
nothing blinks out as it starts. Only the moving pictures of what plays
are decoded into memory, and they stay past the trim of pictures off
screen while it plays (`ShopInput::Point`, `Shop::pictures`); a
catalog's would be hundreds of large pictures. As the Shop shows, those
of its first 24 cards in its order (`PRECACHED_MOVING`) go to the disk
cache ahead, through the background prefetch's few workers, behind every
picture shown and each once a session, so a card pointed at plays at
once rather than after a download. They play only while pictures play at all
(`pictures::plays`: not while the window is in the background or
minimized, per Appearance's animation setting), only in view, and each
asks for a redraw only when its next frame is due, none once nothing
plays. The Shop's play thriftily (`Players::thrifty`): at most 30 frames
a second, frames due sooner skipped so each keeps its own pace, and a
pass's frames, under 6 MB, kept as drawn to play every later pass from,
nothing decoded or fitted again; a card's frames stay, up to 16 MB in
all, while the Shop shows, so pointing at it again plays at once, and go
as it closes.

### Narrow windows

The details and the checkout are at most 520 and 480 px wide, less in a
narrow window or at a large zoom, down to 280 px, and scroll when taller
than the window. Their words wrap (a long name, a payment method's email,
a gift's link, Discord's messages), a price line's label ends in "…"
before its amount, which is never cut, and the buttons go onto a second
line rather than past the edge, in Italian as in English.

Use Now puts an owned item on through the same endpoint the profile
editor's wardrobe uses (`DiscordCommand::Wear`); a bundle opens the
profile editor, where each of its items is chosen.

## Buying

Nothing is bought but by the checkout's **Buy** (or **Claim with Orbs**),
pressed by the person, once per press; there's no one-click buying.

1. Buy (or Buy Gift) opens the checkout with a new checkout id, a random
   UUID (`load_id`), and the first payment method Discord can charge.
2. It asks Discord's preview of the purchase,
   `GET /store/skus/{sku}/purchase?payment_source_id&currency&gift&load_id`,
   and shows what it says: the subtotal, the tax (or "Taxes included"),
   and the **Total Due** in the currency charged, with the method and
   Discord's purchase terms. Choosing another method asks again. Buy waits
   for the preview.
3. Buy sends `POST /store/skus/{sku}/purchase` with
   `payment_source_id`, `expected_amount` and `expected_currency` (the
   preview's total: Discord refuses rather than charging another), `gift`
   and `gift_info_options.recipient_id`, the device's `purchase_token` (a
   random UUID kept in the cache file `discord-purchase-token`) and the
   same `load_id`.
4. The request is sent once: not again on a network error, a 5xx or a
   429. Only a captcha Discord asked for (so it didn't process the
   request) sends it again, after the captcha is solved in the browser
   through the usual captcha flow.

What Discord answers:

- Done: "Purchase Complete!", with a gift's `https://discord.gift/<code>`
  and Copy. What's owned and the Orbs are read again.
- A body with `payment_id` (3-D Secure or other bank authentication):
  Discord's page is opened in the browser (the answer's https redirect
  link, else `https://discord.com/settings/billing`), and the checkout
  says to finish there. BACKCORD never confirms it itself nor charges
  again.
- Refused (any other 4xx): Discord's message is shown; nothing was
  charged, so the checkout takes a new `load_id` and asks the price again.
  A purchase token Discord wants verified by email shows Discord's own
  message.
- No answer (network, 5xx): it may have gone through. The checkout says
  so and keeps the same `load_id`, so a Buy pressed again is the same
  purchase, which Discord charges once.

### Orbs

Claim with Orbs shows the Orbs price, the balance and what's left, or Not
enough Orbs, and sends `POST /virtual-currency/skus/{sku}/redeem` with
`{checkout_session_id}`, a random UUID per checkout, once per press, as
for money. Orbs pay only for this account's own items.

### Gifts

Buy Gift lists the friends; choosing one asks
`GET /users/@me/valid-collectibles-gift-recipient?recipient_id&sku_id`,
and Buy waits for Discord's yes. An item already owned can still be given.

### Payment methods

Add Payment Method opens `https://discord.com/settings/billing` in the
browser: BACKCORD adds no methods and takes no card details.

## App purchases

An app's premium button (a button of style 6 with a `sku_id`) opens a
checkout of its own (`app_purchase.rs` in each crate,
`backcord-discord/src/app_store.rs`). It reads the SKU's published listing
(`GET /store/published-listings/skus/{sku}`): its name, summary, app and
price, with the saved payment methods, the default one Discord can charge
chosen. A durable or consumable SKU with a price is bought as the Shop's
products are: Discord's preview through the method chosen gives the
subtotal, the tax and the total (`GET /store/skus/{sku}/purchase`); Buy only
opens a confirmation that says the total, the SKU and its app again, and
its Confirm Purchase sends the one purchase (`POST
/store/skus/{sku}/purchase`, the checkout's `load_id`, the expected total),
once: a second Confirm or a Close while it's sent does nothing, a refusal
asks for a new preview and a new id, and no answer keeps the id so a
retry is charged once at most. A captcha or the bank's 3-D Secure opens
Discord's page, as in the Shop. A subscription (type 5), or a SKU with no
price, isn't bought here: the dialog says so and Open in Discord opens the
SKU's store page. Every word of the dialog wraps inside it, a long name
with no spaces too (`an_app_purchase_and_its_confirmation_stay_inside_the_dialog`);
the fake server's Dicey store and its test are
`buys_an_apps_sku_once_at_the_previewed_total`.

## The preview

The preview's Shop has a few products in euros and Orbs and a Visa; its
checkout shows the total but its Buy says "The preview can't change a
Discord account."

## Tests

All against the fake Discord, never real Discord: no real purchase is
made. The fake Discord adds 22% tax in its preview, refuses a purchase
whose `expected_amount` isn't its total or without a `purchase_token` or
`load_id`, charges a `load_id` once (`charged: false` after), answers one
product's purchase with `payment_id` as 3-D Secure, accepts gifts only for
Bob, and counts what it charged at `/_control/shop-purchases` and the
previews at `/_control/shop-previews`.

## Not done

- Nitro-only items for an account without Nitro are shown but can't be
  bought here.
- The variants of a variants group past the first, and the Shop's
  marketing banners (`hero_banner_asset`, `wide_banner_asset`).
- Verifying the purchase token by email, which Discord's message
  explains.
- Checked against the fake Discord only; real Discord's purchase answers
  (especially for 3-D Secure) are from its documentation, not tried.
