# BACKCORD stream group fix

This is davey 0.1.4 from crates.io under its original MIT license
(LICENSE, as the crate's manifest declares; the published crate ships no
licence file).

davey names a session's MLS group after the voice channel it's given, and
the only way to change it, `reinit`, clears the session's storage. A Go Live
stream's group isn't its voice channel's, and BACKCORD learns the real id only
from the voice server's first proposals or commit. By then it has sent a key
package, and clearing storage throws away that package's private keys, so the
welcome built from it fails with `NoMatchingKeyPackage`.

Changes, marked `BACKCORD:` in the source:

- `DaveSession::set_channel_id` changes the group id and keeps the signing key
  and stored key packages. A pending group starts again under the new id; a
  joined group is left as it is.
- `process_commit` and `process_welcome` refuse a group in which a user is
  there more than once or a member has no user id (`check_members`,
  `InvalidMembers`), as DAVE's Client Commit Validity asks. The group a commit
  leaves is checked, not each proposal: one commit may remove someone's old
  leaf and add them with a new key package. `process_commit` also refuses a
  proposal written in the commit itself, and `process_proposals` one that
  neither adds nor removes. The caller answers with op 31 and starts over.
- `read_leb128` stops at ten bytes rather than shifting past a `u64`, which
  panics in a debug build when a received frame's nonce runs that long.
