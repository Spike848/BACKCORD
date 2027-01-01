# The Shop

Discord's Shop, where avatar decorations, profile effects, nameplates,
profile frames and bundles of them are bought, with money or Orbs, for
oneself or as a gift. BACKCORD has it where Discord's desktop client
does: a **Shop** row under Friends and Requests at the top of the DM list.

| Layer | File |
| --- | --- |
| Discord's API and its answers | `crates/backcord-discord/src/shop.rs`, `api/shopping.rs` (`shop_catalog`, `orbs_balance`, `payment_sources`, `purchase_preview`, `purchase`, `redeem_orbs`, `gift_recipient`), `service/shopping.rs` (`shop`, `buy`, `redeem_orbs`) |
| The core's commands and answers | `crates/backcord-core/src/chat/shop.rs` (`ShopAsk`, `ShopAnswer`), `discord_text/shop.rs` |
| The Shop's state | `crates/backcord-core/src/application/shop.rs` (`AppState::shop`, `ShopInput`) |
| The screen, details and checkout | `crates/backcord-iced/src/shop.rs` |
| Tests | `backcord-discord/tests/fake_server/account.rs` (`buys_from_the_shop_once_at_the_price_it_showed`), `application/tests/shop.rs` (the pictures in view kept while it shows; the catalog read ahead; the moving versions), `backcord-discord/src/cache/pickers.rs` (the kept catalog's expiry), `backcord-iced/src/pictures.rs` and `animated.rs` (thrifty players and their reels; players resting out of view), `backcord-iced/src/tests/shop.rs` (only the cards in view built, and playing; a card's picture made once and kept through filters; the checkout's words inside it in a narrow window, in English and Italian); the fake Discord's `--- Shop ---` section in `testing/fake_discord.ts`, whose `POST /_control/shop-large?delay=MS` makes it sell 240 products with moving pictures and `GET /_control/shop-pictures` lists the pictures in the order they were asked for |

## What it reads

Ahead of the Shop, once a session (not in the preview, nor once the Shop
has read it itself): the catalog alone (`ShopAsk::Precache`), 5 seconds
after Discord connects from the disk (`discord-shop-catalog.json`, the
answer as it came, used for a week at most and deleted after), then 15
seconds later from Discord unless what's kept is under six hours old, each
kept for the next start. It shows until the Shop's own read comes
(`ShopAnswer::Kept` from the disk, `ShopAnswer::Ahead` from Discord), so the Shop opens on its cards at once; opened
sooner than that, it shows what the disk has while Discord answers. While
the Shop isn't shown the first 48 of its pictures, in Discord's order (its
first screens), go to the disk cache through the background prefetch,
behind every picture shown, not into memory. What this account owns, its
Orbs and its payment methods are never read ahead.

As the Shop opens (again only after five minutes, or with its Refresh). On a
catalog Discord gave this login ahead less than five minutes before, only what
isn't the catalog is asked for (`ShopAsk::Account`), and the whole again once
that catalog is five minutes old; never on the disk's, which may be older, or
another account's:

- `GET /collectibles-categories/v2?include_bundles=true&variants_return_style=1`:
  the categories in Discord's order, each with its products. A product's
  `type` says its kind (0 decoration, 1 effect, 2 nameplate, 3 frame,
  1000 bundle; 2000, a group of variants, is read as each of them). One of
  a group names it (`base_variant_sku_id`, else the group it's inside), its
  own word (`variant_label`) and its colour (`variant_value`, a hex). A
  category's banner is the `static` of its `wide_banner_asset`, else its
  `hero_banner_asset` or `catalog_banner_asset`. A product's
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
methods rather than failing. Asked for without the catalog, it fails only when
none of the rest comes.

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
owned; what's only for Nitro is bought or claimed for oneself only with it.

A group of variants has one card, a swatch for each beside its kind (four
at most, or three and how many more), the one shown ringed: a press on one
shows that one, on the card and in the open details, whose swatches are
larger and all there (`ShopInput::Variant`, `Shop::variants`). Each is still
bought by its own SKU: a swatch buys nothing and never changes an open
checkout. A search finds a variant by its word too.

A category with a banner has its name over it, in white on a shade whatever
the theme, on a dark ground until the picture comes; it's a still, asked for
only within a screen of the view, as the cards' are.

Wishlist, at the top, opens this account's own full profile on its
[wishlist](people.md#the-full-profiles-tabs), whose items, as anyone's, open
their details here. One the catalog lacks says over the cards that it isn't
in the Shop right now, until something else is done there.

### Pictures

The search, filters and order stay above the list, which alone scrolls.
Every card has one height (its name, kind and price a line each, ending in
"…"; its tags lie over its preview), and a row holds as many as fit, so
where each goes is known without building it (`shop::lines`): only the
cards in view and 300 px beyond are built, however many the catalog has.
The lines are kept until the catalog, the search, the filter, the order, a
swatch or the width changes, and a product is found by its SKU through an
index made with the catalog (`Shop::product`): every view and every message
needs them, and going through a large catalog each time was felt.
Another search, filter or order starts from the top.

After each message `shop::follow` tells the core which cards are in view
and which are up to a screen away (`ShopInput::InView`). Only their
preview pictures (`ShopProduct::preview_picture`: a bundle's own art, else
the still of a product's first item that has one) are asked for into memory, those in view first,
then what plays there, then those a screen away (`Shop::pictures`),
and kept past the core's usual trim of pictures off screen. The stills of
the 48 cards after (`PRECACHED_STILLS`) go to the disk cache through the
background prefetch, so what's scrolled to finds them there; not the whole
catalog's, some 270 MB, which left no room for what was looked at. What a
filter or a search finds further on downloads as it shows. Nothing is
fetched ahead while the list moves.

What a scroll leaves more than a screen behind before it came is called off
(`call_off_scrolled_past`), and asked for again as it's scrolled back to:
a catalog scrolled through otherwise went on downloading and decoding every
card flown past for half a minute, ahead of none but taking the line and up
to 200 MB of memory. Closing the Shop calls off the rest.

Of the eight pictures downloading at once (`discord::Turns`), moving ones
and those fetched ahead hold four at most, those ahead two
(`HEAVY_DOWNLOADS`, `AHEAD_DOWNLOADS`): the rest are for stills on screen,
the Shop's or a chat's, which never wait for a megabyte's animation to
end. One fetched ahead that comes into view goes at once if a turn is free
for it. A bundle's art, 1024 by 512, is asked for at 512 by 256
(`?width=512&height=256`, a PNG too), twice what it's decoded at and a
third of the bytes; one kept whole before serves too, and the plain address
does if the CDN refuses. The CDN needs both sides and stretches to them, and
ignores `size`, so effects' and frames' stills, of several shapes, come
whole, as decorations' and nameplates' do, which are small. Only the
download and the file on the disk go by the longer address.
All of them go as the Shop closes (`let_go_of_shop_pictures`). The window
fits each to its room once, at the screen's pixels, and keeps the copy with
the picture (`keep_stills`). Each preview has a fixed room on its card, in
the details and in the checkout, the picture's shape kept in it; until the
picture comes the Shop's glyph shows in the same room, so nothing round it
moves.

A still of a card in view or near that hasn't come after 4 seconds is late
(`shop::late`, `ShopInput::Late`): it's asked for once more, which moves
one still on its way ahead and starts one that was lost again, under the
same waits as every download; and the pictures of what the product gives
(`ShopProduct::stand_ins`) are asked for too, the first that came showing
on the card until its own does. Each is late once at most while the Shop
is open, so no timer runs once all came or were asked for again; the log
says how many were. Only a product with no picture at all, such as Nitro
credit, keeps the glyph.

### Moving previews

Every card in view plays its preview, with no need to point at it (once the
list rests for 120 ms, or the card stayed in view for 600 ms as it moves:
`Shelf::plays`; those playing already go on), and so
do the open details and checkout: a decoration's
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
don't play, and stops as the card leaves the view, the details close or
the Shop doesn't show. Frames are stills: Discord serves only their `/static`
layers. Each moving preview shows its still until its first frame, so
nothing blinks out as it starts. Only the moving pictures of what plays
are decoded into memory, and they stay past the trim of pictures off
screen while it plays (`Shop::pictures`); a
catalog's would be hundreds of large pictures. Those of the 24 cards after
the ones in view, in the Shop's order (`PRECACHED_MOVING`), go to the disk
cache ahead after the stills, none asked for during a call, through the background prefetch's few workers, behind every
picture shown and each once a session, so a card scrolled to plays at
once rather than after a download. They play only while pictures play at all
(`pictures::plays`: not while the window is in the background or
minimized, per Messages' Animate setting), only in view, and each
asks for a redraw only when its next frame is due, none once nothing
plays. The Shop's play thriftily (`Players::thrifty`): every
frame at its own pace, and a
pass's frames, under 6 MB each and 48 MB in all, kept as drawn to play
every later pass from,
nothing decoded or fitted again; a card's player rests for 30 seconds out of
view, up to 32 MB for all, so scrolling back to it goes on at once.

### Narrow windows

The details and the checkout are at most 520 and 480 px wide, less in a
narrow window or at a large zoom, down to 280 px, and scroll when taller
than the window. Their words wrap (a long name, a payment method's email,
a gift's link, Discord's messages), a price line's label ends in "…"
before its amount, which is never cut, and the buttons go onto a second
line rather than past the edge, in Italian as in English.

Use Now puts an owned item on through the same endpoint the profile
editor's wardrobe uses (`DiscordCommand::Wear`); a bundle opens the
profile editor, where each of its items is chosen. An effect or a frame put
on so comes with no event, so this account's own profile is asked for again
for its card.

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
- Not sent (Discord isn't connected), or held back (a 429, a captcha
  closed): this try charged nothing, but it says nothing of one before it,
  so the `load_id` stays.

A checkout closed with no final answer, or while the bank's step waits, is
kept until Discord gives one: opened again it says so and has the same
`load_id`. Only Discord's own refusal of that id makes the next Buy a new
purchase.

### Orbs

Claim with Orbs shows the Orbs price, the balance and what's left, or Not
enough Orbs, and sends `POST /virtual-currency/skus/{sku}/redeem` with
`{checkout_session_id}`, a random UUID per checkout, once per press, as
for money. Orbs pay only for this account's own items. A balance the Quests
page reads, as after a claim, shows here too.

### Gifts

Buy Gift lists the friends; choosing one asks
`GET /users/@me/valid-collectibles-gift-recipient?recipient_id&sku_id`,
and Buy waits for Discord's yes. An item already owned can still be given.
Each friend's gift is a purchase of its own: with one that may have gone
through, choosing another friend starts a new checkout with its own
`load_id`, and choosing the first again takes theirs back.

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
asks for a new preview and a new id, and no final answer keeps the id,
closed and opened again too, so a retry is charged once at most. A captcha
or the bank's 3-D Secure opens Discord's page, as in the Shop. A subscription (type 5), or a SKU with no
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
- The banners' moving versions.
- Verifying the purchase token by email, which Discord's message
  explains.
- Checked against the fake Discord only; real Discord's purchase answers
  (especially for 3-D Secure) are from its documentation, not tried.
