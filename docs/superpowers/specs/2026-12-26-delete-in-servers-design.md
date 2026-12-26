# Delete my messages in servers

What it does is in docs/discord/messages.md, "Delete my messages in
servers". This is why it's built so.

- **Only this account's messages, one at a time.** No bulk-delete route, no
  whole channels, nobody else's messages, no thread reopened. The author is
  checked on the message itself, not trusted from the search.
- **The search, not the history.** A server's whole history is too much to
  read channel by channel for a few messages. The price is that Discord's
  index misses some, which the window says.
- **A job apart from Delete all DMs.** That one reads histories and goes
  through 20 chats at once; a server's search and deletions share limits, so
  servers go one at a time.
- **Counting comes first, and binds.** A wrong day or word would delete what
  can't come back. The run takes the counted plan, not the form.
- **The end of the plan is fixed at the count**, so a resumed run never
  reaches messages written since.
- **Kept encrypted.** The words looked for are the person's own; the DMs'
  file holds only ids and stays plain.
- **Nothing hides it or gets round a limit.** Requests are paced below what
  Discord allows and wait as long as it says.
