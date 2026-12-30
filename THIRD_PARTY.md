# Third-party credits

BACKCORD itself is released into the public domain (`LICENSE`, the
Unlicense). Some of its features are ports of plug-ins from other projects,
listed here with the notices their sources carry. The interface doesn't
name these projects; this file is where they are credited.

Licences of other parts kept apart: the icons in
`crates/backcord-iced-kit/icons/` (`README.md` and `LICENSE` there), the
fonts in `crates/backcord-iced-kit/fonts/`, the architecture sheet's Cascadia Mono
(version 2407.24, © Microsoft Corporation, https://github.com/microsoft/cascadia-code,
SIL Open Font License 1.1, `docs/architecture/source/LICENSE-OFL-CascadiaMono.txt`;
its HTML and PDF have DM Sans in them too), the keyboard switch sounds in
`crates/backcord-core/assets/keyboard-switches/CREDITS.md`, `crates/backcord-core/src/facefinder.LICENSE`, and the emoji
names' `src/LICENSE-emojibase.txt`. Each patched crate in
`vendor/` keeps its own beside its source, and what BACKCORD changes in it in
its `README.backcord.md`: nnnoiseless, Low latency's noise reduction
(RNNoise in Rust, https://github.com/jneem/nnnoiseless), is under the
BSD-3-Clause licence, `vendor/nnnoiseless/COPYING`.

## Illegalcord plug-ins (Kamidere tools, Stalker, DiscordHardened, LarpCord)

Source: Illegalcord, a client mod built on Equicord and Vencord. Every file
the ports below follow carries this header:

```
Vencord, a Discord client mod
Copyright (c) 2024-2026 Vendicated and contributors
SPDX-License-Identifier: GPL-3.0-or-later
```

The project is licensed under the GNU General Public License, version 3 or
later (its `LICENSE`; `package.json`: `"license": "GPL-3.0-or-later"`,
`"author": "Equicord"`).

| BACKCORD | Ported from (`src/illegalcordplugins/`) | Plug-in authors |
| --- | --- | --- |
| Backy Presence Lab: `crates/backcord-core/src/presence_lab.rs`, `crates/backcord-iced/src/backy/lab.rs` | `presenceLab/` (Kamidere Presence Lab) | clrxxo |
| Backy Scanner: `crates/backcord-core/src/mutual_scanner.rs`, `crates/backcord-iced/src/backy/mutual.rs` | `mutualScanner/` (Kamidere Mutual Scanner) | clrxxo |
| Backy Send Trail: `crates/backcord-core/src/send_trail.rs`, `crates/backcord-iced/src/backy.rs` | `sendTrail/` (Kamidere Send Trail) | clrxxo |
| Backy activity popout and the dashboards' layout: `crates/backcord-iced/src/backy.rs`, `crates/backcord-iced/src/backy/kit.rs` | `_kamidereCompat/` (runtime activity) | |
| Stalking: `crates/backcord-core/src/stalking.rs`, `crates/backcord-iced/src/backy/stalking.rs`, its logs' format in `crates/backcord-discord/src/cache.rs` | `stalker/` (Stalker) | Reycko, irritably |
| Stalking's monitoring warning (`WARNING_TITLE`, `WARNING`), word for word, and its activation line (`API_RISK`) | `legalWarnings/` (MonitoringLegalWarning) | |
| Advanced protection: `crates/backcord-core/src/hardening.rs`, `crates/backcord-discord/src/firewall.rs` (its default blocklist), `crates/backcord-iced/src/hardening.rs` | `DiscordHardened/` | irritably |
| LarpCord: `crates/backcord-discord/src/larp.rs`, `crates/backcord-iced/src/larpcord.rs` | `LarpCord/`, `ghostClient/larpCord.ts` | irritably |

BACKCORD's code for these features is Rust written after what the
plug-ins do; texts kept as the plug-ins give them, such as the monitoring
warning and the setting names and descriptions Stalking takes from
Stalker, are theirs, under the licence above.

Backy's icon (`crates/backcord-iced-kit/icons/backy-capybara*.svg`) is
BACKCORD's own, traced from `icons/source/backy-capybara-original.png`; it
takes nothing from these projects.

## Testcord plug-ins (voice channel tools, chat and Spotify)

Source: Testcord, a client mod built on Equicord and Vencord
(https://git.testcord.dev/testcord-devs/testcord). Every file the ports
below follow carries this header:

```
Vencord, a Discord client mod
Copyright (c) 2022-2026 Vendicated and contributors
SPDX-License-Identifier: GPL-3.0-or-later
```

The project is licensed under the GNU General Public License, version 3 or
later.

| BACKCORD | Ported from | Plug-in authors |
| --- | --- | --- |
| Follow Me: `crates/backcord-core/src/application/voice_automations.rs`, `crates/backcord-iced/src/vc_tools.rs` | `src/testcordplugins/followMe/` (FollowMe), `src/testcordplugins/laisse/` (Leash) | Nightcord; x2b |
| Anchor: `crates/backcord-core/src/application/voice_automations.rs`, `crates/backcord-iced/src/vc_tools.rs` | `src/testcordplugins/accroche/` (Hook, its anchoring only) | Bash, x2b |
| Auto Claim: `crates/backcord-discord/src/service/automate.rs` | `src/testcordplugins/autoClaim/` (AutoClaim) | dot |
| Recent Ban: `crates/backcord-discord/src/service/automate.rs`, `crates/backcord-iced/src/vc_tools.rs` | `src/testcordplugins/recentBan/` (RecentBan) | dot |
| Share Ban Permission: `crates/backcord-discord/src/service/automate.rs`, `crates/backcord-iced/src/vc_tools.rs` | `src/testcordplugins/shareVCBan/` (ShareBanPerm) | dot |
| Share Permissions: `crates/backcord-discord/src/service/automate.rs` | `src/testcordplugins/sharePerms/` (SharePerms) | Nightcord |
| Context Larp: `crates/backcord-iced/src/larpcord.rs` (`joke_rows`) | `src/testcordplugins/contextlarp/` (ContextLarp) | x2b |
| Silent Edit: `crates/backcord-core/src/application/compose.rs` (`begin_silent_edit`) | `src/testcordplugins/silentEdit/` (SilentEdit) | Aurick, soriita (nnenaza), x2b |
| Anti Antilog: `crates/backcord-core/src/discord_text/logger.rs` (`unscrubbed`) | `src/testcordplugins/antiAntilog/` (AntiAntilog) | x2b |

BACKCORD's code for these features is Rust written after what the
plug-ins do.

## Questify

Source: Questify by Etorix, a plug-in of Equicord, a client mod built on
Vencord (https://github.com/Equicord/Equicord,
`src/equicordplugins/questify/`). Its files carry this header:

```
Vencord, a Discord client mod
Copyright (c) 2026 Vendicated and contributors
SPDX-License-Identifier: GPL-3.0-or-later
```

The project is licensed under the GNU General Public License, version 3 or
later.

| BACKCORD | Ported from | Plug-in author |
| --- | --- | --- |
| What Questify adds to the Quests page (status groups, sorting, ignored quests, the count, notifications, auto-enroll): `crates/backcord-core/src/application/questify.rs` | Questify | Etorix |
| Its auto-complete, off by default: `crates/backcord-core/src/application/questify_auto.rs` | Questify | Etorix |
| The Quests button, tile colours, sounds and the settings' dialog: `crates/backcord-iced/src/questify.rs`, `crates/backcord-iced/src/settings/pages/questify.rs` | Questify | Etorix |

BACKCORD's code for it is Rust written after what the plug-in does; the
texts of its settings are Questify's, adapted, under the licence above.

## BadgeFarmer

Source: BadgeFarmer by aboveproof, a plug-in for Equicord and Vencord
(https://github.com/aboveproof/BadgeFarmer), licensed under the GNU General
Public License, version 3 (its `LICENSE`).

| BACKCORD | Ported from | Plug-in author |
| --- | --- | --- |
| The Game Time, Game Variety and Streaming badges, their tiers and progress: `crates/backcord-core/src/badge_farm.rs` | BadgeFarmer | aboveproof |
| What it tells Discord: `crates/backcord-discord/src/badge_farm.rs` | BadgeFarmer | aboveproof |
| Its dialog: `crates/backcord-iced/src/settings/pages/badge_farm.rs` | BadgeFarmer | aboveproof |

BACKCORD's code for it is Rust written after what the plug-in does.

## Other features after client mods' plug-ins

The first lines of these files name the plug-ins they follow. All three
projects are licensed under the GNU General Public License, version 3 or
later.

| Project | BACKCORD |
| --- | --- |
| Testcord (address above) | Composer plug-ins (`compose_plus.rs`), small plug-ins (`tweaks.rs`, `ui_tweaks.rs`), message and server plug-ins (`message/tc.rs`, `message_tools.rs`, `server_plugins.rs`), people (`people_plus.rs`), looks (`look_plugins.rs`), presence (`presence_plugins.rs`), tools and windows (`tool_plugins.rs`), Badge Spoofer (`badge_spoofer.rs`), and the risky automations and tools (`voice_automations.rs`, `automate.rs`, `risky_tools.rs`, `risky_plugins.rs`) |
| Vencord (https://github.com/Vendicated/Vencord) | AutoDNDWhilePlaying (`game_status.rs`), MessageLinkEmbeds (`link_cards.rs`, `message/linked.rs`), fakeNitro (`fake_nitro.rs`), Invisible Chat (`invisible_chat.rs`, in the format of StegCloak, https://github.com/KuroLabs/stegcloak), CustomRPC (`custom_activity.rs`), LastFMRichPresence and ListenBrainzRPC (`music_presence.rs`) |
| Equicord (https://github.com/Equicord/Equicord) | Dearrow (`dearrow.rs`), Wellbeing (`wellbeing.rs`), IgnoreActivities (`own_activity.rs`), MediaStatus, NavidromeRPC, RichPresence and SoundCloudRichPresence (`media_presence.rs`), RPCEditor and RpcMirror (`presence_editor.rs`) |

## DarkMatter

The Black Glass theme (`crates/backcord-core/src/theme.rs`,
`crates/backcord-iced/src/look_extras.rs`) has the colours of DarkMatter
(https://github.com/DiscordStyles/DarkMatter), under the MIT licence:

```
MIT License

Copyright (c) 2021 DiscordStyles

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## AMD FidelityFX Super Resolution 1.0

Upscale's GPU passes, EASU and RCAS (`crates/backcord-iced/src/upscale/fsr.wgsl`),
are ported to WGSL from `ffx_fsr1.h` of AMD FidelityFX Super Resolution
1.0 (https://github.com/GPUOpen-Effects/FidelityFX-FSR), under the MIT
licence:

```
Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## ArtCNN

AI Upscale's network (`crates/backcord-iced/src/upscale/cnn.wgsl`) runs
ArtCNN's C4F16 model (https://github.com/Artoriuz/ArtCNN), and its weights,
`crates/backcord-iced/src/upscale/artcnn_c4f16.bin`, are taken by
`scripts/artcnn-weights` from its `ONNX/ArtCNN_C4F16.onnx`. The model, its
weights and its code are under the MIT licence:

```
MIT License

Copyright (c) 2024 João Chrisóstomo

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## RIFE

AI Smoothness's network (`crates/backcord-iced/src/smooth/rife.wgsl`,
`smooth/rife.rs`) runs RIFE v4.6, Real-Time Intermediate Flow Estimation
(Practical-RIFE, https://github.com/hzwer/Practical-RIFE), whose code and
trained models are under the MIT licence. Its weights,
`crates/backcord-iced/src/smooth/rife_v4_6.bin`, are written by
`scripts/rife-weights` from the `rife-v4.6` model as rife-ncnn-vulkan
(https://github.com/nihui/rife-ncnn-vulkan) ships it, also under the MIT
licence.

```
MIT License

Copyright (c) 2021 hzwer

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

```
The MIT License (MIT)

Copyright (c) 2020 nihui

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Blood

On Windows, still JPEG, PNG and WebP pictures are decoded by the `image`
package of the Blood language 0.0.27 (https://github.com/anomalyco/blood),
under the MIT licence, built into `vendor/blood-pictures/backcord_pictures.lib`
by `scripts/build-blood.ps1`. Its licence, and that of the Unicode data its
library holds, are in `vendor/blood-pictures`.
