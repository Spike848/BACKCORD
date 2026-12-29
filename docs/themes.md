# Themes

Settings → Themes shows the window in one of the themes BACKCORD comes with,
or one of the person's own. Each is a full set of the colours of `Theme` in
`backcord_core::theme` (`crates/backcord-core/src/theme.rs`), plus whether it's
dark, which sets the colours worked out from the others. The core holds the built-in ones as `BUILT_IN` and reads custom
themes and hex colours; `crates/backcord-iced/src/themes.rs` makes the chosen
one the kit's `Theme` (`crates/backcord-iced-kit/src/theme.rs`), which every
widget paints with; see [the client's theme](client/window.md#theme). The
choice is kept in `layout.json` as `theme`, the theme's id, and applied
before the window's first frame, and again to a window made anew. Discord
Phoenix (id `discord`, kept from when it was called Discord) has the greys,
blurple, green, red and link blue measured from Discord's native Phoenix
client, and draws its text in a face of its own (see
[Discord Phoenix's icons and text](#discord-phoenixs-icons-and-text)). With none
kept (a fresh install), an id BACKCORD doesn't know, or a deleted theme's, the
window shows BACKDOOR. Vencord and Testcord are no longer built in: a
layout that kept either shows BACKDOOR, as if it had chosen it
(`theme::current_id`), and a custom theme copied from one keeps their colours
for any it doesn't name, its base now `backdoor`. The window-control command
`theme ID` chooses and keeps one as Themes does.

## Built-in themes

| Theme | Id | Accent | Rings (`live`), meter's loud part (`loud`) | Neon |
| --- | --- | --- | --- | --- |
| BACKDOOR | `backdoor` | red | fire red `#ff3b00`, orange `#ff8a1f` | 75 |
| Discord Phoenix | `discord` | blurple | green `#45a366` | default (50) |
| Discord Light | `discord-light` | blurple | green `#1b7a41` | default (50) |
| Discord Ash | `discord-ash` | blurple | green `#4fb872` | default (50) |
| Discord Onyx | `discord-onyx` | blurple | green `#45a366` | default (50) |
| Inferno Red | `inferno-red` | red | ember red `#ff3d1f`, ember orange `#ff8a1f` | 65 |
| Cyberpunk Purple | `cyberpunk-purple` | violet | magenta `#ff2d91`, green `#31d18b` | 75 |
| Premium Gold | `premium-gold` | satin gold | gold `#f2c14e`, amber `#e8902a` | 30 |
| Frost Blue | `frost-blue` | ice blue | icy cyan `#4fd8ff`, pale ice `#9ee8ff` | 45 |
| Terminal | `terminal` | light grey `#eeeeee` (dark text) | green `#00ff00`, orange `#ff8700` | 0 |
| Black Glass | `black-glass` | DarkMatter blue `#25ace8` | soft neon white `#e6e6e6`, the same | 85 |

Terminal follows endcord's default theme (its xterm-256 colours) and is the
one built-in theme with square corners and avatars (`Look` 0) and the
system's monospace face (`UiFace::Mono`, Consolas on Windows).

Discord Light, Ash and Onyx are Discord's other looks in BACKCORD's own
values: white cards on pale greys with dark text, a softer mid grey, and
black lists for OLED screens. They share Discord Phoenix's face and its
picture on the DMs.

**Contrast.** In every built-in theme the text, secondary and muted text,
links, mentions, red text and code read at 4.5:1 or more (WCAG AA) on every
ground they're written on, which
`every_built_in_themes_text_reads_on_its_grounds` holds them to; so the
presets' muted text is a little lighter than in their file. What a theme's
colours alone don't give is worked out by the kit (`theme::legible`,
`theme::faces`), a custom theme's too: a strong button whose words wouldn't
read on it is deepened until they do, and a placeholder and the member
list's headings are lifted. Words on a ground that's the accent or the danger
colour as it is (a lit chip, NEW, the unread bar, the red unsaved bar) take
the theme's own ink where it reads there at 3:1, as bold words need (white on
Discord's red stays white), else black or white (`theme::ink_on`,
`Theme::accent_ink`): of the built-in themes, black on Windows XP's and Black
Glass's accents.

**Match Windows' light or dark** (`crates/backcord-iced/src/system_theme.rs`,
off unless turned on, on Windows only, `theme_system` in `layout.json`)
shows a light theme while Windows' apps are light and a dark one while
they're dark: the light and the dark theme last left for the other
(`theme_light`, `theme_dark`), Discord Light and Discord Phoenix before
there's one. It turns only when Windows does (`theme_system_dark`, as last
seen), so another card chosen meanwhile stays until then. Windows is asked
as the switch is turned on, as the window comes to the front and as Windows
says one of its settings changed (`WM_SETTINGCHANGE`), never on a timer.
Auto Theme Switcher, which goes by the clock, goes before it.

