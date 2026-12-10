# Keyboard Sounds: switch recordings

The switch sounds in this folder are cut from the built-in keyboard sound
packs of Mechvibes, recorded and made by its maintainer, Hai Nguyen.

- Source: https://github.com/hainguyents13/mechvibes, folder `soundpacks/keyboard/`
  (licence: `soundpacks/LICENSE`, listed in the repository's `CREDITS.md`)
- Licence: Creative Commons Attribution 4.0 International (CC BY 4.0),
  https://creativecommons.org/licenses/by/4.0/
- Credit, as the licence asks: **Keyboard sounds from Mechvibes (https://mechvibes.com)**

| File | Mechvibes pack |
|---|---|
| blue.opus | cherrymx-blue-abs |
| brown.opus | cherrymx-brown-abs |
| red.opus | cherrymx-red-abs |
| black.opus | cherrymx-black-abs |
| topre.opus | topre-purple-hybrid-pbt |
| crystal-purple.opus | eg-crystal-purple |
| oreo.opus | eg-oreo |

Changes made: from each pack's `sound.ogg`, the press and release of five
letters (A, F, J, L, E), Space, Enter and Backspace, as its `config.json`
times them, were cut, faded in and out over 3 ms, mixed to mono, resampled
to 48 kHz, peak-normalised per pack, placed a quarter second apart (20 ms in)
and encoded as Ogg Opus at 64 kbit/s.
