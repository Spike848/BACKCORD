//! DAVE, Discord's end-to-end encryption, for calls and Go Live streams. Its
//! MLS handshake follows songbird's `driver/tasks/ws.rs` (ISC), which ran
//! calls before, but answers with the messages to send instead of sending
//! them.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    num::NonZeroU16,
};

use davey::{Codec, DaveSession, MediaType, ProposalsOperationType, SessionStatus};

use crate::rtp;
use serenity_voice_model::{
    Event,
    payload::{
        DaveMlsCommitWelcome, DaveMlsInvalidCommitWelcome, DaveMlsKeyPackage,
        DaveMlsProposalsOperationType, DaveTransitionReady,
    },
};

/// A message for the voice gateway.
#[derive(Debug)]
pub enum Out {
    Json(Event),
    Binary(Event),
}

pub struct Dave {
    user_id: u64,
    /// The MLS group's id: a guess until the voice server's messages name it.
    channel_id: u64,
    session: Option<DaveSession>,
    /// The key pair it signs with; a new one each time without.
    key: Option<davey::SigningKeyPair>,
    version: u16,
    pending: HashMap<u16, u16>,
    /// Who the voice server says is connected, which proposals must match.
    users: HashSet<u64>,
    /// Everyone it ever said is, those who left too.
    announced: HashSet<u64>,
    /// Frames left end-to-end encrypted since the protocol was last off:
    /// none goes out in the clear while a new group forms.
    sealed: bool,
    /// The protocol was off and comes on with the group being made: others'
    /// frames in the clear pass until they've switched too.
    upgrading: bool,
    /// Why the last encrypted frame couldn't be read, for the stream's log.
    pub unreadable: Option<String>,
    /// Frames that failed to encrypt, and to decrypt by audio and video.
    encrypt_failures: u64,
    decrypt_failures: [u64; 2],
}

/// The most threads the group's keys are worked out on.
const KEY_THREADS: usize = 4;

/// Has openmls work out keys on a few threads. Left alone, it starts one for
/// each of the processor's, 32 on a large one, at the first encrypted call;
/// they stay until BACKCORD closes, and each change of who is in the call wakes
/// them for a few milliseconds' work.
fn few_threads() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let made = rayon::ThreadPoolBuilder::new()
            .num_threads(cores.min(KEY_THREADS))
            .thread_name(|_| "backcord-keys".to_owned())
            .build_global();
        if let Err(error) = made {
            tracing::debug!(%error, "the calls' keys use the threads there are");
        }
    });
}

impl Dave {
    pub fn new(user_id: u64, channel_id: u64) -> Self {
        Self {
            user_id,
            channel_id,
            session: None,
            key: None,
            version: 0,
            pending: HashMap::new(),
            users: HashSet::from([user_id]),
            announced: HashSet::from([user_id]),
            sealed: false,
            upgrading: false,
            unreadable: None,
            encrypt_failures: 0,
            decrypt_failures: [0; 2],
        }
    }

    /// Signs with `key` from its start on.
    pub fn sign_with(&mut self, key: Option<&crate::dave_keys::Key>) {
        self.key = key.map(crate::dave_keys::Key::pair);
    }

    /// Someone the voice server says is in the stream: a stream server
    /// announces its streamer through video attributes rather than op 11.
    pub fn recognise(&mut self, user: u64) {
        self.users.insert(user);
        self.announced.insert(user);
    }

    /// Whether `user` may be proposed into the group.
    #[cfg(test)]
    pub(crate) fn knows(&self, user: u64) -> bool {
        self.users.contains(&user)
    }

    /// Starts with the protocol version from the session description.
    pub fn start(&mut self, version: u16) -> Vec<Out> {
        self.set_version(version);
        self.reinit()
    }

    /// Takes a protocol version; 0, transport encryption alone, lets frames
    /// go out as they are again.
    fn set_version(&mut self, version: u16) {
        self.version = version;
        if version == 0 {
            self.sealed = false;
            self.upgrading = false;
        }
    }

    /// Lets others' frames in the clear pass for libdave's transition
    /// expiry, 10 s, while they switch to encrypted ones. In davey, as in
    /// libdave's decryptor, turning passthrough on ignores the expiry and
    /// lasts until turned off; turning it off is what keeps it for the
    /// expiry.
    fn pass_awhile(&mut self) {
        if let Some(session) = self.session.as_mut() {
            session.set_passthrough_mode(true, None);
            session.set_passthrough_mode(false, Some(10));
        }
    }

    /// Whether frames wait for a group: they were end-to-end encrypted, the
    /// protocol is still on, and the group is being made again. They're
    /// dropped, never sent in the clear.
    fn holding(&self) -> bool {
        self.sealed && self.version != 0 && !self.encrypting()
    }

    /// Encrypts a video frame once the group is ready. Until the first group
    /// frames go out as they are, as Discord's clients send audio, and
    /// receivers pass them through during the transition. None when a ready
    /// group couldn't encrypt it, or a call that was encrypted waits for its
    /// next group: the frame is dropped rather than sent in the clear.
    pub fn encrypt(&mut self, codec: rtp::Codec, frame: &[u8]) -> Option<Vec<u8>> {
        let codec = match codec {
            rtp::Codec::Vp8 => Codec::VP8,
            rtp::Codec::H264 => Codec::H264,
            rtp::Codec::H265 => Codec::H265,
            rtp::Codec::Av1 => Codec::AV1,
        };
        if self.version != 0
            && let Some(session) = self.session.as_mut()
            && session.is_ready()
        {
            return match session.encrypt(MediaType::VIDEO, codec, frame) {
                Ok(encrypted) => Some(encrypted.into_owned()),
                Err(error) => {
                    tracing::warn!(?error, "could not end-to-end encrypt a frame");
                    self.encrypt_failures += 1;
                    None
                }
            };
        }
        (!self.holding()).then(|| frame.to_vec())
    }

