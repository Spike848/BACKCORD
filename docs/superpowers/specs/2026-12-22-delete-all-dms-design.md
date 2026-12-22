# Delete all DMs: design

Approved 2026-12-22.

**Intent.** One button that deletes every message this account ever sent in
direct messages: open DMs, closed ones, groups, and people it blocked.

**Behaviour**

- Bulk Actions gets "Delete all DMs", beside its other actions.
- It gathers chats from: open DMs and groups; friends and blocked people,
  each DM looked up by opening it; the channels of a Discord data package,
  if one was picked. Each channel counts once.
- It shows how many chats it found, and starts only after a word is typed.
- In each chat it deletes this account's messages by search, then reads the
  whole history to catch what the search index missed.
- A DM it had to open is closed again.
- Stop ends it after the deletion going on. Closing the app keeps the chats
  left, for this account only, and it goes on at the next start.
- A chat that fails is skipped, and listed at the end.

**Changed 2026-12-22**, asked for by the user: as fast as Discord allows,
and closed DMs found without a package. Twenty chats go at once, by their
history alone, and closed DMs are looked for among the read states; see
"Delete all DMs" in `docs/discord/messages.md`. What follows is the first
design.

**Limits.** Discord lists no closed DMs: without a package, a closed DM with
someone neither a friend nor blocked isn't found, and the dialog says so.
Only this account's messages can go. Groups left can't be reached. Nobody is
ever unblocked. Whether Discord opens a DM with someone blocked is untested;
a refusal counts as a chat not reached.

**Approaches**

- Search, then the whole history (picked): complete, slower.
- Search only: faster, misses what the index lacks.
- Data package only: waits for Discord to send it.

**Left to the builder.** Storage of the chats left, wording, layout.