It has seasonal looks too (`seasons.rs`), each off until turned on in its
settings: Winter (snow, Snowfall's own; once, with both on), Spring (petals),
Summer (fireflies), Autumn (leaves), Halloween (embers) and New Year (golden
glitter), all quads drawn by code and moved as Snowfall's flakes, so a frame of
theirs updates nothing else and none is asked for while moving pictures are
still. Each has a first and a last day (`DD/MM`, the usual ones while the field
is empty; a season may go past the year's end) and may have a theme. Where two
meet, the shorter one shows. A season's theme turns as the day's does; the one
before it comes back as the season ends (the day's or the night's if those are
set, which wait meanwhile), and one chosen by hand meanwhile stays. They're
kept in `seasons` in `layout.json`, by the season's key. The date is looked at
each ten minutes, only while a season is on, and wakes the window only once
the day has changed.

Both turn the theme softly (`App::turn_theme_softly`, the kit's
`widgets/veil.rs`): a veil of the new theme's chat colour comes down over the
window (160 ms), the theme turns behind it, which draws the window again once
as ever, and the veil lifts (240 ms). It turns at once with Reduce motion on,
while the window can't be seen and while App Lock is shut; a theme chosen by
hand shows at once, and one chosen under the veil stays.

### A server's own wallpaper

**Wallpaper here** in a server's menu
(`crates/backcord-iced/src/server_wallpapers.rs`) gives it a picture, a GIF or
a video of its own, in the background's place while that server is open. The
file is copied into the data folder as `server-wallpaper-ID.EXT`, and
`server_wallpapers` in `layout.json` has its name by server id; both stay on
this computer, out of Settings Backup's file. The picture is made off the
window's thread while the one before still shows, then takes its place under the
veil (`backdrop::go_here`, `App::veil_next`), the one its theme turns under if
that's still coming down. One picture is held at a time. It shows its middle,
with the background's own blur and opacity; Themes' Background goes on setting
the usual one, and says so. In the DMs, the Favorites and Safe Mode the usual
one shows, as with a file that can't be read, and a color theme covers it. Themes
lists them under **Server themes**, whose Reset takes them off too.

### A server's own theme

**Theme here** in a server's menu (`crates/backcord-iced/src/server_themes.rs`)
gives it any of the themes, or **Same as everywhere**. Entering the server the
window turns to it under the same veil, after the channel shows; leaving it,
in the DMs and in the Favorites the usual one is back. Servers gone through
while the veil is down change nothing: its end looks where one is. Left before
it's down, it lifts from there (`App::lift_needless_veil`). None has
one until it's given. They're kept in `layout.json` as `server_themes`, the
server's id and the theme's, and go into Settings Backup.

It never writes over the theme chosen (`Themes::here` beside
`Themes::chosen`): a theme chosen in the meantime, by hand, by the hour or
with Windows, is the usual one, and shows once the server is left; Themes and
a notice say so. Only the colours and the icons are the server's
(`Themes::usual_of`): the background, an era theme's wallpaper, the glow, the
shapes, the face, the emoji and Terminal's layout stay the chosen theme's. A
color theme is hidden meanwhile, and Black Glass's see-through grounds are
solid under another theme. Living Accent, Wallpaper Colours and Nitro Client
Themes tint it as they do any theme. Living Accent's colour is moved toward
the theme's text until it's told from every ground it's drawn on (3:1), and
turns into the next song's over 0.6 s (`look_plugins::turn_to`), at once with
Reduce motion on or where nobody sees it.

Themes lists the servers under **Server themes**, each with Remove, and its
Reset takes them all off; deleting a theme takes it from the servers that had
it. Safe Mode shows none.

All but Discord Light are dark, in this order on Themes, BACKDOOR first, each card with its
name and a line about it (`BuiltIn::description`, translated). The card
has room for four lines of it at its narrowest, enough for every
built-in one in English and Italian; a longer one is cut at the card's
bottom, never past its border. `live` is
the colour of the rings and tiles of those speaking and their neon glow,
and, through `style::good`, of the connected call, the online dot and
other marks of success: where `live` is a red or a pink (Inferno Red,
Cyberpunk Purple), those are Discord's green, so online never looks like Do
Not Disturb. BACKDOOR has no green: they are its rings' own orange there,
less saturated and under a color theme too, and so are the few greens
other themes always draw the same (`style::green`). `loud` is
the voice meter's loud part. Inferno Red, Cyberpunk Purple, Premium Gold
and Frost Blue are BACKCORD Spark's presets:
their colours and settings are those of
`testing/fixtures/backcord_spark_4_themes.json`, which a test checks the
constants against, but for `live` and `loud`, which the file gives in
another theme's hue (Inferno Red `#ff0000` and green `#23a55a`, Premium
Gold red `#e23b32` and green `#36a66b`, Frost Blue red `#ff4057` and green
`#35c98a`): BACKCORD draws them in the theme's own, as the table has them,
so the rings match the theme. The destructive red (`danger`: hanging up,
deleting, the LIVE tag) stays red in every theme. Each built-in theme
carries a `Look` for the rest of Themes, set as its card is chosen:
`neonIntensity` is the neon rings' intensity. Every built-in theme has
Corner roundness and Roundness of avatars and icons at 100, BACKCORD's
default, where the file's `cornerRadius` and `avatarIconRadius` are 0:
the round look was asked for over the presets' square one. Their opaque
menus with no blur, no background and no DMs icon are what choosing a
built-in card puts back anyway; their `density`, `balanced`, has no
BACKCORD setting. Discord Phoenix leaves every slider at BACKCORD's
default.

BACKDOOR's links are blue (`#4d8eff`) and its mentions red (`#ff4d4d`),
and it has a look of its own for the settings never set
(`theme::Defaults`, in `layout.rs`'s `Prefs::defaults`): the neon rings
at 75, Neon icons and text on at 5 in their own colours, and a background
picture built into the program (`packaging/themes/backdoor-background.png`)
at opacity 10 with no blur, with a very soft red glow that flickers on its
eyes (`eye_glow.rs`; still with Reduce motion). Flaming buttons, Avatar neon and snowfall stay
off. None of it is written in `layout.json`: a fresh install shows it, as
does anyone whose theme is BACKDOOR for each setting they never set, and it
goes with the theme (`Prefs::take_theme`, `backdrop::follow_theme`). What a
person set stays: Neon icons and text turned off is kept as `neon_icons`
false, and a background removed as `backdrop_off`, so neither comes back
until BACKDOOR's card is chosen or that section's Reset pressed. The picture
takes a chosen picture's path: decoded once, off the UI thread, held while
it's the one shown and let go of with the theme. A picture of the person's
own goes in its place (at BACKDOOR's opacity unless they set one), and it
gives way to a color theme, Animated Background, Nitro Client Themes and
Window Material while one of them is on. A copy of BACKDOOR made in Colours or the theme
editor keeps the look as the person's own, the picture written to the data
folder as if chosen; custom themes made before are left as they are.

Each of the four also has its own logo (`packaging/themes/<id>.png`, 256 px
with transparency), shown while it's the theme: as the DMs' face at the top
of the rail, beside BACKCORD's name in the sign-in and as the picture of
Messages' sample (`rail::app_logo`). Discord Phoenix has a picture of its
own on the DMs' face only, and BACKDOOR and custom themes BACKCORD's logo;
a DMs icon the person chose wins over any of them.

## Custom themes

In the theme editor a left click on a colour's swatch opens a palette
under it: a saturation and brightness square over a hue strip, and the
colour's code, as the profile editor's colours have it. The pad keeps the
colour's alpha; typing a code moves the pad there, and Enter or a click
outside closes it.


New theme opens an editor on a copy of the theme shown; START FROM swaps it
for a copy of any other. Its name, Save, Cancel and (for a saved theme)
Delete theme come first. **Dark** says whether the theme is dark: switching
it also moves the colours that differ between dark and light (the text in
red, code in messages) to the other's, unless they were
changed. The editor then lists the colours grouped by the part of the
window they paint (main colour, text, server list, channel list, chat,
messages, code in messages, side panels, menus and popups, fields and
buttons, calls and status, deleting and warnings, window;
`settings/theme_parts.rs`), each with a plain label, a line saying where it
shows, a swatch and its hex, which takes `#rgb`, `#rrggbb` or
`#rrggbbaa` and marks anything else. Under each text's colour the editor
says the least contrast it has with the grounds it's written on (the open
and pointed rows too, for text and secondary text), and where that's under
4.5:1 names the ground and offers Make it readable, which moves the colour
towards white, or black in a light theme, only as far as it needs
(`settings/theme_reads.rs`). `avatar` is kept in files but not
listed, as nothing draws with it. Each change shows at once in the window,
and a small preview of just the part it paints shows over its row (see
below). Save keeps the theme and chooses it; Cancel, leaving
Themes or closing settings shows the theme from before. A theme that turns
by itself meanwhile (the hour, Windows' mode, a song's colour) shows once
the editor closes (`look_plugins::to_show`). A saved theme's
card has a pencil that opens it again to rename, change or delete it;
deleting the chosen one shows BACKDOOR. Closing the window to the
[tray](tray.md) closes Settings, so it drops the unsaved edit too.

`layout.json` keeps them in `custom_themes`, in the order Themes shows
them after the built-in ones:

```json
{
  "id": "custom:1",
  "name": "Plum",
  "base": "backdoor",
  "dark": true,
  "colours": { "rail": "#111215", "chat": "#2a1a3a", "row-hover": "#1a1b20" }
}
```

`base` is the built-in theme the first copy came from (a copy of a custom
theme takes its base). BACKCORD writes every colour, but a colour that's missing,
such as one added in a later version, or that isn't a colour, takes the
base's value, and a name BACKCORD doesn't know is ignored, so themes survive new
colours. The colours added after the first themes (`mention`, `danger-text`,
`mention-highlight`, `reply-highlight`, `search-highlight`, `dim`,
`scrollbar`, `scrollbar-hover`, `idle`, `dnd`, and `code-keyword`,
`code-string`, `code-comment`, `code-literal`, `code-meta`, `code-added`,
`code-removed`) are filled, when a theme doesn't name them, with what the
window drew before they could be set (`palette::added`): mentions in the
theme's link colour, the gold of a message that mentions you, the
blurple of the one being replied to, the yellow of a search match, the
dialogs' black shade, the status dots' yellow and red, and GitHub's dark
or light code colours as the theme is dark or light; so an old theme looks
as it did. Ids are `custom:` and a number, and no built-in id has a colon, so
they can't collide; on reading, BACKCORD gives a fresh one to any custom theme
whose id isn't of that form or repeats another's. The editor's fields exist
only while it's open; otherwise a custom theme costs its parsed colours and a
card.

A custom theme whose base this version doesn't have takes BACKDOOR's colours
for any it doesn't name.

Discord role colours stay as servers set them on a dark theme. On a light one
each is deepened, only as far as it needs, to read at 4.5:1 on the chat
(`access::role`, `theme::legible`), and so are the colours that are the same
in every theme: gold stars and crowns, a boost's pink, highlighted words
(`style::seen`).

## Themes and Performance

Settings has two pages for how the window looks. **Themes** groups its
settings in sections, each a card with a short title, a line on what it's
for and, but for Theme, a **Reset** that puts that section's settings back
as they first were (lit only while something differs); the rarer ones sit
folded under **More options**, open until Settings closes
(`Settings::more`). While a slider is dragged or a colour changed, a small
**preview** (`settings/theme_preview.rs`) shows over that row: only the
part of the window that value changes, drawn with plain boxes from the
theme shown (or as the editor has it) and the page's values, such as the
channel list for its background, a menu over the chat for Menu opacity,
the call's tiles for the neon rings or the island for its sliders. It
stays about 1.5 s after the last change, then goes; nothing is drawn while
nothing changes. It takes no pointer, so the slider under it can still be
dragged. It decodes nothing: the background and the DMs' face are the
pictures the window already holds. Tab and Shift+Tab go from one of the page's fields to the next (a slider's
value, a colour's code), which is how its sliders are set without a pointer.
The sections:

- **Theme**: the theme cards (BACKDOOR, the other built-in ones and the
  person's own), Import, Export, New theme, From a picture, Share theme
  and Paste a theme, and the theme editor.
- **Default Discord themes**: the cards of Discord Phoenix, Light, Ash and
  Onyx (`theme::DISCORDS`).
- **Color themes**: the blends under the whole window, over the theme
  chosen (see [Color themes](#color-themes)). Reset takes the blend off.
- **Colours** lists the window's parts by the same labels and lines as the
  editor (main colour, chat background, channel list background, server
  list background, text, muted text; side panels and Settings, cards,
  fields, the row under the pointer, links, messages that mention you,
  online, danger and lines between parts under More options), each with its
  palette: a change shows at once and is
  kept, a built-in theme copied first as the person's own. Reset chooses
  the built-in theme the copy came from; the copy stays.
- **Shapes and rounding**: **Corner roundness** (0 square, 100 as BACKCORD
  draws it, 200 rounder; the renderers scale every rounded corner, pictures'
  too) and **Roundness of avatars and icons** for what's round (0 square,
  100 round: avatars, status dots, pills, switches, server icons; Discord's
  avatar decorations are pictures and keep their shape). The preview's
  boxes go through the same renderers, so it rounds as the window does.
  Over them **SPACING AND CORNERS** (`settings/shape_presets.rs`) sets the
  corners and Accessibility's two spacings, between groups of messages and in
  the lists, in one click: Compact (60, Tight, Tight), Normal (as they first
  are) or Airy (150, Roomy, Roomy). Any other mix is Custom; the last one made
  by hand is kept as a preset takes its place (`shape_own`) and Custom brings
  it back.
- **Transparency and blur**: **Menu opacity** sets how see-through Settings,
  the soundboard, the call's menus, right-click menus and profile cards are,
  and **Menu blur** and **Profile card blur** how blurred what's behind them
  shows (frosted glass: as one opens, the window under it is taken once, with
  a frame it draws and with nothing waiting for it, and blurred; it shows when they're not fully opaque, with or without a custom
  background). The preview draws its menu or card that see-through, over a
  milky haze as thick as the blur.
- **Background**: the **custom background**, a picture behind the whole
  window, chosen with Choose image, placed by dragging its own preview, with
  a blur (0 off, made again when let go of; the preview hazes as far
  as the slider is ahead of it meanwhile) and an opacity slider: it's drawn
  under the window, and the grounds of the rail, the lists, the panels, the
  chat and the stage let it through as the opacity says, while text, menus
  and controls stay solid (a pointed or chosen row is a see-through wash);
  dialogs, cards and popups over the window are drawn in the solid theme.
  The picture is copied to the data folder as `backdrop.<ext>`. While the
  GPU draws, a still is held packed (`pictures/packing.rs`), some third of its
  pixels, and unpacked when the window uploads it. A GIF, an
  animated WebP or a video (mp4, m4v, mov, webm, mkv, up to 256 MiB) plays
  **forth and back**, slowing softly at each end (`moving.rs`, core's
  `boomerang.rs`): its first 12 s are decoded once off the UI thread, at up
  to 1280×720 (640×360 with a blur) and some 30 pictures a second, and
  kept packed, the first 2 MiB in memory and the rest in a temporary file
  that goes with it (`spill.rs`); a thread makes the one due. A video's sound isn't
  played. Its first picture shows until it's ready, which is what glass and
  panels blur, and isn't held once it plays. It holds still with Reduce motion, in Game Mode and
  while Animate holds other pictures. An exported theme or a backup carries
  one of up to 64 MiB; a larger one stays as it is when a backup is restored. Reset puts
  the sliders and the part shown back, to BACKDOOR's own while it's the
  theme; the person's picture stays, and BACKDOOR's comes back if it was
  removed. Under More
  options, **Direct messages icon** replaces the picture at the top left,
  over the DMs, with any picture, GIF or video (which plays the same way), cut square
  at its middle and fitted to the tile (`home-icon.<ext>` in the data folder); its own Reset puts the
  theme's back.
- **Glow and motion**: **Phoenix animations** (described below; the preview
  can't show timings, so its line says what it does), **Animate menus and
  pages** (below it), **Animation speed** (below that) and the neon rings'
  intensity, which the preview's speaking ring and tile glow with, then
  **Speaking lights in profile colours** (described below), then **Flaming
  buttons**, **Neon icons and text** and **Avatar neon** (described
  below). Reset puts the theme's own neon back, Phoenix animations on,
  Animate menus and pages on, Animation speed Normal, Speaking lights in profile colours off, Flaming buttons off, Neon icons
  and text as the theme has it (on in BACKDOOR, else off, in their own
  colours), and Avatar neon off, from the
  avatar, at its default, and both neon colours back to the accent.
- **Window**: on Windows, **Window corner roundness** (the preview's own
  frame takes it), a radius of 0 to 16 px. While BACKCORD draws its own
  title bar the window's corners are cut to it by a window region
  (`src/window_corners.rs`), made again as the window changes size, state
  or monitor scale, and square while it's maximized or full screen:
  Windows 11 leaves a window without its frame square, takes no radius of
  its own, and can have its rounding turned off for the whole desktop.
  The region's edge isn't smoothed. With Windows' title bar, Windows 11
  rounds the window by the nearest it draws: square, 4 px or 8 px. And
  the **Dynamic Island**'s switch, with its style, sliders and colours
  under More options while it's on; the island's
  corners and border read in px. Reset puts the window's corners and the
  island's look back; whether it shows stays. Glow speed moves only on the
  island itself, and says so.

Choosing a built-in theme's card puts the rest of Themes back as it first
was, or as the theme's own look sets it (see [Built-in themes](#built-in-themes)),
so the theme looks as it was made: the neon rings, both roundness
sliders, the custom background and its sliders, the DMs icon, Menus and
dialogs, and the Dynamic Island's style, sliders and colours (whether the
island shows stays). The account card's avatar, its speaking ring and its
dot stay round whatever Roundness of avatars and icons says, so they don't
cut across its decoration.
Camera and stream tiles and videos in messages cut their corners as the
corner roundness says, and so does the account card's nameplate, inside
the card's edge. **Performance** holds the title bar and the profile
switches.

**Phoenix animations** (on unless turned off, in every theme, kept as
`phoenix_animations` in `layout.json`) moves the window as Discord's
Phoenix client does. Off,
every popup opens and closes over 100 ms, growing from 80% of its size as
the dim under it fades in and closing the same way back, the server rail's tiles and rows are where
they go at once and a wheel's notch scrolls over 180 ms. On:

- Dialogs, cards, popovers and profiles open over 190 ms from 94% of their
  size, the dim with them, and close over 135 ms.
- Settings, a server's and a channel's open over 140 ms from 94%, the dim
  in by 100 ms, and close over 110 ms, the dim gone by 90 ms.
- The server rail moves on springs: its tiles under the pointer and a
  press, a server or folder carried, folders opening, badges; see
  [Rail and sidebar](client/navigation.md).
- A wheel's notch scrolls over 150 ms.
- The soundboard's panel grows from 88% of its size over 130 ms as it
  opens above its button, as Phoenix's soundboard and activities do; the
  call's device and share menus still show at once.
- A switch's knob slides to its other end over 150 ms, its ground fading
  with it, and the ground of a row of choices slides to the one picked;
  held down, the knob stretches. A checkbox fills as its tick grows, and
  the line under a chosen tab grows from its middle, in the same time;
  100 ms without Phoenix animations.
- The chosen tab's ground in the picker, the friends' header and the search
  fades to the next one's as tiles do.
- Dialogs' and forms' buttons fade to their lit face as tiles do; a press
  shows at once.
- Create a Server's steps slide: the next step comes in from the right
  over 190 ms, the one before (Back) from the left, cut to the dialog.

All of them ease out, and one turned back halfway goes on from where it is.
They go by the frames' own clock (`motion::frame_time` in the kit), which
steps evenly at any refresh rate and doesn't leap after a long frame.
Without Phoenix animations tooltips and hovers show at
once; a channel switch always does. What opens and what's new also comes in, only with Phoenix
animations (`widgets/come.rs` in the kit), its fade each quad's, word's and
picture's own (`renderer::faded`):

- Cards and dialogs fade in as they grow. A profile's card comes in on a
  soft spring over 280 ms, and its parts after it, 28 ms apart: the banner,
  the avatar with a small pop and its decoration, the name, then the
  badges, buttons, bio and the rest, each rising 8 px. What Discord hasn't
  said yet comes in as it arrives, and what's there stays. Beside a DM the
  card's ground fades from the last person's.
- A picture, GIF, video's poster or sticker in a message fades in over its
  blurred placeholder in 180 ms, settling from 102% of its size, the first
  time it's seen; at once in a list scrolled fast. Its room is kept from the
  start.
- The picker grows out of its button, its GIFs, stickers and custom emoji
  fade in as each loads, and a tile grows a little under the pointer.
- A new message at the end rises 12 px as it fades in (more than five at
  once just show), a new reaction pops and its count rolls to a new one.
- The typing line and the panel beside the chat come in as they open, and
  the image viewer opens out of where the picture was pressed.

What closes goes the way it came (`widgets/ghost.rs` in the kit), popups
without Phoenix animations too. It's gone from
the window at once, so a click or a key already reaches what's under it; only
its last drawing is played back for a moment, a video or frosted glass in it
left out:

- A dialog, card or popover shrinks to the size it opened from as it and
  its dim fade: over 135 ms, or 100 ms without Phoenix animations. Menus,
  submenus and dropdown lists take 90 ms, unless Animate menus and pages is
  off. The picker, the inbox and the account's popover
  move only with Phoenix animations, over 100 to 110 ms.
  Settings closes as said above; a tooltip goes at once.
- The typing line sinks 6 px as it fades, over 110 ms, and the panel beside
  the chat slides 24 px to its right over 150 ms.
- A picture viewed large shrinks back onto its place in the message over
  180 ms. Stepped to another, or opened from elsewhere, it fades.
- Going to another DM, what the profile beside it said fades out under the
  next one's over 140 ms, and so do a card's placeholders under what comes.

**Animate menus and pages** (on unless turned off; `menu_motion` in
`layout.json`) opens right-click menus, their submenus
and dropdown lists from 92% of their size over 120 ms, a menu out of the
pointer whichever side of it it opens, and closes them the same way back over
90 ms; pops tooltips out of what they're for
over the same time, with Phoenix animations on; and raises another
page of Settings, a server's or a channel's, 10 px into its place over
130 ms, fading in with Phoenix animations on (`motion::pop`, `motion::enter`). They take
clicks from their first frame, where they will be. Reduce motion goes before it.

**Animation speed** (Calm, Normal or Quick; Normal unless chosen, kept by
its place as `motion_speed` in `layout.json`) makes every move that goes from
one place to another half as long again, or 0.65 of its time:
popups, menus, pages, folds, rows and tiles on their way, what fades in and
goes, the rail's springs and a theme's veil. Normal is the times said
here, exactly. They go through `motion::lasts`, which `Kind::timing` uses
too; an animation added takes its time through it as well. The wheel and
scrolling, a double click, waits, GIFs, videos and what repeats (neon, the
flames, a spinner) keep their own. Reduce motion goes before it.

### Speaking lights in profile colours

**Speaking lights in profile colours** (off unless turned on, in every
theme, kept as `avatar_glow` in `layout.json`) colours the usual green
speaking lights in each person's own: the ring round a speaking person's
avatar in a voice channel's list in the sidebar, the ring round a
speaking person's call tile, and the ring round this account's own avatar
on its card at the sidebar's foot while its microphone carries voice,
with their neon glows. Only while they
speak, exactly where the green shows otherwise; nothing while they're
quiet. The colours (`call::lights`): their Nitro profile theme's two, the
ring running from the top one down to the second and its glow in both,
the top's lifted a little and the second's lowered (`style::glows`);
else one colour, their profile's own, else the colour most of their
avatar is (as their tile's plain ground); else, before any of those is
known, green. Each is lit as neon, its hue kept, saturated to at least 75%
unless it's a grey and between 55% and 70% light (`dominant_colour::neon`),
so a dark colour still glows and the ring shows on a tile of the same
colour. They come from what BACKCORD keeps (the profiles fetched, each
avatar's colour worked out once). The glow is as strong as Neon ring
intensity says.

Iced draws a border in one colour, so a ring in two (`tile::Ring`) is
drawn as its straight sides filled with the gradient and its rounded top
and foot in bands about 3 px high, each cut to its height and in the
colour there; the glow goes on plain boxes under the tile or avatar, one
per colour, as the GPU renderer draws no shadow under a gradient. A tile
holds its ring and glow boxes whether its person speaks or not, so its
shape stays as they start and stop.

### Flaming buttons

**Flaming buttons** (off unless turned on, in every theme, kept as
`flaming_buttons` in `layout.json`) sets the buttons at the bottom left
in pixel-art fire: the call dock's row (camera, Go Live, the received
quality limit, the soundboard, Save Clip and Save Screenshot) and the
account's microphone and headphones (each with its caret, burning as one)
and Settings, with Reconnect while offline. Beside noise suppression's
toggle in a Discord call's dock, Backy, BACKCORD's mascot, burns (below).

Each button turns dark and looks cracked and worn by time: two or three
thin branching cracks from its edge inwards with embers glowing red in
them, a shadow beside each, chips out of its rim, a worn edge, a few faint
stains and a red reflection inside the rim, in 2 px cells, kept off the
middle where its icon is. Each button has its own, from a key of its own
(its label, or its place in the dock), the same wherever it is and every
frame; they're drawn once into a picture the button keeps. Its icon is
light.

Round it burns a "Doom fire", as the 1993 game's: a grid of heat a cell
per 2 px round the button, the fire born on its rim (hotter along
stretches that drift, so tongues rise there, and not on its chips), each
cell taking the heat of the one under it, or a neighbour of that as the
wind takes it, less a random cooling, so it rises up from the top, licks
up along the sides and stays a rim at the foot. Its heat is drawn in the
reference's ramp (embers half see-through as a glow, then dark red, red,
orange, gold and yellow) as one picture scaled up without smoothing, so
its pixels stay big and crisp, and sparks break off the top and drift
up. Each button burns from its own seed. At rest the flames reach about
10 px; under the pointer they burn hotter and half as tall again, with
more sparks. The states keep their meaning: a button whose device is off
(muted, deafened) or that stops a stream burns crimson on a red ground
with its icon red, as today's red wash; one that's on (the camera, a
received quality limit) burns golden on an amber ground with its icon
white. A button that can't be pressed burns at half strength.

The fire is `widgets::flames` in the kit, a wrapper round the button
(`controls::dock_button` and `dock_stop_button` take it as their last
argument; `account.rs` wraps its own). It steps 60 times a second, as
many steps as the time since its last frame holds, and is drawn with every
frame of the screen as far between its last two steps as the frame's time
is, its sparks too, so it burns as evenly at 60, 144 or 240 Hz: no message
and no rebuild of the view, and only while it shows.
iced has no way to redraw one widget alone: each redraw draws the
window's whole widget tree (the view itself isn't built again), and the
software renderer then repaints only the areas that changed. Its heat's
picture, a pixel a cell, is made anew once for each frame shown (at most
four to a step), or as it changed its tone or strength; while it holds
still, the one made is drawn again, so the GPU uploads nothing. It holds its
last frame, and asks for none, while Messages' Animate is set to never,
the window is minimized or can't be seen, or it isn't in front in Game Mode or with Animate
set to only while focused; else it burns on in a loop, even with nobody
using BACKCORD
(`pictures::flames_move`). The dock's row
stands 4 px lower and the account's name 2 px further from its buttons
while it's on, so the fire reaches no text at rest (`flames::REACH`).

Backy, BACKCORD's mascot, is the user's own pixel-art sprite (a little
devil with a trident wrapped in flames, from `aura.png`, eleven 296 px
frames), burning beside noise suppression's toggle, 8 px before it, 57x44
(`call/backy.rs`); the dock's top row grows to his height, and the
call's status and channel beside him are cut short with "…" where they
don't fit. His whole cycle plays: he burns (the first five frames, twice,
110 ms each), then bursts into fire (the other six, 90 ms each, faster
as a burst goes), 1.64 s in all, so he's seen most of the time and the
burst stays lively. The frames were cropped once, offline, to one box
that holds all eleven (the burst is wider than he is), so nothing jumps
or is cut, and shrunk to a third by averaging each 3x3 pixels, into
`crates/backcord-iced/assets/backy.png` (a 627x44 strip, built into the
executable), decoded once with the `image` crate and turned to the
renderer's pixels (`paint::to_native`, so red stays red on either
renderer). He's drawn a pixel to a pixel without smoothing, so his pixels
stay whole at any whole scale. He steps on one clock on the window's
redraws, asking for one only when his frame changes, holds his frame as
the flames do, and takes no pointer.

### Neon icons and text

**Neon icons and text** (on in BACKDOOR and off in every other theme
unless set, kept as `neon_icons` in `layout.json`, with **Neon icon intensity** under it
while it's on, 0 (none) to 100, unless set 5 in BACKDOOR and 60 elsewhere, kept
as `neon_icons_glow`) lights
the bottom left's card and the call's control bar like neon, with a soft
glow that's always on and never moves: in the card, the call's status
("Voice Connected") and its signal's icon beside it, and every icon of
the dock and the account's row (noise suppression, leave, the dock's
buttons, the microphone, the headphones and their menus' arrows,
Settings), inside the flaming buttons or not; in the call's bar, every
button's icon, and the red hang-up (and Stop Watching) buttons in a red
glow round them, and the full screen call button beside it; in the
call's view, its header's buttons (the chat, Stream Proof's eye, the
export, the call's signal, the members and their count beside them), and
the buttons over its tiles and streams (a stream's sound, More Options,
full screen) and the muted and deafened marks on its tiles (red ones
red); in the channel list, the speaker of the voice channel this
account is in, and only that one: another voice channel's speaker, or
any once the call has ended, has none; the invite and chat buttons a
channel's row shows under the pointer, and the muted and deafened marks
beside the people listed under any voice channel (those a server's
moderator set, red). Each glow takes the colour of what
glows: white gives a faint white halo, red a red one, green a green one.

Under the switch, while it's on, **Own colours** (unless set, the
above) or **One colour** (`neon_icons_mono`): every glow, the icons',
the status's and the count's text and the red buttons', then takes one
colour, the icons and text themselves keeping theirs. That colour is
chosen under it, **Neon icon colour**, as Avatar neon's is (below): the
theme's accent (unless set), a swatch or a hex (`neon_icons_colour`).