    /// End-to-end encrypts an Opus frame once the group is ready, as
    /// [`Self::encrypt`] does video.
    pub fn encrypt_opus(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        if self.version != 0
            && let Some(session) = self.session.as_mut()
            && session.is_ready()
        {
            return match session.encrypt_opus(frame) {
                Ok(encrypted) => Some(encrypted.into_owned()),
                Err(error) => {
                    tracing::warn!(?error, "could not end-to-end encrypt sound");
                    self.encrypt_failures += 1;
                    None
                }
            };
        }
        (!self.holding()).then(|| frame.to_vec())
    }

    /// Decrypts a received frame from `sender`. Before the group is ready,
    /// frames without DAVE's marker pass through, as Discord's clients allow;
    /// once it is, only during a transition, which the session times, so the
    /// voice server can't slip unencrypted frames into an encrypted call.
    /// Frames that can't be decrypted are dropped.
    pub fn decrypt(&mut self, sender: u64, frame: Vec<u8>) -> Option<Vec<u8>> {
        self.decrypt_media(sender, MediaType::VIDEO, Cow::Owned(frame))
    }

    /// Decrypts a received Opus frame from `sender`, as [`Self::decrypt`]
    /// does video.
    /// Borrowed: while the call is end-to-end encrypted, as it usually is,
    /// the frame decrypted is a new one, and only a frame passed on as it
    /// came is copied.
    pub fn decrypt_opus(&mut self, sender: u64, frame: &[u8]) -> Option<Vec<u8>> {
        self.decrypt_media(sender, MediaType::AUDIO, Cow::Borrowed(frame))
    }

    fn decrypt_media(
        &mut self,
        sender: u64,
        media: MediaType,
        frame: Cow<'_, [u8]>,
    ) -> Option<Vec<u8>> {
        // https://daveprotocol.com/#protocol-frame-check: a tag, a size
        // byte and the magic marker at least.
        if self.version == 0 {
            return Some(frame.into_owned());
        }
        let failed = usize::from(media != MediaType::AUDIO);
        let Some(session) = self.session.as_mut().filter(|session| session.is_ready()) else {
            if frame.len() < 11 || !frame.ends_with(&[0xfa, 0xfa]) {
                return Some(frame.into_owned());
            }
            self.unreadable = Some("not in the group yet".to_owned());
            self.decrypt_failures[failed] += 1;
            return None;
        };
        match session.decrypt(sender, media, &frame) {
            Ok(decrypted) => Some(decrypted),
            Err(error) => {
                self.unreadable = Some(format!("{error:?}"));
                self.decrypt_failures[failed] += 1;
                None
            }
        }
    }

    /// Whether frames leave end-to-end encrypted.
    pub fn encrypting(&self) -> bool {
        self.version != 0 && self.session.as_ref().is_some_and(DaveSession::is_ready)
    }

    /// The group's voice privacy code, 30 digits, which Discord's clients
    /// show so the people in a call can compare it, while frames leave
    /// end-to-end encrypted.
    pub fn privacy_code(&self) -> Option<&str> {
        self.session
            .as_ref()
            .filter(|_| self.encrypting())
            .and_then(DaveSession::voice_privacy_code)
    }

    /// The group's epoch while frames leave end-to-end encrypted: the
    /// members' keys change only with it.
    pub fn epoch(&self) -> Option<u64> {
        self.session
            .as_ref()
            .filter(|_| self.encrypting())
            .and_then(DaveSession::epoch)
            .map(|epoch| epoch.as_u64())
    }

    /// Everyone else in the group, by Discord user id, with the
    /// fingerprints of this account's key and theirs, from which
    /// [`verification_code`] makes the code the two compare; none until
    /// frames leave end-to-end encrypted.
    pub fn peers(&self) -> Vec<(u64, [Vec<u8>; 2])> {
        let Some(session) = self.session.as_ref().filter(|_| self.encrypting()) else {
            return vec![];
        };
        session
            .get_user_ids()
            .unwrap_or_default()
            .into_iter()
            .filter(|user| *user != self.user_id)
            .filter_map(|user| Some((user, session.get_key_fingerprint_pair(0, user).ok()?)))
            .collect()
    }

    /// Whoever is in the group though the voice server never said they're in
    /// the call: they can hear it. Someone who left may stay in it until the
    /// commit that removes them, and isn't one.
    fn strangers(&self) -> Vec<u64> {
        let Some(session) = self.session.as_ref().filter(|_| self.encrypting()) else {
            return vec![];
        };
        let mut strangers: Vec<u64> = session
            .get_user_ids()
            .unwrap_or_default()
            .into_iter()
            .filter(|user| !self.announced.contains(user))
            .collect();
        strangers.sort_unstable();
        strangers
    }

    /// The group as the call's details show it.
    pub fn stats(&self) -> crate::call_stats::DaveStats {
        crate::call_stats::DaveStats {
            version: self.version,
            ready: self.encrypting(),
            holding: self.holding(),
            strangers: self.strangers(),
            epoch: self
                .session
                .as_ref()
                .filter(|_| self.version != 0)
                .and_then(DaveSession::epoch)
                .map(|epoch| epoch.as_u64()),
            members: self.users.len(),
            encrypt_failures: self.encrypt_failures,
            audio_decrypt_failures: self.decrypt_failures[0],
            video_decrypt_failures: self.decrypt_failures[1],
        }
    }

