# UI fonts

The window's typeface is DM Sans, an open-source alternative to Discord's
custom gg sans, not an exact reproduction of it. The unmodified variable TTF
files `DMSans[opsz,wght].ttf` and `DMSans-Italic[opsz,wght].ttf` come from
[Google Fonts](https://github.com/google/fonts/tree/5b35b7208dd4100571326fdf37f030b32a524232/ofl/dmsans)
at commit `5b35b7208dd4100571326fdf37f030b32a524232`. They provide upright
and italic faces with variable weights and optical sizes, and
`src/fonts.rs` embeds them in the binary. The original copyright and license
are preserved in [LICENSE-OFL-DMSans.txt](LICENSE-OFL-DMSans.txt), the SIL Open
Font License 1.1. Binary packages include the license and this provenance note
in `licenses/fonts/`.

## Figtree

The Discord Phoenix theme draws the window's text in Figtree, by Erik Kennedy,
instead: nearer gg sans in width at the window's sizes (see
`docs/themes.md`). The unmodified variable TTF files `Figtree[wght].ttf` and
`Figtree-Italic[wght].ttf` come from
[Google Fonts](https://github.com/google/fonts/tree/a60a77e14f28abd4ef243a1b5dfc48df0cec5205/ofl/figtree)
at commit `a60a77e14f28abd4ef243a1b5dfc48df0cec5205` (SHA-256
`26ad3db9b31ff7dde67a91ff515d022d2f495cd506590699cf264f0bfe6fb714` and
`94dec1f18b9275d69e8b4a91b6514bdc18199048347e1c36e1285b11b0b87653`), and
`src/fonts.rs` embeds them in the binary. Their copyright and licence,
"Copyright 2022 The Figtree Project Authors", the SIL Open Font License 1.1,
are preserved in [LICENSE-OFL-Figtree.txt](LICENSE-OFL-Figtree.txt).

## The era themes' faces

Four themes draw the window's text in a face of their own, each an
unmodified file under the SIL Open Font License 1.1, its licence beside it:

- Y2K: Pixelify Sans (`PixelifySans[wght].ttf`), from
  [Google Fonts](https://github.com/google/fonts/tree/main/ofl/pixelifysans),
  [LICENSE-OFL-PixelifySans.txt](LICENSE-OFL-PixelifySans.txt).
- Frutiger Aero: Open Sans (`OpenSans[wdth,wght].ttf`), from
  [Google Fonts](https://github.com/google/fonts/tree/main/ofl/opensans),
  [LICENSE-OFL-OpenSans.txt](LICENSE-OFL-OpenSans.txt).
- Windows XP: PT Sans (`PTSans-Regular.ttf`, `PTSans-Bold.ttf`), from
  [Google Fonts](https://github.com/google/fonts/tree/main/ofl/ptsans),
  [LICENSE-OFL-PTSans.txt](LICENSE-OFL-PTSans.txt), in place of Tahoma.
- Windows 7: Selawik (`Selawik-selawk.ttf`, `-selawksb`, `-selawkb`),
  Microsoft's open stand-in for Segoe UI, from its
  [1.01 release](https://github.com/microsoft/Selawik/releases/tag/1.01),
  [LICENSE-OFL-Selawik.txt](LICENSE-OFL-Selawik.txt).

No proprietary font files are bundled: Discord's gg sans and Windows' fonts aren't
here, and the display name fonts below are Discord's copies of fonts under the SIL
Open Font License.

## Display name fonts

`DisplayName-*` are the fonts Discord's client draws display name styles
in, all eleven. Nine are Sakura (Cherry Bomb One), Jellybean (Chicle),
Modern (MuseoModerno), 8Bit (Pixelify Sans), Tempo (Zilla Slab), Monkey Bars
(Playpen Sans), Mainframe (Orbitron), Headbang (New Rocker) and Journal
(Kalam). Each is a Google Fonts family licensed
under the SIL Open Font License 1.1. The files are Discord's own copies, from
the `@font-face` rules of its web client's stylesheet
(`https://discord.com/assets/<hash>.woff2`), whose name tables carry the
copyright lines in [LICENSE-OFL-DisplayNames.txt](LICENSE-OFL-DisplayNames.txt)
and link the OFL; Discord renamed those whose licence reserves their name
(Chicle, Orbitron, New Rocker) and subset them to Latin. They were converted
from WOFF2 to TrueType here, and Tempo, Monkey Bars, Headbang and Journal
subset further to Basic Latin, Latin-1, Latin Extended-A and common
punctuation, which keeps them to 40 to 100 KB each (Monkey Bars, 180 KB). A
name outside that range falls back to the usual font, as it does in Discord's
client. `src/fonts.rs` embeds them in the binary.

The other two come from their designers' releases, not Discord's copies, and
keep their own family names:

- Medieval is Max Lillo's Néo-castel, `DisplayName-Medieval.otf` (17,064
  bytes). It is the WOFF2 `resources/fonts/Neo-castel/webfont/Neo-castel.woff2`
  of [zine_studio](https://hunterirving.com/git/zine_studio) (SHA-256
  `d4b4484ded262cbccd93eb6aa23e50253ac8695cbb3e4dc116cb92d6a3d84a1d`),
  unwrapped to OpenType with fontTools: a change of format only, its CFF
  outlines, glyphs and name table as they were, which is why it is an `.otf`
  and not a TrueType file. Its licence, the `Licence.txt` beside it there, is
  unchanged in [LICENSE-OIFL-Medieval.txt](LICENSE-OIFL-Medieval.txt): the
  OIFL, Max Lillo's French inclusive-language text of the SIL Open Font
  License 1.1, "Copyright (c) 2023 Max Lillo", whose Reserved Font Name is
  Ébullition, not Néo-castel. The family is "Néo-castel", drawn at 400 as
  Discord's client does. It has no `^` or `~`.
- Vampyre is Sinistre by Jules Durand and Collletttivo,
  `DisplayName-Vampyre.ttf` (67,616 bytes). It is a static cut of
  `fonts/SinistreVF.ttf` from
  [collletttivo/sinistre](https://github.com/collletttivo/sinistre) at commit
  `fbf85f1130670ff2e1b944a17ec13872996b4305`, made with fontTools at weight
  548 (between upstream's Regular, 400, and Bold, 673), where the outlines and
  advances of Discord's Vampyre match it best, and subset to the same Latin
  ranges as above; the upstream static Regular is 191 KB and lighter than
  Discord draws it. Its licence, upstream's `LICENSE.txt`, is unchanged in
  [LICENSE-OFL-Vampyre.txt](LICENSE-OFL-Vampyre.txt): the SIL Open Font
  License 1.1, "Copyright © 2023, Collletttivo". It reserves no font name,
  so the modified cut keeps the family name "Sinistre", at weight 548.

A name styled in a script one of these lacks shows in the usual font. Binary
packages include these licences and notes in `licenses/fonts/`.

`Blank.ttf` is BACKCORD's own, made with fontTools: one empty glyph, 1375 of
1000 units wide, for U+F0000 to U+F0FFF. A field shows a custom emoji's
picture in the room it gives (`src/field_emoji.rs`).