An icon's glow is its own shape blurred soft (three box blurs, near a
Gaussian's) in its colour, a little stronger with the intensity, on a
picture a few px wider each side than the icon (`icons::halo_pad`: 30%
of its size, 3 to 8 px). It's drawn once per icon, size, colour and
intensity step (ten steps) and kept with the icons
(`Icons::halo`), then drawn under the icon (`Pic::halo`) outside its
layout, so it takes no room, moves nothing and covers nothing but a few
px of the ground round it. The status's glow is faint copies of its
text a px and two round it, in its colour (`Elide::glow`); the red
buttons' is a shadow of their ground's red. Nothing of it asks for a
frame: it's drawn with what it glows round, as still as it is. The
card's views and the call view's header take it from `pictures::lit`,
which sets the look's `neon` and its one colour, if chosen
(`pictures::neon_on`: `Look::neon` and `Look::neon_tint`, with which `Look::glyph`
and `lively` draw the halo), the call's bar, its tiles' buttons and its
full screen button from `pictures::neon_look`, and the channel list's
row sets it for the joined voice channel's speaker alone (and for its
hover buttons, and the listed people's marks); the header's
member count glows as the status does (`Elide::glow`), and the header's
search none. The rest of the window's icons have none.

### Avatar neon

**Avatar neon** (off unless turned on, kept as `avatar_neon` in
`layout.json`) sets a soft neon halo round the round avatar on each of
the call's tiles without a camera, always on and still. While it's on,
its colour is chosen under it, **From the avatar** (unless set) or
**Monochrome** (`avatar_neon_mono`), and its strength with **Avatar
neon intensity**, its own (0, none, to 100, 60 unless set, `avatar_neon_glow`),
apart from Neon icons and text's and the speaking rings'.