    /// Where the MLS handshake is, for the log: with the group's epoch and
    /// voice privacy code, which Discord's clients show in a call's
    /// encryption details, so the two ends can be compared.
    pub fn status(&self) -> String {
        match &self.session {
            _ if self.version == 0 => "off".to_owned(),
            Some(session) => format!(
                "{:?}, ready {}, epoch {}, code {}",
                session.status(),
                session.is_ready(),
                session.epoch().map_or(0, |epoch| epoch.as_u64()),
                session.voice_privacy_code().unwrap_or("none"),
            ),
            None => "no session".to_owned(),
        }
    }

    pub fn handle(&mut self, event: Event) -> Vec<Out> {
        match event {
            Event::ClientsConnect(event) => {
                self.users.extend(event.user_ids.iter().map(|user| user.0));
                self.announced
                    .extend(event.user_ids.iter().map(|user| user.0));
                vec![]
            }
            Event::ClientDisconnect(event) => {
                self.users.remove(&event.user_id.0);
                vec![]
            }
            Event::DavePrepareTransition(event) => {
                tracing::info!(
                    transition_id = event.transition_id,
                    version = event.protocol_version,
                    "DAVE prepares a transition"
                );
                self.pending
                    .insert(event.transition_id, event.protocol_version);
                if event.transition_id == 0 {
                    self.execute(event.transition_id);
                    vec![]
                } else {
                    if event.protocol_version == 0
                        && let Some(session) = self.session.as_mut()
                    {
                        // Frames of those who switch before BACKCORD does
                        // pass, for two minutes at most: the switch itself
                        // takes seconds. See `execute` on the two calls.
                        session.set_passthrough_mode(true, None);
                        session.set_passthrough_mode(false, Some(120));
                    }
                    vec![self.ready(event.transition_id, event.protocol_version)]
                }
            }
            Event::DaveExecuteTransition(event) => {
                self.execute(event.transition_id);
                tracing::info!(
                    transition_id = event.transition_id,
                    dave = self.status(),
                    "DAVE executed a transition"
                );
                crate::devtools::event(
                    crate::devtools::Kind::Event,
                    "secure_frames_transition",
                    "DAVE",
                    &[
                        ("transition_id", event.transition_id.to_string()),
                        ("protocol_version", self.version.to_string()),
                        ("status", self.status()),
                    ],
                );
                vec![]
            }
            Event::DavePrepareEpoch(event) if event.epoch == 1 => {
                tracing::info!(
                    version = event.protocol_version,
                    "DAVE starts a new group; sending a new key package"
                );
                self.upgrading |= self.version == 0;
                self.set_version(event.protocol_version);
                crate::devtools::event(
                    crate::devtools::Kind::Event,
                    "secure_frames_epoch",
                    "DAVE",
                    &[
                        ("epoch", event.epoch.to_string()),
                        ("protocol_version", event.protocol_version.to_string()),
                    ],
                );
                self.reinit()
            }
            Event::DaveMlsExternalSender(event) => {
                if let Some(session) = self.session.as_mut()
                    && let Err(error) = session.set_external_sender(&event.external_sender)
                {
                    tracing::warn!(?error, "could not set the MLS external sender");
                }
                vec![]
            }
            Event::DaveMlsProposals(event) => {
                let operation = match event.operation_type {
                    DaveMlsProposalsOperationType::Append => ProposalsOperationType::APPEND,
                    DaveMlsProposalsOperationType::Revoke => ProposalsOperationType::REVOKE,
                };
                if operation == ProposalsOperationType::APPEND {
                    self.follow(proposals_group(&event.proposals));
                }
                let mut out = vec![];
                let users: Vec<u64> = self.users.iter().copied().collect();
                let result = self.session.as_mut().map(|session| {
                    session.process_proposals(operation, &event.proposals, Some(&users))
                });
                match result {
                    Some(Ok(Some(commit))) => {
                        tracing::info!(
                            welcome = commit.welcome.is_some(),
                            "committing DAVE proposals"
                        );
                        out.push(Out::Binary(Event::from(DaveMlsCommitWelcome {
                            commit: commit.commit,
                            welcome: commit.welcome,
                        })));
                    }
                    // Until the welcome arrives, proposals for the group
                    // others are in don't match BACKCORD's empty one.
                    Some(Err(error))
                        if self
                            .session
                            .as_ref()
                            .is_some_and(|session| session.status() != SessionStatus::ACTIVE) =>
                    {
                        tracing::info!(?error, "DAVE proposals for a group BACKCORD isn't in yet");
                    }
                    Some(Err(error)) => {
                        tracing::warn!(?error, "could not process MLS proposals");
                    }
                    _ => {}
                }
                out
            }
            Event::DaveMlsAnnounceCommitTransition(event) => {
                self.follow(message_group(&event.commit_message));
                // Before BACKCORD has a group, or has committed to its pending
                // one, a commit is for a group a welcome will bring it
                // into. libdave ignores it; refusing it would start over
                // and lose the key package that welcome is sealed to.
                if !self.session.as_ref().is_some_and(|session| {
                    matches!(
                        session.status(),
                        SessionStatus::AWAITING_RESPONSE | SessionStatus::ACTIVE
                    )
                }) {
                    tracing::info!(
                        transition_id = event.transition_id,
                        "a DAVE commit before BACKCORD is in the group; waiting for its welcome"
                    );
                    return vec![];
                }
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.process_commit(&event.commit_message));
                self.joined(
                    event.transition_id,
                    result.map(|result| result.map_err(|error| format!("{error:?}"))),
                )
            }
            Event::DaveMlsWelcome(event) => {
                let result = self
                    .session
                    .as_mut()
                    .map(|session| session.process_welcome(&event.welcome));
                self.joined(
                    event.transition_id,
                    result.map(|result| result.map_err(|error| format!("{error:?}"))),
                )
            }
            _ => vec![],
        }
    }

    /// Moves to the group the voice server's messages name, when it isn't
    /// the guessed one. A stream's group isn't its voice channel's.
    fn follow(&mut self, group: Option<u64>) {
        let Some(group) = group.filter(|&group| group != self.channel_id) else {
            return;
        };
        tracing::info!(
            group,
            guessed = self.channel_id,
            "the stream's DAVE group isn't the one guessed; moving to it"
        );
        self.channel_id = group;
        if let Some(session) = self.session.as_mut()
            && let Err(error) = session.set_channel_id(group)
        {
            tracing::warn!(?error, "could not move to the stream's DAVE group");
        }
    }

    /// After a commit or welcome: ready for the transition, or start over.
    fn joined(&mut self, transition_id: u16, result: Option<Result<(), String>>) -> Vec<Out> {
        if let Some(Ok(())) = result {
            self.sealed |= self.encrypting();
            // The group is ready before the others switch to it.
            if transition_id == 0 {
                self.upgrading = false;
            } else if self.upgrading {
                self.pass_awhile();
            }
            tracing::info!(
                transition_id,
                dave = self.status(),
                "applied a DAVE commit or welcome"
            );
        }
        match result {
            Some(Ok(())) if transition_id != 0 => {
                self.pending.insert(transition_id, self.version);
                vec![self.ready(transition_id, self.version)]
            }
            Some(Err(error)) => {
                tracing::warn!(%error, "MLS commit or welcome failed");
                let mut out = vec![Out::Json(Event::from(DaveMlsInvalidCommitWelcome {
                    transition_id,
                }))];
                out.extend(self.reinit());
                out
            }
            _ => vec![],
        }
    }

    fn ready(&self, transition_id: u16, protocol_version: u16) -> Out {
        Out::Json(Event::from(DaveTransitionReady {
            transition_id,
            protocol_version,
        }))
    }

    fn reinit(&mut self) -> Vec<Out> {
        let Some(version) = NonZeroU16::new(self.version) else {
            if let Some(session) = self.session.as_mut() {
                if let Err(error) = session.reset() {
                    tracing::warn!(?error, "could not reset the DAVE session");
                }
                session.set_passthrough_mode(true, Some(10));
            }
            return vec![];
        };
        few_threads();
        let key_package = match self.session.as_mut() {
            Some(session) => session
                .reinit(version, self.user_id, self.channel_id, self.key.as_ref())
                .map_err(|error| format!("{error:?}"))
                .and_then(|()| {
                    session
                        .create_key_package()
                        .map_err(|error| format!("{error:?}"))
                }),
            None => DaveSession::new(version, self.user_id, self.channel_id, self.key.as_ref())
                .map_err(|error| format!("{error:?}"))
                .and_then(|mut session| {
                    let key_package = session
                        .create_key_package()
                        .map_err(|error| format!("{error:?}"));
                    self.session = Some(session);
                    key_package
                }),
        };
        match key_package {
            Ok(key_package) => vec![Out::Binary(Event::DaveMlsKeyPackage(DaveMlsKeyPackage {
                key_package,
            }))],
            Err(error) => {
                tracing::warn!(%error, "could not start the DAVE session");
                vec![]
            }
        }
    }

    fn execute(&mut self, transition_id: u16) {
        let Some(version) = self.pending.remove(&transition_id) else {
            tracing::warn!(transition_id, "DAVE transition to an unknown id");
            return;
        };
        let old = self.version;
        self.set_version(version);
        // Upgraded from transport-only encryption, which preparing the
        // group's first epoch already noted the version of.
        if transition_id > 0 && version != 0 && (std::mem::take(&mut self.upgrading) || old == 0) {
            self.pass_awhile();
        }
    }
}

