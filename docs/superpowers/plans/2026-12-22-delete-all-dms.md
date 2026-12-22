# Delete all DMs Implementation Plan

> Carried out inline, in one session, with superpowers:executing-plans.

**Goal:** one button that deletes every message this account sent in DMs.

**Architecture:** the core (`application/wipe_dms.rs`) gathers the chats and
shows how it goes; one worker (`discord_text/wipe_dms.rs`) goes through them,
saving what's left after each; the service deletes and opens DMs.

**Spec:** docs/superpowers/specs/2026-12-22-delete-all-dms-design.md

## Global Constraints

- Only this account's messages; nobody is unblocked.
- At most the 8 new DMs in 10 minutes the service already allows.
- Every label through `i18n`, with its Italian.

## Review Focus

- Stop pressed while waiting to open a DM: ends within a second or so.
- Switching accounts: the run stops, and goes on only for its own account.
- No connection: waits and tries again, then keeps the chats left.
- A chat Discord refuses: skipped and named at the end.
- The same DM found twice (package and friend): gone through once.

## Tasks

- [x] 1. Service: `sweep_own_messages`, `dm_to_wipe`, `setback`, `wipe_queue`; test against the fake.
- [x] 2. Worker: `WipeDms`, `StopWipeDms`, `Event::WipedDms`; test a refused chat against the fake.
- [x] 3. Core: targets, start, stop, resume, report; tests in `tests/direct_messages.rs`.
- [x] 4. Window: Bulk Actions' part with the typed word; Italian; docs.
- [x] 5. Data package folders in any language; test.
- [x] 6. `scripts/check --fast`, `scripts/test-fake-discord`, Windows build.