From the avatar, the halo's colour goes round the circle as the picture
does at its edge: the circle is split into 48 arcs, each taking the mean
of the picture's opaque pixels in it between 62% and 90% of the way out
(a moving avatar's first frame), an arc without any taking its nearest
neighbour's; they're smoothed with their neighbours and lit up as neon
(more saturated, at full brightness, a dark or grey one near white), and
the halo blends from arc to arc. So an avatar blue on its left and red
on its right glows blue on the left and red on the right. Monochrome, it
glows in one colour alike all round, chosen under it with **Avatar neon
colour**: the theme's accent (the first swatch, unless set), red,
orange, yellow, green, cyan, blue, purple, pink or white, or any colour
typed as its hex in **Hex colour** (`#RRGGBB`, the `#` optional),
kept as `avatar_neon_colour` (0xRRGGBB) once it's a colour; while
it isn't, the field is tinted red and the colour stays as it was. A
swatch that's the colour chosen is ringed.

The halo is brightest at the circle's edge and fades to nothing a sixth
of the avatar's size out (6 to 16 px), none inside the circle, which the
avatar covers. It's drawn once per avatar picture, size, reach,
intensity step (ten steps) and colour, at the screen's own pixels, kept
with the picture and let go with it (`Pictures::halos`, made in
`avatar_neon.rs` and `Ctx::avatar_halo`), turned to the renderer's
pixels as the kit's pictures are (`canvas::handle`); it's drawn under
the avatar outside its layout, so it takes no room and moves nothing,
and asks for no frame. The speaking ring, round the tile's edge, stays
as it is. An avatar without a picture yet (initials) has none.

## Color themes

A color theme is a blend of one to five colours behind the whole window,
over whatever theme is chosen (`backcord_core::theme::blend`,
`crates/backcord-iced/src/colour_theme.rs`,
`crates/backcord-iced/src/settings/colour_themes.rs`). Themes shows the 22
BACKCORD comes with (`blend::READY`: its own names and colours, 11 light and
11 dark) as small gradient tiles, named by their tips, a tick over the
corner of the one shown. The first tile opens
**Customize your theme** down the window's right edge, in Settings' place:
Appearance (a moon for dark, a sun for light), Colors (a saturation and brightness square with
a hue bar, the blend's colours with Remove, a hex code, Add Color),
Controls (**Color Intensity** in percent, **Angle**), **Surprise
Me!** (colours near each other on the wheel) and **Reset** (the blend it
opened with). The whole window shows it as it's made, its moving pictures
playing (`Settings::customizing`); a drag on the square or the hue bar
tells of its newest colour once a drawn frame (`ColourPad`), and the panel
slides out as it closes. While it or a slider that restyles the window is
dragged, every colour is the new one at once (`App::move_theme`), but what
was laid out in the old inks, the messages and the member list, is made
again once, 120 ms after the last move (`settle_theme`): the same for the
theme editor's pads, Saturation and the glass's sliders. **Apply** keeps it;
**Back**, its X, Escape, another page and closing Settings put back what was there.

It's kept in `layout.json` as `colour_theme`:

```json
"colour_theme": { "dark": true, "colours": ["#7a1f0c", "#c2410c"], "intensity": 75, "angle": 145 }
```

It goes into Settings Backup and, under `appearance`, into an exported theme.
Choosing, saving or importing a theme, or choosing a background picture,
takes it off; Themes' colours, Match Windows' light or dark and Auto Theme
Switcher change the theme under it. It's local: Discord's own client theme
isn't read or changed, and nothing is sent.

`App::show_theme` dresses the theme in it (`colour_theme::restyle`): each
colour is mixed into the theme's ground by the intensity, then held where
text reads; a theme that's light under a dark blend, or the other way round,
takes Discord Phoenix's or Discord Light's grounds and inks and keeps its
accent. Text, secondary and muted text, links, mentions, red text and code
are moved (`theme::legible`) till they read at 4.5:1 on the hardest ground,
which `text_reads_on_every_blend_over_every_theme` holds for every blend
over every built-in theme. The blend is one gradient quad under all of the
window, its title bar too; the rail, lists, panels and a call's stage are
see-through tints over it and the chat has no ground of its own. Menus,
dialogs, fields and buttons are opaque (menus as Menu opacity says). No
frame is asked for while it shows. Meanwhile the background picture is let
go of and an era theme's wallpaper, Animated Background, Nitro Client
Themes, Window Material and Black Glass's glass give way; the theme editor
shows the theme it edits without the blend.

## Discord Phoenix's icons and text

Every theme, custom ones too, draws Phoenix's icons and its touches on the
rail and the channel list; Discord Phoenix alone also draws its text in
another face. Both were measured from
screen recordings of Discord's Phoenix client. None of Discord's drawings, pictures
or fonts are copied: the icons are drawn for BACKCORD in Phoenix's manner
(filled shapes on a 24-unit square, round ends, a slash or badge cut out of
the shape under it) and the face is a free one.

- **Icons**, in every theme (`Icon::drawing` in
  `crates/backcord-iced-kit/src/icons.rs`, drawings in `icons/phoenix/`): a slanted `#` for text channels (also with
  their lock and warning badges), a person in front of a broadcast's waves
  for stage channels, two people one behind the other for the member list,
  a monitor with a curved arrow for sharing the screen, a horn with three rays
  for the soundboard, a dot and its signal's waves for the call's connection
  (three, two or one wave by its quality), and a disc with a compass needle
  cut from it for Explore servers. The rest are BACKCORD's own, which are
  already filled in Discord's manner. Choosing a theme lets go of the icons
  drawn in the old one's colours. Themes' **Icon weight** (`icon_weight`,
  `icons::Weight`) draws them thinner or bolder: the shape is drawn several
  times larger, its edges moved by the same step all round, and brought to
  the size it shows at on the screen, so it's as sharp as the drawing at every
  scale. An icon whose lines would go stays as it is, as do others' logos,
  Backy, the title bar's buttons and the 8-bit icons.
- **The rail**, in every theme: Add a server and Explore servers light on
  the accent, their plus and needle cut through to it, as Phoenix's do.
- **The channel list**, in every theme: the voice channel this account is
  in has its speaker in `live` (green in Discord Phoenix, the theme's own
  hue in the others).
- **Text**, Discord Phoenix alone: Figtree (SIL Open Font License, `crates/backcord-iced-kit/fonts/`)
  in place of DM Sans. Discord's gg sans is proprietary; Figtree is as narrow
  as it at the window's sizes (a line of 15 px Figtree is as wide as one of
  Phoenix's 16 px gg sans, DM Sans about 5% wider) with the same x-height and
  cap height, so the window's sizes, weights and line heights stay as they
  are, already matched to Phoenix's: its 16 px message text has 11 px capitals
  and an 8 px x-height, as the window's message text in Figtree does within a
  pixel, and messages stand 26 px apart in both. The window's text asks for the family `BACKCORD Sans`
  (`fonts::UI`), which `fonts::choose_face` gives to DM Sans's or Figtree's
  faces; DM Sans stays the fallback for what Figtree lacks.
- **Emoji** are Twemoji in every theme, as in Discord (see
  `vendor/twemoji/README.backcord.md`).

With **Phoenix animations** on, in any theme, some icons move as the pointer
comes onto them, as Phoenix's call buttons do: hanging up rocks from side to
side (450 ms), the noise suppression bars flatten and stand again (500 ms),
the soundboard's horn tips back (400 ms) and the screen share swells a little
(300 ms). The renderers copy pictures one to one and can't turn them, so each
icon's move is twelve pictures drawn once from its drawing, turned or scaled
(`Play` in `icons.rs`, `motion::play`). The rail's tiles fade to their lit
ground over 130 ms and back over 100 ms (`Kind::Hover`), where they light at
once without Phoenix animations. Phoenix's activities shapes and its
soundboard rays move each part on its own; BACKCORD moves the whole icon.

## From a picture

**From a picture** opens its ways in under the buttons: a file, a picture
copied, or the background (when it's a picture of the person's own). The
picture is read off the window's thread, no larger than a background may be
and within `decode_limits::own`, looked at 128 px across
(`theme::from_picture`), and never leaves the PC. Its opaque pixels are told
apart in 24 hues, each pixel counting by how vivid it is; up to five hues
that make at least 4% of it are its colours, the most of it first. The theme
is Discord's dark or light one, as the theme shown is, with every ground as
light as it was and tinted in that hue, the accent and links in it, the
words on the accent black or white, and every text moved till it reads
(`theme_reads::make_readable`). A grey picture has no hue: the grounds stay
grey and the accent is the one of the theme shown, and the editor says so.

It opens in the theme editor, so the window shows it at once: the picture's
colours in START FROM's place, another making the theme again, as Dark does;
colours changed by hand stay, the other texts moved to read with them. **Use it as the background too** (off) puts
the picture behind the window as the theme is saved. Save keeps an ordinary
custom theme; Cancel puts the theme from before back. A picture that comes
after another ask, or after the editor opened or closed, is let go of.

## Share a theme

**Share theme** gives the chosen theme as something to paste in a chat
(`settings/share_theme.rs`):

- **Copy code**: `BACKCORD-THEME:1:` and the theme (its name, the built-in
  one it began as, the colours that differ from it, and Export's sliders:
  neon, roundness, transparency and blur) as JSON, packed
  with zlib and written in base64's address letters. It fits one Discord
  message.
- **Copy picture** and **Save picture**: a PNG with its name, twelve of its
  colours and the code as a QR code, which reads at half its size too.

The background, the icon pictures and the color theme aren't in it; Export's
file has them.
**Paste a theme** takes the code from the text copied, whatever is round it,
or from the picture or file copied; Import takes the picture's file too. The
theme opens in the editor, seen at once: Save keeps it and sets its sliders,
Cancel leaves everything as it was. A code comes from anyone
(`theme::share`): it's read up to 16 KiB and unpacked up to 64 KiB, one cut
or changed is refused, one of a newer version or on a theme not known here
says to update, its name loses its control and hidden characters and what's past
64 letters, and no picture or path in it is ever taken. Its picture is decoded
within `decode_limits::sent`. A theme whose text can't be made out (under 3:1)
where the editor is has those grounds made opaque and its texts moved
(`theme_reads::make_usable`), so Cancel is always seen; others open as they
were made.

## Themes in a folder

**Themes in a folder** (`settings/theme_gallery.rs`) shows the theme files of
a folder at once, each as a small window in its own colours: the `.json`
files right in it, as Export writes them or as Import reads them (400 files
and 200 themes at most, none over 32 MiB; a note says how many were left
out), read off the window's thread. A click tries a theme: the whole window
wears it, and nothing is kept. Another click keeps it among the person's own
and chooses it, with the look and the pictures its file has beside the
colours, read again then. Back to my theme, another change in Themes, leaving
the page or closing Settings puts the window back. Themes whose text can't
be made out are made usable first (`theme_reads::make_usable`). Only the
colours are held, while Settings is open.

## Export and import

Import takes a shared theme's picture as well (see
[Share a theme](#share-a-theme)). Export writes the chosen theme as `layout.json` keeps a custom theme, plus
an `appearance` object with the rest of the look: `neon_glow`, `corners`,
`round`, the background's `backdrop_blur`, `backdrop_opacity`, `backdrop_x`
and `backdrop_y`, `menu_opacity`, `menu_blur`, the color theme as
`colour_theme` (null when none is on), and the background and DM
icon pictures themselves as `{ "type": "png", "data": "<base64>" }` (null
when there's none). A picture over 64 MB, or one that can't be read, is
left out, and the note that says where the theme went says so. Import adds
the theme and, when the file has
`appearance`, sets all of it: the pictures are written to the data folder
as if chosen, and show once they're there; the file is read and its
pictures are written off the window's thread, under names of their own
(`look-*`) until they take the places of the ones before. What's chosen
meanwhile (a theme, a color theme, a background, an icon or another import) is
newer and stays, with its files: the rest of the import is left out. A file up to 160 MiB is read; an older export with only the
colours imports as before.

## Era themes

Y2K, Frutiger Aero, Windows XP and Windows 7 each bring more than colours
(`crates/backcord-iced/src/theme_kits.rs`):

- a wallpaper: a picture built in (`crates/backcord-iced/assets/wallpapers/`,
  credited in its CREDITS.md), else one painted from shapes and gradients
  when it's first shown. A picture of one's own named for the theme in the
  data folder's `wallpapers` (Themes → Background → Wallpapers folder)
  goes over the built-in one. A veil of the theme's chat colour lies over
  it, thicker over a picture than over the painted ones, and the lists are
  glass over that. The muted ink (a message's time, a list's heading), links,
  mentions and the text in red are as much nearer the text's as they need to
  read where the picture is white. A background picture
  chosen in Themes goes in its place. Only the one in use is kept in memory
  once Settings closes; while Settings is open, those tried stay at hand.
  Until a new one is made, off the window's thread, the one before it shows
  on (`theme_kits::Wallpapers`).
- a face of their own (`backcord-iced-kit/fonts/README.md`): Pixelify Sans,
  Open Sans, PT Sans and Selawik.
- emoji of their own, made once of Twemoji's and kept beside the emoji
  packs (`emojiplus_packs::Style`): pastel pixel stickers, glossy, outlined
  with a drop shadow as 2001's icons, and in a halo of glass. A set chosen
  in Emoji Packs goes over the theme's; each is offered there too.
- icons of their own: Y2K the 8-bit pack, as Terminal; XP glossy ones with
  a dark outline and a drop shadow; Aero bubbles; 7 glass.

A copy of one (a colour changed in Colours, New theme, an imported theme
whose `base` it is) keeps all four (`theme_kits::look_of`). So does a copy
of any other built-in theme keep its face, icons, emoji and logo: Discord
Phoenix's Figtree, Terminal's monospace face and 8-bit icons and emoji.
Terminal's layout of plain lines is its own alone.

Built-in wallpapers and painted ones are handed to the renderer in its
own order (`paint::to_native`): on the CPU renderer they were drawn with
red and blue swapped before.

The Windows XP and Windows 7 wallpapers are Microsoft's, carried as a
tribute and credited in `assets/wallpapers/CREDITS.md`; without them the
themes paint their own. Selawik is Microsoft's own open font, under the
OFL.

## Black Glass

Black Glass (`black-glass`, `theme::BLACK_GLASS`) takes the colours of
[DarkMatter](https://github.com/DiscordStyles/DarkMatter), DiscordStyles'
Discord theme under the MIT licence: the server rail on its darker ground
`#0c0e12`, the channel list and side panels on its dark `#101218`, the
chat, cards, menus, tooltips and dialogs on its solid `#161921`; text
`#e0e0e0`, secondary text `#a2a3a6` (its white at 60%), muted `#8a8e94`,
faint `#5c5e64` (its channels' white at 30%); its blue accent `#25ace8`
for links, mentions, focus and buttons, `#1d6586` as they're pointed at.
Its washes are DarkMatter's: white at 7.5% for a pointed item, 5% for a
pointed row, the accent at 25% for a chosen one, solid over `#161921` in
an opaque window. The rings and glow of those speaking (`live`, `loud`)
are a soft neon white `#e6e6e6`, glowing at 85.

On Windows 11, drawn with the GPU, its window is glass over the desktop,
through Window Material's path (`crates/backcord-iced/src/look_extras.rs`):
with the theme chosen as BACKCORD starts, the window is made see-through
with no system backdrop and, as under DarkMatter, the desktop shows
through it strongly dimmed. The whole window is one tinted glass: a single
dark veil (`#030405`), the window's own clear colour, as solid as the
glass opacity (73% unless set), and every ground on it a tint of the same
black: the rail (and the title bar on it), the channel and DM lists, the
side panels (member list, profile) and the conversation's header 26%,
seen 80% solid with the veil; cards (the account's card, the voice panel
among them) and a call's stage 10%, wells 15%; the chat and the
composer's bar none, the veil alone. A call's tiles stay solid, in
someone's avatar or profile colour (else the theme's solid raised grey),
as does video. Tints laid on one another (a card on the list)
stay short of solid. The theme shown as BACKCORD starts is worked out
before the window is made, so it's shown again once the window is open
(`reshow_glass`). Washes, buttons and fields are see-through too: a
pointed message darkened (black at 25%), a pointed item and the chosen
channel lit (white at 5% and 7%), fields and the composer white at 4%,
buttons at 6%. Text stays solid. Settings, a server's or a channel's
settings and a call over the whole window are glass too: while one is
open the window under it is hidden (its state kept) and the screen drawn
in the glass theme. Menus, popups, tooltips and dialogs over the window
stay solid. Cards in the chat and panels (link and video embeds, files,
invites, activities, polls, forwarded messages, code blocks) take the
cards' tint, laid once (`look_extras::glass_card`); pictures and video stay
solid. A profile in the window (the panel beside a DM) is on the cards'
glass, its owner's profile colours left out; its banner's colour, where
it has no picture, at most 35% solid (`look_extras::glass_banner`); its banner
picture, avatar, decoration and frame stay. A profile card that opens over the window keeps them.

Themes, while Black Glass or a copy of it is the theme, has **Glass
opacity** (5–95%, 73% unless set; it sets the veil and scales the tints
alike, `glass_opacity` in `layout.json`) and **Glass blur** (0–100, 0
unless set, `glass_blur`; an older layout's switch reads as 100 on, 0
off). At Glass blur 0 the window asks Windows for no backdrop, the
frame's stretch taken back, and the desktop shows sharp through it.
Above 0 it asks for Acrylic (`DWMSBT_TRANSIENTWINDOW`, the frame
stretched over the window), which blurs what's behind at one fixed
strength: Windows lets no app set the radius. The slider sets how much of
that blur shows through the veil (`look_extras::glass_veil`): at 1 the veil as
the glass opacity says, the blur only just seen; up to 100 the veil
lightened to 25% (never darker than it was), the blurred desktop plain,
frosted and milky. Each is set in place as the slider or the theme
changes, both ways, the window staying see-through (`look_extras::material_task`).
At 73%, text keeps WCAG AA on every ground over a white, grey or black
desktop, sharp or under Acrylic at 100 (`glass_text_reads_over_any_desktop`
prints every ratio; about 7:1 on the chat over white, sharp). Over a
see-through window, menus and profile cards never frost a copy of the
window (it would come out opaque): their own see-through grounds show
what's under them as it is.

As the window is made, BACKCORD logs (`backcord.log`) a line `Black
Glass: making the window` with whether it's see-through, the renderer and
the backdrop, and once it's open `Black Glass: window clear=…, backdrop=…,
blur=…, renderer=…, alpha mode=…` with the blur's level and whether it's Acrylic, the
surface's backend, format and alpha mode (`iced_wgpu::PRESENTS`). The see-through window needs DX12's
DirectComposition swap chain with premultiplied alpha
(`vendor/iced_wgpu/src/window/compositor.rs`); the clear colour is
premultiplied as the shaders' output is. Drawn on the processor
(tiny-skia, whose frames go through GDI without alpha), the window stays
opaque and Themes says Black Glass needs the GPU.

While Window Material is on, its own material and grounds win. A custom
theme copied from Black Glass (its `base`) is glass too, its washes its
own at half their solidity. The window is made see-through only as it's
made, so Black Glass chosen in a window made solid shows its palette
opaque, and Themes says that a restart makes it see-through, with
Restart BACKCORD under the themes. On other systems it's always opaque. A
background picture chosen in Themes, or Animated Background, covers
the desktop: the grounds are then glass over it, as in any theme.