/// The group the first of some appended proposals belongs to, as DAVE's
/// u64 id. Proposals are a length-prefixed run of MLS messages.
fn proposals_group(proposals: &[u8]) -> Option<u64> {
    message_group(vector(proposals)?.0)
}

/// The group of an MLS message: a version, a wire format of 1 (a public
/// message, the only kind DAVE sends in the clear) and then the group id
/// (RFC 9420, 6 and 6.2).
fn message_group(message: &[u8]) -> Option<u64> {
    let (version, rest) = message.split_first_chunk::<2>()?;
    let (format, rest) = rest.split_first_chunk::<2>()?;
    if u16::from_be_bytes(*version) != 1 || u16::from_be_bytes(*format) != 1 {
        return None;
    }
    let (group, _) = vector(rest)?;
    Some(u64::from_be_bytes(group.try_into().ok()?))
}

/// An MLS variable-length vector (RFC 9420, 2.1.2): its contents and what
/// follows.
fn vector(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let first = *bytes.first()?;
    let prefix = 1usize << (first >> 6);
    if prefix > 4 || bytes.len() < prefix {
        return None;
    }
    let length = bytes[1..prefix]
        .iter()
        .fold(usize::from(first & 0x3f), |length, &byte| {
            length << 8 | usize::from(byte)
        });
    let rest = &bytes[prefix..];
    (rest.len() >= length).then(|| rest.split_at(length))
}

/// Someone's verification code with this account, 45 digits in groups of
/// five, as Discord's clients show it in a person's call menu: DAVE's
/// displayable code of the pairwise fingerprint of the two keys
/// (https://daveprotocol.com/#displayable-codes). Its scrypt takes about
/// 16 MB and tens of milliseconds, so it's made once per key, off the
/// call's thread.
pub fn verification_code(fingerprints: &[Vec<u8>; 2]) -> Option<String> {
    let pairwise = davey::pairwise_fingerprints_internal(fingerprints.clone()).ok()?;
    davey::generate_displayable_code_internal(&pairwise, 45, 5).ok()
}

