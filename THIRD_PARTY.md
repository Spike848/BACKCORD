# Third-party credits

BACKCORD itself is released into the public domain (`LICENSE`, the
Unlicense). Some of its features are ports of plug-ins from other projects,
listed here with the notices their sources carry. The interface doesn't
name these projects; this file is where they are credited.

Licences of other parts kept apart: the icons in
`crates/backcord-iced-kit/icons/` (`README.md` and `LICENSE` there), the
fonts in `crates/backcord-iced-kit/fonts/`, the keyboard switch sounds in
`crates/backcord-core/assets/keyboard-switches/CREDITS.md`, and
`crates/backcord-core/src/mr2_facefinder.LICENSE`.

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
| Context Larp: `crates/backcord-iced/src/larpcord.rs` (`joke_rows`) | `src/testcordplugins/contextlarp/` (ContextLarp), its non-sexual actions only | x2b |
| Silent Edit: `crates/backcord-core/src/application/compose.rs` (`begin_silent_edit`) | `src/testcordplugins/silentEdit/` (SilentEdit) | Aurick, soriita (nnenaza), x2b |
| Anti Antilog: `crates/backcord-core/src/discord_text/logger.rs` (`unscrubbed`) | `src/testcordplugins/antiAntilog/` (AntiAntilog) | x2b |

BACKCORD's code for these features is Rust written after what the
plug-ins do.
