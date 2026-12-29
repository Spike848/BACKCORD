//! The gateway's dispatched events by name, parsed once as they arrive so
//! the rest of the crate matches on [`Event`] rather than on strings.

/// Declares [`Event`] from each event's variant and Discord's name for it.
macro_rules! events {
    ($($(#[$doc:meta])* $variant:ident = $name:literal,)*) => {
        /// A dispatched event's name: one BACKCORD acts on, or another.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Event {
            $($(#[$doc])* $variant,)*
            /// One BACKCORD doesn't act on, by Discord's name.
            Other(String),
        }

        impl Event {
            /// The event Discord names `name`.
            pub fn parse(name: &str) -> Self {
                match name {
                    $($name => Self::$variant,)*
                    other => Self::Other(other.to_owned()),
                }
            }

            /// Discord's name for the event.
            pub fn name(&self) -> &str {
                match self {
                    $(Self::$variant => $name,)*
                    Self::Other(name) => name,
                }
            }
        }
    };
}

events! {
    Ready = "READY",
    Resumed = "RESUMED",
    /// What READY left out to be smaller: DMs, presences, voice states.
    ReadySupplemental = "READY_SUPPLEMENTAL",
    MessageCreate = "MESSAGE_CREATE",
    /// This account's interactions, by their nonce: Discord passed one to
    /// its app, the app answered, or it failed.
    InteractionCreate = "INTERACTION_CREATE",
    InteractionSuccess = "INTERACTION_SUCCESS",
    InteractionFailure = "INTERACTION_FAILURE",
    /// An app answered an interaction with a form, or with a web page.
    InteractionModalCreate = "INTERACTION_MODAL_CREATE",
    InteractionIframeModalCreate = "INTERACTION_IFRAME_MODAL_CREATE",
    /// An app's choices for an option being typed in a command.
    ApplicationCommandAutocompleteResponse = "APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE",
    /// A server's command index changed.
    GuildApplicationCommandIndexUpdate = "GUILD_APPLICATION_COMMAND_INDEX_UPDATE",
    /// An app this account installed for itself changed, or went: its own
    /// command index did.
    UserApplicationUpdate = "USER_APPLICATION_UPDATE",
    UserApplicationRemove = "USER_APPLICATION_REMOVE",
    MessageUpdate = "MESSAGE_UPDATE",
    MessageDelete = "MESSAGE_DELETE",
    MessageDeleteBulk = "MESSAGE_DELETE_BULK",
    /// This account read a channel, here or on another device.
    MessageAck = "MESSAGE_ACK",
    MessageReactionAdd = "MESSAGE_REACTION_ADD",
    /// Reactions several people added within moments, in one event: the
    /// web client's capabilities, which BACKCORD sends, ask for these in
    /// place of a MESSAGE_REACTION_ADD each.
    MessageReactionAddMany = "MESSAGE_REACTION_ADD_MANY",
    MessageReactionRemove = "MESSAGE_REACTION_REMOVE",
    MessageReactionRemoveAll = "MESSAGE_REACTION_REMOVE_ALL",
    MessageReactionRemoveEmoji = "MESSAGE_REACTION_REMOVE_EMOJI",
    MessagePollVoteAdd = "MESSAGE_POLL_VOTE_ADD",
    /// Votes several people cast within moments, as with reactions.
    MessagePollVoteAddMany = "MESSAGE_POLL_VOTE_ADD_MANY",
    MessagePollVoteRemove = "MESSAGE_POLL_VOTE_REMOVE",
    TypingStart = "TYPING_START",
    GuildCreate = "GUILD_CREATE",
    GuildUpdate = "GUILD_UPDATE",
    GuildDelete = "GUILD_DELETE",
    /// Someone joined a server. With `member_updates` in a server's
    /// subscription Discord sends it for everyone, else only for this account.
    GuildMemberAdd = "GUILD_MEMBER_ADD",
    GuildMemberUpdate = "GUILD_MEMBER_UPDATE",
    /// Someone left a server, or was kicked or banned from it.
    GuildMemberRemove = "GUILD_MEMBER_REMOVE",
    /// Members BACKCORD asked for, by id or by a search.
    GuildMembersChunk = "GUILD_MEMBERS_CHUNK",
    /// Discord refused a gateway command for being sent too often.
    RateLimited = "RATE_LIMITED",
    /// The member list of a channel BACKCORD subscribed to.
    GuildMemberListUpdate = "GUILD_MEMBER_LIST_UPDATE",
    /// Someone was banned from a server, or unbanned.
    GuildBanAdd = "GUILD_BAN_ADD",
    GuildBanRemove = "GUILD_BAN_REMOVE",
    /// An application to join a server made, reviewed or taken back.
    GuildJoinRequestCreate = "GUILD_JOIN_REQUEST_CREATE",
    GuildJoinRequestUpdate = "GUILD_JOIN_REQUEST_UPDATE",
    GuildJoinRequestDelete = "GUILD_JOIN_REQUEST_DELETE",
    GuildRoleCreate = "GUILD_ROLE_CREATE",
    GuildRoleUpdate = "GUILD_ROLE_UPDATE",
    GuildRoleDelete = "GUILD_ROLE_DELETE",
    GuildEmojisUpdate = "GUILD_EMOJIS_UPDATE",
    /// A channel's webhook was made, changed or deleted.
    WebhooksUpdate = "WEBHOOKS_UPDATE",
    /// Something was done in a server whose audit log this account may see.
    GuildAuditLogEntryCreate = "GUILD_AUDIT_LOG_ENTRY_CREATE",
    /// This account's note on someone changed.
    UserNoteUpdate = "USER_NOTE_UPDATE",
    /// A message was bookmarked or given a reminder, or its save taken away.
    SavedMessageCreate = "SAVED_MESSAGE_CREATE",
    SavedMessageDelete = "SAVED_MESSAGE_DELETE",
    /// The Activity panel's feed has something new to fetch.
    ContentInventoryInboxStale = "CONTENT_INVENTORY_INBOX_STALE",
    /// A server's scheduled event, which its header counts.
    GuildScheduledEventCreate = "GUILD_SCHEDULED_EVENT_CREATE",
    GuildScheduledEventUpdate = "GUILD_SCHEDULED_EVENT_UPDATE",
    GuildScheduledEventDelete = "GUILD_SCHEDULED_EVENT_DELETE",
    /// Someone became interested in a scheduled event, or stopped being.
    GuildScheduledEventUserAdd = "GUILD_SCHEDULED_EVENT_USER_ADD",
    GuildScheduledEventUserRemove = "GUILD_SCHEDULED_EVENT_USER_REMOVE",
    /// One occurrence of a recurring event changed or skipped, or back as
    /// the series has it.
    GuildScheduledEventExceptionCreate = "GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE",
    GuildScheduledEventExceptionUpdate = "GUILD_SCHEDULED_EVENT_EXCEPTION_UPDATE",
    GuildScheduledEventExceptionDelete = "GUILD_SCHEDULED_EVENT_EXCEPTION_DELETE",
    GuildStickersUpdate = "GUILD_STICKERS_UPDATE",
    ChannelCreate = "CHANNEL_CREATE",
    ChannelUpdate = "CHANNEL_UPDATE",
    ChannelDelete = "CHANNEL_DELETE",
    /// Threads: one made, or that this account joined or was added to.
    ThreadCreate = "THREAD_CREATE",
    ThreadUpdate = "THREAD_UPDATE",
    ThreadDelete = "THREAD_DELETE",
    /// A channel's active threads, when this account comes to see it.
    ThreadListSync = "THREAD_LIST_SYNC",
    /// This account's membership of a thread changed: its settings there.
    ThreadMemberUpdate = "THREAD_MEMBER_UPDATE",
    /// Someone joined or left a thread, this account among them.
    ThreadMembersUpdate = "THREAD_MEMBERS_UPDATE",
    ChannelRecipientAdd = "CHANNEL_RECIPIENT_ADD",
    ChannelRecipientRemove = "CHANNEL_RECIPIENT_REMOVE",
    VoiceStateUpdate = "VOICE_STATE_UPDATE",
    /// Several voice states at once: see `voice_batch.rs`.
    VoiceStateUpdateBatch = "VOICE_STATE_UPDATE_BATCH",
    StageInstanceCreate = "STAGE_INSTANCE_CREATE",
    StageInstanceUpdate = "STAGE_INSTANCE_UPDATE",
    StageInstanceDelete = "STAGE_INSTANCE_DELETE",
    VoiceServerUpdate = "VOICE_SERVER_UPDATE",
    /// Calls in DMs and group DMs.
    CallCreate = "CALL_CREATE",
    CallUpdate = "CALL_UPDATE",
    CallDelete = "CALL_DELETE",
    /// Go Live streams this account shares or watches.
    StreamCreate = "STREAM_CREATE",
    StreamUpdate = "STREAM_UPDATE",
    StreamDelete = "STREAM_DELETE",
    StreamServerUpdate = "STREAM_SERVER_UPDATE",
    /// Someone sent a soundboard sound or an emoji into this account's call.
    VoiceChannelEffectSend = "VOICE_CHANNEL_EFFECT_SEND",
    /// A voice channel's session started, as its first person joined, or
    /// ended, as its last left.
    VoiceChannelStartTimeUpdate = "VOICE_CHANNEL_START_TIME_UPDATE",
    /// A voice channel's status, the line under its name, changed: `id`,
    /// `guild_id` and `status`, which is null or empty once cleared.
    VoiceChannelStatusUpdate = "VOICE_CHANNEL_STATUS_UPDATE",
    /// An Activity in a voice channel or call started, changed who is in
    /// it, or ended: an embedded activity instance.
    EmbeddedActivityUpdateV2 = "EMBEDDED_ACTIVITY_UPDATE_V2",
    /// A server's channels' extra fields, asked for with op 43.
    ChannelInfo = "CHANNEL_INFO",
    /// A server's soundboard sounds, asked for with op 31.
    SoundboardSounds = "SOUNDBOARD_SOUNDS",
    GuildSoundboardSoundCreate = "GUILD_SOUNDBOARD_SOUND_CREATE",
    GuildSoundboardSoundUpdate = "GUILD_SOUNDBOARD_SOUND_UPDATE",
    GuildSoundboardSoundDelete = "GUILD_SOUNDBOARD_SOUND_DELETE",
    GuildSoundboardSoundsUpdate = "GUILD_SOUNDBOARD_SOUNDS_UPDATE",
    /// This account's sessions on every device, and what each shows it doing.
    SessionsReplace = "SESSIONS_REPLACE",
    RelationshipAdd = "RELATIONSHIP_ADD",
    RelationshipUpdate = "RELATIONSHIP_UPDATE",
    RelationshipRemove = "RELATIONSHIP_REMOVE",
    PresenceUpdate = "PRESENCE_UPDATE",
    /// Large servers' voice states, channels and members until subscribed.
    PassiveUpdateV1 = "PASSIVE_UPDATE_V1",
    PassiveUpdateV2 = "PASSIVE_UPDATE_V2",
    /// The answer to op 30: the ids a server's channels, roles, emoji and
    /// stickers have, for those whose hash didn't match.
    DeletedEntityIds = "DELETED_ENTITY_IDS",
    UserUpdate = "USER_UPDATE",
    /// What Discord asks of this account before it may go on, or null once
    /// it's done (`required_action`).
    UserRequiredActionUpdate = "USER_REQUIRED_ACTION_UPDATE",
    /// The account's settings, in protobuf.
    UserSettingsProtoUpdate = "USER_SETTINGS_PROTO_UPDATE",
    /// Notification settings, per server or for DMs.
    UserGuildSettingsUpdate = "USER_GUILD_SETTINGS_UPDATE",
    /// This account's linked services changed; the event doesn't say how.
    UserConnectionsUpdate = "USER_CONNECTIONS_UPDATE",
    /// This account's progress in a quest changed: `user_status`.
    QuestsUserStatusUpdate = "QUESTS_USER_STATUS_UPDATE",
    /// Discord suggests someone as a friend: the suggestion.
    FriendSuggestionCreate = "FRIEND_SUGGESTION_CREATE",
    /// It no longer does: `suggested_user_id`.
    FriendSuggestionDelete = "FRIEND_SUGGESTION_DELETE",
    /// When this account may accept quests again changed:
    /// `quest_enrollment_blocked_until`.
    QuestsUserCompletionUpdate = "QUESTS_USER_COMPLETION_UPDATE",
    /// Power-ups bought or lost with a server's boosts: `guild_id` and
    /// `entitlements`.
    GuildPowerupEntitlementsCreate = "GUILD_POWERUP_ENTITLEMENTS_CREATE",
    GuildPowerupEntitlementsDelete = "GUILD_POWERUP_ENTITLEMENTS_DELETE",
    /// One of this account's boosts, or a subscription that pays for them,
    /// changed. Only that it did is read: the list is asked for again.
    BoostSlotCreate = "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_CREATE",
    BoostSlotUpdate = "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_UPDATE",
    BoostSlotDelete = "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_DELETE",
    UserSubscriptionsUpdate = "USER_SUBSCRIPTIONS_UPDATE",
}

impl Event {
    /// One of the events about a Go Live stream.
    pub fn is_stream(&self) -> bool {
        matches!(
            self,
            Self::StreamCreate | Self::StreamUpdate | Self::StreamDelete | Self::StreamServerUpdate
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_event_backcord_handles() {
        let handled = [
            ("READY", Event::Ready),
            ("RESUMED", Event::Resumed),
            ("READY_SUPPLEMENTAL", Event::ReadySupplemental),
            ("MESSAGE_CREATE", Event::MessageCreate),
            ("MESSAGE_UPDATE", Event::MessageUpdate),
            ("MESSAGE_DELETE", Event::MessageDelete),
            ("MESSAGE_DELETE_BULK", Event::MessageDeleteBulk),
            ("MESSAGE_ACK", Event::MessageAck),
            ("MESSAGE_REACTION_ADD", Event::MessageReactionAdd),
            ("MESSAGE_REACTION_ADD_MANY", Event::MessageReactionAddMany),
            ("MESSAGE_REACTION_REMOVE", Event::MessageReactionRemove),
            (
                "MESSAGE_REACTION_REMOVE_ALL",
                Event::MessageReactionRemoveAll,
            ),
            (
                "MESSAGE_REACTION_REMOVE_EMOJI",
                Event::MessageReactionRemoveEmoji,
            ),
            ("MESSAGE_POLL_VOTE_ADD", Event::MessagePollVoteAdd),
            ("MESSAGE_POLL_VOTE_ADD_MANY", Event::MessagePollVoteAddMany),
            ("MESSAGE_POLL_VOTE_REMOVE", Event::MessagePollVoteRemove),
            ("TYPING_START", Event::TypingStart),
            ("GUILD_CREATE", Event::GuildCreate),
            ("GUILD_UPDATE", Event::GuildUpdate),
            ("GUILD_DELETE", Event::GuildDelete),
            ("GUILD_MEMBER_ADD", Event::GuildMemberAdd),
            ("GUILD_MEMBER_UPDATE", Event::GuildMemberUpdate),
            ("GUILD_MEMBER_REMOVE", Event::GuildMemberRemove),
            ("GUILD_MEMBERS_CHUNK", Event::GuildMembersChunk),
            ("GUILD_MEMBER_LIST_UPDATE", Event::GuildMemberListUpdate),
            ("GUILD_BAN_ADD", Event::GuildBanAdd),
            ("GUILD_BAN_REMOVE", Event::GuildBanRemove),
            ("GUILD_JOIN_REQUEST_CREATE", Event::GuildJoinRequestCreate),
            ("GUILD_JOIN_REQUEST_UPDATE", Event::GuildJoinRequestUpdate),
            ("GUILD_JOIN_REQUEST_DELETE", Event::GuildJoinRequestDelete),
            ("GUILD_ROLE_CREATE", Event::GuildRoleCreate),
            ("GUILD_ROLE_UPDATE", Event::GuildRoleUpdate),
            ("GUILD_ROLE_DELETE", Event::GuildRoleDelete),
            ("GUILD_EMOJIS_UPDATE", Event::GuildEmojisUpdate),
            ("WEBHOOKS_UPDATE", Event::WebhooksUpdate),
            (
                "GUILD_AUDIT_LOG_ENTRY_CREATE",
                Event::GuildAuditLogEntryCreate,
            ),
            ("USER_NOTE_UPDATE", Event::UserNoteUpdate),
            ("SAVED_MESSAGE_CREATE", Event::SavedMessageCreate),
            ("SAVED_MESSAGE_DELETE", Event::SavedMessageDelete),
            (
                "CONTENT_INVENTORY_INBOX_STALE",
                Event::ContentInventoryInboxStale,
            ),
            (
                "GUILD_SCHEDULED_EVENT_CREATE",
                Event::GuildScheduledEventCreate,
            ),
            (
                "GUILD_SCHEDULED_EVENT_UPDATE",
                Event::GuildScheduledEventUpdate,
            ),
            (
                "GUILD_SCHEDULED_EVENT_DELETE",
                Event::GuildScheduledEventDelete,
            ),
            (
                "GUILD_SCHEDULED_EVENT_USER_ADD",
                Event::GuildScheduledEventUserAdd,
            ),
            (
                "GUILD_SCHEDULED_EVENT_USER_REMOVE",
                Event::GuildScheduledEventUserRemove,
            ),
            (
                "GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE",
                Event::GuildScheduledEventExceptionCreate,
            ),
            (
                "GUILD_SCHEDULED_EVENT_EXCEPTION_UPDATE",
                Event::GuildScheduledEventExceptionUpdate,
            ),
            (
                "GUILD_SCHEDULED_EVENT_EXCEPTION_DELETE",
                Event::GuildScheduledEventExceptionDelete,
            ),
            ("GUILD_STICKERS_UPDATE", Event::GuildStickersUpdate),
            ("CHANNEL_CREATE", Event::ChannelCreate),
            ("CHANNEL_UPDATE", Event::ChannelUpdate),
            ("CHANNEL_DELETE", Event::ChannelDelete),
            ("THREAD_CREATE", Event::ThreadCreate),
            ("THREAD_UPDATE", Event::ThreadUpdate),
            ("THREAD_DELETE", Event::ThreadDelete),
            ("THREAD_LIST_SYNC", Event::ThreadListSync),
            ("THREAD_MEMBER_UPDATE", Event::ThreadMemberUpdate),
            ("THREAD_MEMBERS_UPDATE", Event::ThreadMembersUpdate),
            ("CHANNEL_RECIPIENT_ADD", Event::ChannelRecipientAdd),
            ("CHANNEL_RECIPIENT_REMOVE", Event::ChannelRecipientRemove),
            ("VOICE_STATE_UPDATE", Event::VoiceStateUpdate),
            ("VOICE_STATE_UPDATE_BATCH", Event::VoiceStateUpdateBatch),
            ("STAGE_INSTANCE_CREATE", Event::StageInstanceCreate),
            ("STAGE_INSTANCE_UPDATE", Event::StageInstanceUpdate),
            ("STAGE_INSTANCE_DELETE", Event::StageInstanceDelete),
            ("VOICE_SERVER_UPDATE", Event::VoiceServerUpdate),
            ("CALL_CREATE", Event::CallCreate),
            ("CALL_UPDATE", Event::CallUpdate),
            ("CALL_DELETE", Event::CallDelete),
            ("STREAM_CREATE", Event::StreamCreate),
            ("STREAM_UPDATE", Event::StreamUpdate),
            ("STREAM_DELETE", Event::StreamDelete),
            ("STREAM_SERVER_UPDATE", Event::StreamServerUpdate),
            ("VOICE_CHANNEL_EFFECT_SEND", Event::VoiceChannelEffectSend),
            (
                "VOICE_CHANNEL_START_TIME_UPDATE",
                Event::VoiceChannelStartTimeUpdate,
            ),
            (
                "VOICE_CHANNEL_STATUS_UPDATE",
                Event::VoiceChannelStatusUpdate,
            ),
            (
                "EMBEDDED_ACTIVITY_UPDATE_V2",
                Event::EmbeddedActivityUpdateV2,
            ),
            ("CHANNEL_INFO", Event::ChannelInfo),
            ("SOUNDBOARD_SOUNDS", Event::SoundboardSounds),
            (
                "GUILD_SOUNDBOARD_SOUND_CREATE",
                Event::GuildSoundboardSoundCreate,
            ),
            (
                "GUILD_SOUNDBOARD_SOUND_UPDATE",
                Event::GuildSoundboardSoundUpdate,
            ),
            (
                "GUILD_SOUNDBOARD_SOUND_DELETE",
                Event::GuildSoundboardSoundDelete,
            ),
            (
                "GUILD_SOUNDBOARD_SOUNDS_UPDATE",
                Event::GuildSoundboardSoundsUpdate,
            ),
            ("SESSIONS_REPLACE", Event::SessionsReplace),
            ("RELATIONSHIP_ADD", Event::RelationshipAdd),
            ("RELATIONSHIP_UPDATE", Event::RelationshipUpdate),
            ("RELATIONSHIP_REMOVE", Event::RelationshipRemove),
            ("PRESENCE_UPDATE", Event::PresenceUpdate),
            ("PASSIVE_UPDATE_V1", Event::PassiveUpdateV1),
            ("PASSIVE_UPDATE_V2", Event::PassiveUpdateV2),
            ("DELETED_ENTITY_IDS", Event::DeletedEntityIds),
            ("USER_UPDATE", Event::UserUpdate),
            (
                "USER_REQUIRED_ACTION_UPDATE",
                Event::UserRequiredActionUpdate,
            ),
            ("USER_SETTINGS_PROTO_UPDATE", Event::UserSettingsProtoUpdate),
            ("USER_GUILD_SETTINGS_UPDATE", Event::UserGuildSettingsUpdate),
            ("USER_CONNECTIONS_UPDATE", Event::UserConnectionsUpdate),
            ("QUESTS_USER_STATUS_UPDATE", Event::QuestsUserStatusUpdate),
            ("FRIEND_SUGGESTION_CREATE", Event::FriendSuggestionCreate),
            ("FRIEND_SUGGESTION_DELETE", Event::FriendSuggestionDelete),
            (
                "QUESTS_USER_COMPLETION_UPDATE",
                Event::QuestsUserCompletionUpdate,
            ),
            (
                "GUILD_POWERUP_ENTITLEMENTS_CREATE",
                Event::GuildPowerupEntitlementsCreate,
            ),
            (
                "GUILD_POWERUP_ENTITLEMENTS_DELETE",
                Event::GuildPowerupEntitlementsDelete,
            ),
            (
                "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_CREATE",
                Event::BoostSlotCreate,
            ),
            (
                "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_UPDATE",
                Event::BoostSlotUpdate,
            ),
            (
                "USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_DELETE",
                Event::BoostSlotDelete,
            ),
            ("USER_SUBSCRIPTIONS_UPDATE", Event::UserSubscriptionsUpdate),
        ];
        for (name, event) in handled {
            assert_eq!(Event::parse(name), event, "{name}");
            assert_eq!(event.name(), name);
        }
    }

    #[test]
    fn keeps_other_events_by_name() {
        let other = Event::parse("GUILD_INTEGRATIONS_UPDATE");
        assert_eq!(other, Event::Other("GUILD_INTEGRATIONS_UPDATE".into()));
        assert_eq!(other.name(), "GUILD_INTEGRATIONS_UPDATE");
        assert_eq!(
            Event::parse("message_create"),
            Event::Other("message_create".into()),
            "names match exactly"
        );
        assert_eq!(
            Event::parse(""),
            Event::Other(String::new()),
            "a dispatch without a name"
        );
    }

    #[test]
    fn knows_the_stream_events() {
        let streams = [
            "STREAM_CREATE",
            "STREAM_UPDATE",
            "STREAM_DELETE",
            "STREAM_SERVER_UPDATE",
        ];
        for name in streams {
            assert!(Event::parse(name).is_stream(), "{name}");
        }
        for name in ["VOICE_SERVER_UPDATE", "STREAM_WATCH", "MESSAGE_CREATE"] {
            assert!(!Event::parse(name).is_stream(), "{name}");
        }
    }
}