/// A short name for someone's key, from its fingerprint: the first 16
/// bytes of its SHA-256, in hex. Marking someone verified remembers it, so
/// a key that changes later shows.
pub fn key_id(fingerprint: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    Sha256::digest(fingerprint)[..16]
        .iter()
        .fold(String::with_capacity(32), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use serenity_voice_model::payload::{
        DaveExecuteTransition, DavePrepareEpoch, DavePrepareTransition,
    };

    use super::*;

    #[test]
    fn starts_with_a_key_package_and_passes_through_without_dave() {
        let mut dave = Dave::new(1, 2);
        assert!(dave.start(0).is_empty());
        assert_eq!(
            dave.encrypt(rtp::Codec::Vp8, b"vp8").unwrap(),
            b"vp8",
            "transport encryption only"
        );
        let marked = [&[0u8; 9][..], &[0xfa, 0xfa]].concat();
        assert_eq!(dave.decrypt(2, marked.clone()), Some(marked.clone()));
        let out = dave.start(1);
        assert!(matches!(
            out.as_slice(),
            [Out::Binary(Event::DaveMlsKeyPackage(_))]
        ));
        // No group yet, so frames still pass, and encrypted ones wait.
        assert_eq!(dave.encrypt(rtp::Codec::Vp8, b"vp8").unwrap(), b"vp8");
        assert_eq!(dave.decrypt(2, b"plain".to_vec()), Some(b"plain".to_vec()));
        assert_eq!(dave.decrypt(2, marked), None);
    }

    #[test]
    fn an_encrypted_call_takes_a_few_threads_not_one_for_each_core() {
        let (dave, _other) = encrypted_call(true);
        assert!(dave.encrypting());
        assert!(rayon::current_num_threads() <= KEY_THREADS);
    }

    #[test]
    fn reads_the_group_proposals_belong_to() {
        let group = 1_400_000_000_000_000_777u64;
        // version 1, a public message, the group id, then the rest.
        let message = [&[0, 1, 0, 1, 8][..], &group.to_be_bytes(), &[0; 40]].concat();
        let short = [&[message.len() as u8][..], &message].concat();
        assert_eq!(proposals_group(&short), Some(group));
        let long = [&[0x40, message.len() as u8][..], &message].concat();
        assert_eq!(proposals_group(&long), Some(group));
        assert_eq!(proposals_group(&long[..20]), None, "cut short");
        let welcome = [&[0, 1, 0, 3][..], &message[4..]].concat();
        assert_eq!(
            proposals_group(&[&[welcome.len() as u8][..], &welcome].concat()),
            None
        );
        assert_eq!(message_group(&message), Some(group), "a commit");
    }

    /// The voice server's side of DAVE: the external sender that proposes
    /// people into groups.
    struct Server {
        key: openmls_basic_credential::SignatureKeyPair,
    }

    impl Server {
        fn new() -> Self {
            let key = openmls_basic_credential::SignatureKeyPair::new(
                openmls::prelude::SignatureScheme::ECDSA_SECP256R1_SHA256,
            )
            .unwrap();
            Self { key }
        }

        /// What op 25 carries.
        fn external_sender(&self) -> Vec<u8> {
            use openmls::prelude::{BasicCredential, ExternalSender, tls_codec::Serialize};
            ExternalSender::new(
                self.key.public().to_vec().into(),
                BasicCredential::new(vec![0; 8]).into(),
            )
            .tls_serialize_detached()
            .unwrap()
        }

        /// What op 27 carries to add the owner of a key package to `group`.
        fn propose_add(&self, key_package: &[u8], group: u64) -> Vec<u8> {
            use openmls::prelude::{
                ExternalProposal, GroupEpoch, GroupId, KeyPackageIn, ProtocolVersion,
                SenderExtensionIndex,
                tls_codec::{Deserialize, Serialize, VLBytes},
            };
            use openmls_rust_crypto::OpenMlsRustCrypto;
            let provider = OpenMlsRustCrypto::default();
            let key_package = KeyPackageIn::tls_deserialize_exact(key_package)
                .unwrap()
                .validate(
                    openmls::prelude::OpenMlsProvider::crypto(&provider),
                    ProtocolVersion::Mls10,
                )
                .unwrap();
            let message = ExternalProposal::new_add::<OpenMlsRustCrypto>(
                key_package,
                GroupId::from_slice(&group.to_be_bytes()),
                GroupEpoch::from(0),
                &self.key,
                SenderExtensionIndex::new(0),
            )
            .unwrap()
            .tls_serialize_detached()
            .unwrap();
            VLBytes::new(message).tls_serialize_detached().unwrap()
        }
    }

    fn key_package(out: &[Out]) -> Vec<u8> {
        out.iter()
            .find_map(|out| match out {
                Out::Binary(Event::DaveMlsKeyPackage(package)) => Some(package.key_package.clone()),
                _ => None,
            })
            .expect("a key package")
    }

    /// A viewer guesses the wrong group, sends its key package, then learns
    /// the group from the server's proposals while the streamer, already in
    /// it, commits them. The welcome must still open.
    #[test]
    fn joins_a_stream_group_it_guessed_wrong() {
        use davey::DaveSession;
        let (streamer, viewer, group) = (10, 20, 77);
        let server = Server::new();
        let sender = serenity_voice_model::payload::DaveMlsExternalSender {
            external_sender: server.external_sender(),
        };

        few_threads();
        let mut host = DaveSession::new(1.try_into().unwrap(), streamer, group, None).unwrap();
        host.set_external_sender(&sender.external_sender).unwrap();
        host.create_key_package().unwrap();

        let mut dave = Dave::new(viewer, 2);
        dave.recognise(streamer);
        let package = key_package(&dave.start(1));
        dave.handle(Event::from(sender));

        let proposals = server.propose_add(&package, group);
        let commit = host
            .process_proposals(ProposalsOperationType::APPEND, &proposals, None)
            .unwrap()
            .expect("the streamer commits the viewer's addition");
        // Discord sends the proposals to everyone; the viewer learns the
        // group from them and doesn't make a new key package.
        let out = dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsProposals {
                operation_type: DaveMlsProposalsOperationType::Append,
                proposals: proposals.clone(),
            },
        ));
        assert_eq!(dave.channel_id, group);
        assert!(
            !out.iter()
                .any(|out| matches!(out, Out::Binary(Event::DaveMlsKeyPackage(_)))),
            "{out:?}"
        );

        let out = dave.handle(Event::from(serenity_voice_model::payload::DaveMlsWelcome {
            transition_id: 4,
            welcome: commit.welcome.expect("a welcome for the viewer"),
        }));
        assert!(
            matches!(out.as_slice(), [Out::Json(Event::DaveTransitionReady(ready))] if ready.transition_id == 4),
            "{out:?}"
        );
        dave.handle(Event::from(
            serenity_voice_model::payload::DaveExecuteTransition { transition_id: 4 },
        ));
        assert!(dave.session.as_ref().unwrap().is_ready());

        // The server announces the commit to the streamer, who then sends
        // an encrypted H264 frame. Packetized, reassembled and decrypted, it
        // arrives as it was.
        host.process_commit(&commit.commit).unwrap();
        assert!(host.is_ready());
        let idr: Vec<u8> = [0x65]
            .into_iter()
            .chain((0..3000u32).map(|index| (index % 251) as u8 + 1))
            .collect();
        let frame = [
            &[0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0x8c][..],
            &[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80],
            &[0, 0, 0, 1],
            &idr,
        ]
        .concat();
        let sealed = host
            .encrypt(MediaType::VIDEO, Codec::H264, &frame)
            .unwrap()
            .into_owned();
        assert!(sealed.ends_with(&[0xfa, 0xfa]));
        let mut packetizer = rtp::Packetizer::new(9, rtp::Codec::H264);
        let mut assembler = rtp::Assembler::new(rtp::Codec::H264);
        let whole = packetizer
            .packets(&sealed, 0, false)
            .iter()
            .find_map(|packet| assembler.push(&rtp::parse(packet).unwrap()).frame)
            .expect("the frame, reassembled");
        assert_eq!(dave.decrypt(streamer, whole.data), Some(frame));

        // AV1: a temporal delimiter, which DAVE and the packetizer drop, a
        // sequence header and a frame OBU of 2500 bytes; DAVE leaves the
        // last OBU without its size, before the trailer.
        let tile: Vec<u8> = (0..2500u32).map(|index| (index % 251) as u8).collect();
        let frame = [
            &[0x12, 0][..],
            &[1 << 3 | 2, 11],
            &[7; 11],
            &[6 << 3 | 2, 0xc4, 0x13],
            &tile,
        ]
        .concat();
        let sealed = host
            .encrypt(MediaType::VIDEO, Codec::AV1, &frame)
            .unwrap()
            .into_owned();
        let mut packetizer = rtp::Packetizer::new(9, rtp::Codec::Av1);
        let mut assembler = rtp::Assembler::new(rtp::Codec::Av1);
        let whole = packetizer
            .packets(&sealed, 3000, true)
            .iter()
            .find_map(|packet| assembler.push(&rtp::parse(packet).unwrap()).frame)
            .expect("the frame, reassembled");
        let opened = dave.decrypt(streamer, whole.data).expect("decrypted");
        assert_eq!(rtp::obu_elements(&opened), rtp::obu_elements(&frame));
    }

    /// Someone already in a call commits BACKCORD's addition, and the voice
    /// server announces that commit before the welcome reaches BACKCORD. BACKCORD
    /// must wait for the welcome rather than refuse the commit and start
    /// over, then hear and be heard.
    #[test]
    fn waits_for_its_welcome_past_a_commit() {
        use davey::DaveSession;
        few_threads();
        let (friend, me, channel) = (10, 20, 77);
        let server = Server::new();
        let sender = serenity_voice_model::payload::DaveMlsExternalSender {
            external_sender: server.external_sender(),
        };
        let mut other = DaveSession::new(1.try_into().unwrap(), friend, channel, None).unwrap();
        other.set_external_sender(&sender.external_sender).unwrap();
        other.create_key_package().unwrap();

        let mut dave = Dave::new(me, channel);
        dave.recognise(friend);
        let package = key_package(&dave.start(1));
        dave.handle(Event::from(sender));
        let commit = other
            .process_proposals(
                ProposalsOperationType::APPEND,
                &server.propose_add(&package, channel),
                None,
            )
            .unwrap()
            .expect("the friend commits BACKCORD's addition");

        let out = dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsAnnounceCommitTransition {
                transition_id: 3,
                commit_message: commit.commit.clone(),
            },
        ));
        assert!(out.is_empty(), "no refusal, no new key package: {out:?}");
        let out = dave.handle(Event::from(serenity_voice_model::payload::DaveMlsWelcome {
            transition_id: 3,
            welcome: commit.welcome.expect("a welcome for BACKCORD"),
        }));
        assert!(
            matches!(out.as_slice(), [Out::Json(Event::DaveTransitionReady(ready))] if ready.transition_id == 3),
            "{out:?}"
        );
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 3 }));
        other.process_commit(&commit.commit).unwrap();

        let sealed = other.encrypt_opus(b"friend's voice").unwrap().into_owned();
        assert_eq!(
            dave.decrypt_opus(friend, &sealed),
            Some(b"friend's voice".to_vec())
        );
        assert_eq!(
            dave.decrypt_opus(friend, b"the server's voice"),
            None,
            "an unencrypted frame in an encrypted call"
        );
        let sealed = dave.encrypt_opus(b"my voice").unwrap();
        assert!(sealed.ends_with(&[0xfa, 0xfa]), "end-to-end encrypted");
        assert_eq!(
            other.decrypt(me, MediaType::AUDIO, &sealed).unwrap(),
            b"my voice"
        );

        // Each side's verification code for the other is the same, and
        // names the friend's key apart from BACKCORD's.
        let peers = dave.peers();
        assert_eq!(peers.len(), 1);
        let (user, fingerprints) = &peers[0];
        assert_eq!(*user, friend);
        let code = verification_code(fingerprints).unwrap();
        assert_eq!(code.len(), 45);
        assert_eq!(code, other.get_verification_code(me).unwrap());
        assert_eq!(key_id(&fingerprints[1]).len(), 32);
        assert_ne!(key_id(&fingerprints[1]), key_id(&fingerprints[0]));
        assert!(dave.epoch().is_some());
    }

    /// BACKCORD in an end-to-end encrypted call with user 10, whom the voice
    /// server names first when `announced`.
    fn encrypted_call(announced: bool) -> (Dave, davey::DaveSession) {
        let mut dave = Dave::new(20, 77);
        if announced {
            dave.recognise(10);
        }
        let started = dave.start(1);
        let other = welcomed(&mut dave, &started);
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 3 }));
        assert!(dave.encrypting());
        (dave, other)
    }

    /// User 10, whose group `dave` joins with the key package it
    /// `started` with, by transition 3, not executed yet.
    fn welcomed(dave: &mut Dave, started: &[Out]) -> davey::DaveSession {
        few_threads();
        let (friend, channel) = (10, 77);
        let server = Server::new();
        let sender = serenity_voice_model::payload::DaveMlsExternalSender {
            external_sender: server.external_sender(),
        };
        let mut other = DaveSession::new(1.try_into().unwrap(), friend, channel, None).unwrap();
        other.set_external_sender(&sender.external_sender).unwrap();
        let package = key_package(started);
        dave.handle(Event::from(sender));
        let commit = other
            .process_proposals(
                ProposalsOperationType::APPEND,
                &server.propose_add(&package, channel),
                None,
            )
            .unwrap()
            .expect("the friend commits BACKCORD's addition");
        dave.handle(Event::from(serenity_voice_model::payload::DaveMlsWelcome {
            transition_id: 3,
            welcome: commit.welcome.expect("a welcome for BACKCORD"),
        }));
        other.process_commit(&commit.commit).unwrap();
        other
    }

    /// Frames of a member of the group, damaged on their way: dropped, but
    /// for those as they were sent. See broken.rs.
    #[test]
    fn broken_data_frames_of_a_member_do_not_open() {
        use crate::broken::{MIB, throw};
        let (mut dave, mut friend) = encrypted_call(true);
        let video = [&[0, 0, 0, 1, 0x65][..], &[9; 400]].concat();
        let samples = vec![
            friend.encrypt_opus(b"friend's voice").unwrap().into_owned(),
            friend
                .encrypt(MediaType::VIDEO, Codec::H264, &video)
                .unwrap()
                .into_owned(),
        ];
        throw("dave frames of a member", samples, 4 * MIB, move |data| {
            for opened in [dave.decrypt_opus(10, data), dave.decrypt(10, data.to_vec())]
                .into_iter()
                .flatten()
            {
                // H264's start codes may come back longer than they went.
                assert!(opened == b"friend's voice" || opened.ends_with(&[9; 400]));
            }
        });
    }

    /// What builds the group, damaged: the group already there stays.
    #[test]
    fn broken_data_group_messages_are_refused() {
        use crate::broken::{MIB, throw};
        use serenity_voice_model::payload::{
            DaveMlsAnnounceCommitTransition, DaveMlsExternalSender, DaveMlsProposals,
            DaveMlsWelcome,
        };
        few_threads();
        let server = Server::new();
        let mut dave = Dave::new(20, 77);
        dave.recognise(10);
        let package = key_package(&dave.start(1));
        let samples = vec![
            server.external_sender(),
            server.propose_add(&package, 77),
            [&[0, 1, 0, 1, 8][..], &77u64.to_be_bytes(), &[0; 40]].concat(),
        ];
        // tls_codec sets aside the length a message claims, 1 GiB at most,
        // and gives it back untouched as the bytes aren't there.
        let most = (1024 + 32) * MIB;
        throw("dave group messages", samples, most, move |data| {
            let data = data.to_vec();
            dave.handle(Event::from(DaveMlsExternalSender {
                external_sender: data.clone(),
            }));
            dave.handle(Event::from(DaveMlsProposals {
                operation_type: DaveMlsProposalsOperationType::Append,
                proposals: data.clone(),
            }));
            dave.handle(Event::from(DaveMlsAnnounceCommitTransition {
                transition_id: 1,
                commit_message: data.clone(),
            }));
            dave.handle(Event::from(DaveMlsWelcome {
                transition_id: 1,
                welcome: data,
            }));
        });
    }

    /// The last one without DAVE left: the others' frames, still in the
    /// clear until each switches, play on while the call's group forms and
    /// for a moment after.
    #[test]
    fn a_call_turning_its_encryption_on_drops_no_voice() {
        let mut dave = Dave::new(20, 77);
        dave.recognise(10);
        dave.start(0);
        let plain = || Some(b"in the clear".to_vec());
        assert_eq!(dave.decrypt_opus(10, b"in the clear"), plain());
        let started = dave.handle(Event::from(DavePrepareEpoch {
            protocol_version: 1,
            epoch: 1,
        }));
        let mut friend = welcomed(&mut dave, &started);
        assert_eq!(dave.decrypt_opus(10, b"in the clear"), plain(), "ready");
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 3 }));
        assert_eq!(dave.decrypt_opus(10, b"in the clear"), plain(), "executed");
        let sealed = friend.encrypt_opus(b"sealed").unwrap().into_owned();
        assert_eq!(dave.decrypt_opus(10, &sealed), Some(b"sealed".to_vec()));
        assert!(!dave.upgrading, "only this once");
    }

    /// While the voice server has the group made again, or a commit it sent
    /// makes no sense, nothing goes out in the clear; with the protocol
    /// turned off, as for someone whose app has none, it does.
    #[test]
    fn an_encrypted_call_never_goes_on_in_the_clear() {
        let (mut dave, _) = encrypted_call(true);
        assert!(dave.stats().strangers.is_empty());
        let out = dave.handle(Event::from(
            serenity_voice_model::payload::DavePrepareEpoch {
                protocol_version: 1,
                epoch: 1,
            },
        ));
        key_package(&out);
        assert!(!dave.encrypting());
        assert!(dave.stats().holding);
        assert_eq!(dave.encrypt_opus(b"my voice"), None);
        assert_eq!(dave.encrypt(rtp::Codec::Vp8, b"my camera"), None);

        let (mut dave, _) = encrypted_call(true);
        let out = dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsAnnounceCommitTransition {
                transition_id: 4,
                commit_message: vec![1, 2, 3],
            },
        ));
        assert!(
            matches!(
                out.as_slice(),
                [
                    Out::Json(Event::DaveMlsInvalidCommitWelcome(_)),
                    Out::Binary(Event::DaveMlsKeyPackage(_))
                ]
            ),
            "{out:?}"
        );
        assert_eq!(dave.encrypt_opus(b"my voice"), None);

        dave.handle(Event::from(DavePrepareTransition {
            protocol_version: 0,
            transition_id: 5,
        }));
        assert_eq!(dave.encrypt_opus(b"my voice"), None, "not executed yet");
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 5 }));
        assert_eq!(dave.encrypt_opus(b"my voice"), Some(b"my voice".to_vec()));
        assert!(!dave.stats().holding);
    }

    /// Someone without DAVE joins: frames in the clear pass from the moment
    /// the voice server prepares it, and after it, both ways.
    #[test]
    fn a_call_turns_its_encryption_off_for_an_older_app() {
        let (mut dave, mut friend) = encrypted_call(true);
        assert_eq!(dave.decrypt_opus(10, b"in the clear"), None);
        dave.handle(Event::from(DavePrepareTransition {
            protocol_version: 0,
            transition_id: 5,
        }));
        assert_eq!(
            dave.decrypt_opus(10, b"in the clear"),
            Some(b"in the clear".to_vec())
        );
        let sealed = friend.encrypt_opus(b"still sealed").unwrap().into_owned();
        assert_eq!(
            dave.decrypt_opus(10, &sealed),
            Some(b"still sealed".to_vec())
        );
        assert!(dave.encrypt_opus(b"mine").unwrap().ends_with(&[0xfa, 0xfa]));
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 5 }));
        assert_eq!(dave.encrypt_opus(b"mine"), Some(b"mine".to_vec()));
        assert_eq!(
            dave.decrypt_opus(10, b"in the clear"),
            Some(b"in the clear".to_vec())
        );
    }

    #[test]
    fn someone_the_voice_server_never_named_is_told() {
        let (dave, _) = encrypted_call(false);
        assert_eq!(dave.stats().strangers, [10]);
    }

    #[test]
    fn moves_to_the_proposed_group_keeping_its_key_package() {
        let mut dave = Dave::new(1, 2);
        dave.start(1);
        dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsExternalSender {
                external_sender: Server::new().external_sender(),
            },
        ));
        let message = [&[0, 1, 0, 1, 8][..], &77u64.to_be_bytes(), &[0; 40]].concat();
        let out = dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsProposals {
                operation_type: DaveMlsProposalsOperationType::Append,
                proposals: [&[message.len() as u8][..], &message].concat(),
            },
        ));
        let session = dave.session.as_ref().unwrap();
        assert_eq!(session.channel_id(), 77);
        assert!(
            session.group().is_some(),
            "a pending group under the new id"
        );
        assert!(out.is_empty(), "no new key package: {out:?}");
    }

    #[test]
    fn follows_the_group_a_commit_names() {
        let mut dave = Dave::new(1, 2);
        dave.start(1);
        let commit = [&[0, 1, 0, 1, 8][..], &77u64.to_be_bytes(), &[0; 40]].concat();
        dave.handle(Event::from(
            serenity_voice_model::payload::DaveMlsAnnounceCommitTransition {
                transition_id: 3,
                commit_message: commit,
            },
        ));
        assert_eq!(dave.session.as_ref().unwrap().channel_id(), 77);
    }

    #[test]
    fn answers_transitions() {
        let mut dave = Dave::new(1, 2);
        dave.start(1);
        let out = dave.handle(Event::from(DavePrepareTransition {
            protocol_version: 0,
            transition_id: 5,
        }));
        assert!(
            matches!(out.as_slice(), [Out::Json(Event::DaveTransitionReady(ready))] if ready.transition_id == 5)
        );
        dave.handle(Event::from(DaveExecuteTransition { transition_id: 5 }));
        assert_eq!(dave.version, 0);
    }
}
