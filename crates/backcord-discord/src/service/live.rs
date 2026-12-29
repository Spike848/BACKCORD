//! The message events BACKCORD passes on live, from the gateway's dispatches.

use std::sync::{Arc, RwLock};

use serde_json::Value;

use super::{Live, SettingsList};
use crate::{
    event::Event,
    message::{self, Message, Names},
    ready::PRIVATE,
};

/// Whether an audit log's entry is one Moderator Board lists: a kick, a ban,
/// a timeout given or ended, or something AutoMod did.
fn moderated(entry: &Value) -> bool {
    match entry["action_type"].as_u64() {
        Some(20 | 22 | 143..=145) => true,
        Some(24) => entry["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|change| change["key"] == "communication_disabled_until"),
        _ => false,
    }
}

/// The live message events in one gateway event, learning the names it carries.
/// `message` is the message a MESSAGE_CREATE or MESSAGE_UPDATE carries,
/// parsed once by the caller. `session` is this gateway session's, which
/// tells this account's voice states from its other clients'.
pub(super) fn live_events(
    me: &str,
    session: Option<&str>,
    names: &RwLock<Names>,
    event: &Event,
    data: &Value,
    message: Option<&Arc<Message>>,
) -> Vec<Live> {
    let channel = || data["channel_id"].as_str().unwrap_or_default().to_owned();
    let reaction = |added: bool| {
        let (key, emoji) = message::emoji(&data["emoji"])?;
        Some(Live::Reaction {
            channel: channel(),
            message: data["message_id"].as_str()?.to_owned(),
            key,
            emoji,
            animated: data["emoji"]["animated"].as_bool().unwrap_or(false),
            me: data["user_id"] == me,
            added,
            burst: (data["type"].as_u64() == Some(1) || data["burst"].as_bool() == Some(true))
                .then(|| message::colors(&data["burst_colors"])),
        })
    };
    // Discord sends an answer's id as a number, but takes either.
    let answer = |value: &Value| value.as_u64().or_else(|| value.as_str()?.parse().ok());
    let vote = |added: bool| {
        Some(Live::Vote {
            channel: channel(),
            message: data["message_id"].as_str()?.to_owned(),
            answer: answer(&data["answer_id"])?,
            me: data["user_id"] == me,
            added,
        })
    };
    match event {
        // This account's interactions, by the nonce it sent them with.
        Event::InteractionCreate => vec![Live::InteractionCreated {
            nonce: data["nonce"].as_str().unwrap_or_default().to_owned(),
            id: data["id"].as_str().unwrap_or_default().to_owned(),
        }],
        Event::InteractionModalCreate => vec![Live::InteractionModal(data.clone())],
        Event::InteractionIframeModalCreate => vec![Live::InteractionPage(data.clone())],
        Event::InteractionFailure => vec![Live::InteractionFailure {
            nonce: data["nonce"].as_str().unwrap_or_default().to_owned(),
            reason: data["reason_code"].as_u64().unwrap_or_default(),
        }],
        Event::InteractionSuccess => vec![Live::InteractionSuccess {
            nonce: data["nonce"].as_str().unwrap_or_default().to_owned(),
        }],
        Event::ApplicationCommandAutocompleteResponse => vec![Live::AutocompleteChoices {
            nonce: data["nonce"].as_str().unwrap_or_default().to_owned(),
            choices: data["choices"].clone(),
        }],
        // Discord's client leaves its indexes be on
        // APPLICATION_COMMAND_PERMISSIONS_UPDATE, until the next of these or
        // the next session.
        Event::GuildApplicationCommandIndexUpdate => data["guild_id"]
            .as_str()
            .map(|guild| {
                Live::CommandIndexStale(crate::commands::Stale::Guild {
                    guild: guild.to_owned(),
                    version: data["version"].as_str().map(str::to_owned),
                })
            })
            .into_iter()
            .collect(),
        Event::UserApplicationUpdate | Event::UserApplicationRemove => {
            vec![Live::CommandIndexStale(crate::commands::Stale::User)]
        }
        // Few and small: an open page of the server's settings follows it.
        Event::GuildUpdate => data["id"]
            .as_str()
            .map(|guild| Live::ServerSettings {
                guild: guild.to_owned(),
                settings: Box::new(crate::server_settings::parse_guild(data)),
            })
            .into_iter()
            .collect(),
        Event::GuildRoleCreate | Event::GuildRoleUpdate => data["guild_id"]
            .as_str()
            .zip(crate::server_settings::parse_role(&data["role"]))
            .map(|(guild, role)| Live::ServerRole {
                guild: guild.to_owned(),
                role: Box::new(role),
            })
            .into_iter()
            .collect(),
        Event::GuildRoleDelete => data["guild_id"]
            .as_str()
            .zip(data["role_id"].as_str())
            .map(|(guild, role)| Live::ServerRoleDeleted {
                guild: guild.to_owned(),
                role: role.to_owned(),
            })
            .into_iter()
            .collect(),
        Event::WebhooksUpdate => data["guild_id"]
            .as_str()
            .map(|guild| Live::SettingsListStale {
                guild: guild.to_owned(),
                list: SettingsList::Webhooks,
            })
            .into_iter()
            .collect(),
        Event::GuildAuditLogEntryCreate => data["guild_id"]
            .as_str()
            .zip(match data["action_type"].as_u64() {
                Some(40..=42) => Some(SettingsList::Invites),
                Some(140..=142) => Some(SettingsList::AutoMod),
                _ => None,
            })
            .map(|(guild, list)| Live::SettingsListStale {
                guild: guild.to_owned(),
                list,
            })
            .or_else(|| {
                moderated(data).then(|| Live::ServerModerated {
                    guild: data["guild_id"].as_str().unwrap_or_default().to_owned(),
                    entry: Box::new(data.clone()),
                })
            })
            .into_iter()
            .collect(),
        Event::GuildMemberAdd => data["guild_id"]
            .as_str()
            .zip(data["user"]["id"].as_str())
            .filter(|(_, user)| *user != me)
            .map(|(guild, user)| {
                let named = |key: &str| data["user"][key].as_str().filter(|name| !name.is_empty());
                Live::ServerMemberJoined {
                    guild: guild.to_owned(),
                    user: user.to_owned(),
                    name: named("global_name")
                        .or_else(|| named("username"))
                        .unwrap_or(user)
                        .to_owned(),
                    joined: data["joined_at"]
                        .as_str()
                        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                        .and_then(|at| u64::try_from(at.timestamp_millis()).ok())
                        .unwrap_or_default(),
                }
            })
            .into_iter()
            .collect(),
        Event::ThreadDelete => data["guild_id"]
            .as_str()
            .zip(data["id"].as_str())
            .map(|(guild, thread)| Live::ThreadDeleted {
                guild: guild.to_owned(),
                thread: thread.to_owned(),
            })
            .into_iter()
            .collect(),
        Event::GuildStickersUpdate => data["guild_id"]
            .as_str()
            .map(|guild| Live::ServerStickers {
                guild: guild.to_owned(),
                stickers: data["stickers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(crate::server_settings::parse_sticker)
                    .collect(),
            })
            .into_iter()
            .collect(),
        Event::SoundboardSounds | Event::GuildSoundboardSoundsUpdate => data["guild_id"]
            .as_str()
            .map(|guild| Live::SoundboardSounds {
                guild: guild.to_owned(),
                sounds: crate::soundboard::parse_all(&data["soundboard_sounds"]),
            })
            .into_iter()
            .collect(),
        Event::GuildSoundboardSoundCreate | Event::GuildSoundboardSoundUpdate => {
            crate::soundboard::parse(data)
                .map(Live::SoundboardSound)
                .into_iter()
                .collect()
        }
        Event::GuildSoundboardSoundDelete => data["guild_id"]
            .as_str()
            .zip(data["sound_id"].as_str())
            .map(|(guild, sound)| Live::SoundboardSoundDeleted {
                guild: guild.to_owned(),
                sound: sound.to_owned(),
            })
            .into_iter()
            .collect(),
        Event::VoiceChannelEffectSend => crate::soundboard::played(data)
            .map(Live::SoundPlayed)
            .into_iter()
            .chain(crate::soundboard::reacted(data).map(Live::VoiceEffect))
            .collect(),
        Event::GuildMemberRemove => data["guild_id"]
            .as_str()
            .zip(data["user"]["id"].as_str())
            .filter(|(_, user)| *user != me)
            .map(|(guild, user)| Live::ServerMemberLeft {
                guild: guild.to_owned(),
                user: user.to_owned(),
            })
            .into_iter()
            .collect(),
        Event::GuildBanAdd | Event::GuildBanRemove => data["guild_id"]
            .as_str()
            .zip(crate::server_settings::parse_banned_user(&data["user"]))
            .map(|(guild, user)| Live::ServerBan {
                guild: guild.to_owned(),
                ban: Box::new(crate::server_settings::Ban { user, reason: None }),
                banned: *event == Event::GuildBanAdd,
            })
            .into_iter()
            .collect(),
        // This account's own application, which Discord sends it too, is
        // nothing to review.
        Event::GuildJoinRequestCreate
        | Event::GuildJoinRequestUpdate
        | Event::GuildJoinRequestDelete => {
            let request = &data["request"];
            let id = request["id"].as_str().or_else(|| data["id"].as_str());
            let by = request["user_id"]
                .as_str()
                .or_else(|| data["user_id"].as_str());
            data["guild_id"]
                .as_str()
                .or_else(|| request["guild_id"].as_str())
                .zip(id)
                .filter(|_| by != Some(me))
                .map(|(guild, id)| Live::ServerJoinRequest {
                    guild: guild.to_owned(),
                    id: id.to_owned(),
                    status: data["status"]
                        .as_str()
                        .or_else(|| request["application_status"].as_str())
                        .map(str::to_owned),
                    request: super::JoinRequest::of(request).map(Box::new),
                    created: *event == Event::GuildJoinRequestCreate,
                })
                .into_iter()
                .collect()
        }
        Event::MessageCreate | Event::MessageUpdate => {
            let Some(message) = message.cloned() else {
                return vec![];
            };
            names
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .learn_message(data["guild_id"].as_str(), data);
            vec![if *event == Event::MessageCreate {
                Live::Created(message)
            } else {
                Live::Updated(message)
            }]
        }
        Event::MessageDelete => data["id"]
            .as_str()
            .map(|id| Live::Deleted {
                channel: channel(),
                id: id.to_owned(),
            })
            .into_iter()
            .collect(),
        Event::MessageDeleteBulk => data["ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| Live::Deleted {
                channel: channel(),
                id: id.to_owned(),
            })
            .collect(),
        Event::MessageReactionAdd => reaction(true).into_iter().collect(),
        // One reaction added for each person listed under each emoji.
        Event::MessageReactionAddMany => {
            let Some(message) = data["message_id"].as_str() else {
                return vec![];
            };
            data["reactions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|reaction| Some((message::emoji(&reaction["emoji"])?, reaction)))
                .flat_map(|((key, emoji), reaction)| {
                    let animated = reaction["emoji"]["animated"].as_bool().unwrap_or(false);
                    let users = reaction["users"].as_array().into_iter().flatten();
                    users.map(move |user| Live::Reaction {
                        channel: channel(),
                        message: message.to_owned(),
                        key: key.clone(),
                        emoji: emoji.clone(),
                        animated,
                        me: *user == me,
                        added: true,
                        burst: None,
                    })
                })
                .collect()
        }
        Event::MessageReactionRemove => reaction(false).into_iter().collect(),
        Event::MessagePollVoteAdd => vote(true).into_iter().collect(),
        Event::MessagePollVoteRemove => vote(false).into_iter().collect(),
        // One vote for each person listed under each answer.
        Event::MessagePollVoteAddMany => {
            let Some(message) = data["message_id"].as_str() else {
                return vec![];
            };
            data["votes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|vote| Some((answer(&vote["answer_id"])?, vote)))
                .flat_map(|(answer, vote)| {
                    let users = vote["users"].as_array().into_iter().flatten();
                    users.map(move |user| Live::Vote {
                        channel: channel(),
                        message: message.to_owned(),
                        answer,
                        me: *user == me,
                        added: true,
                    })
                })
                .collect()
        }
        Event::MessageReactionRemoveAll | Event::MessageReactionRemoveEmoji => data["message_id"]
            .as_str()
            .map(|message| Live::ReactionsCleared {
                channel: channel(),
                message: message.to_owned(),
                emoji: message::emoji(&data["emoji"]).map(|(_, emoji)| emoji),
            })
            .into_iter()
            .collect(),
        Event::TypingStart => {
            let Some(user) = data["user_id"].as_str().filter(|user| *user != me) else {
                return vec![];
            };
            let guild = data["guild_id"].as_str();
            let mut names = names
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(guild) = guild
                && data["member"].is_object()
            {
                names.learn_member(guild, &data["member"]);
            }
            let name = guild
                .and_then(|guild| names.name(guild, user))
                .or_else(|| names.user_name(user))
                .unwrap_or("Someone")
                .to_owned();
            vec![Live::Typing {
                guild: guild.map(str::to_owned),
                channel: channel(),
                user: user.to_owned(),
                name,
                style: crate::typing_style::TypingStyle::parse(&data["typing_indicator_style"]),
            }]
        }
        Event::VoiceStateUpdate if data["user_id"] == me => {
            let here = session.is_none_or(|session| data["session_id"] == session);
            match (data["guild_id"].as_str(), data["channel_id"].as_str()) {
                (_, Some(_)) if !here => vec![Live::VoiceElsewhere {
                    guild: data["guild_id"].as_str().unwrap_or(PRIVATE).to_owned(),
                }],
                (Some(guild), Some(channel)) => vec![Live::VoiceChannel {
                    guild: guild.to_owned(),
                    channel: channel.to_owned(),
                }],
                (Some(guild), None) if here => vec![Live::VoiceLeft {
                    guild: guild.to_owned(),
                }],
                _ => vec![],
            }
        }
        // Answers to the member requests history makes.
        Event::GuildMembersChunk => vec![Live::Names],
        // Bookmarks and reminders, made or taken away here or elsewhere.
        Event::SavedMessageCreate if data["save_data"].is_object() => {
            vec![Live::SavedMessage(data.clone())]
        }
        Event::SavedMessageDelete => data["message_id"]
            .as_str()
            .map(|message| Live::SavedMessageDeleted {
                channel: channel(),
                message: message.to_owned(),
            })
            .into_iter()
            .collect(),
        // The favourite GIFs, sounds and emoji, and the places and emoji
        // used, changed here or by another client.
        Event::UserSettingsProtoUpdate if data["settings"]["type"] == 2 => {
            let proto = data["settings"]["proto"].as_str().unwrap_or_default();
            let favorites = crate::gifs::read_favorites(proto).map(Live::FavoriteGifs);
            let places = crate::frecency::read_places(proto).map(Live::PlacesUsed);
            let sounds = crate::soundboard::read_favorites(proto).map(Live::FavoriteSounds);
            let played = crate::soundboard::read_played(proto).map(Live::PlayedSounds);
            let emojis = crate::frecency::read_emojis(proto).map(Live::Emojis);
            let commands = crate::frecency::read_commands(proto).map(Live::CommandsUsed);
            favorites
                .into_iter()
                .chain(places)
                .chain(commands)
                .chain(sounds)
                .chain(played)
                .chain(emojis)
                .collect()
        }
        Event::StreamCreate | Event::StreamUpdate => data["stream_key"]
            .as_str()
            .map(|key| Live::StreamUpdated {
                stream_key: key.to_owned(),
                viewers: data["viewer_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                paused: data["paused"].as_bool().unwrap_or(false),
            })
            .into_iter()
            .collect(),
        Event::FriendSuggestionCreate => super::own_people::parse_suggestion(data)
            .map(|person| Live::FriendSuggested(Box::new(person)))
            .into_iter()
            .collect(),
        Event::FriendSuggestionDelete => data["suggested_user_id"]
            .as_str()
            .map(|user| Live::FriendSuggestionGone(user.to_owned()))
            .into_iter()
            .collect(),
        Event::QuestsUserStatusUpdate if data["user_status"].is_object() => {
            vec![Live::QuestStatus(std::sync::Arc::new(
                data["user_status"].clone(),
            ))]
        }
        Event::QuestsUserCompletionUpdate => vec![Live::QuestsBlocked(
            data["quest_enrollment_blocked_until"]
                .as_str()
                .map(str::to_owned),
        )],
        Event::BoostSlotCreate
        | Event::BoostSlotUpdate
        | Event::BoostSlotDelete
        | Event::UserSubscriptionsUpdate => vec![Live::BoostsChanged],
        Event::GuildPowerupEntitlementsCreate | Event::GuildPowerupEntitlementsDelete => {
            data["guild_id"]
                .as_str()
                .map(|guild| Live::PowerUpsChanged(guild.to_owned()))
                .into_iter()
                .collect()
        }
        Event::StreamDelete => data["stream_key"]
            .as_str()
            .map(|key| Live::StreamEnded {
                stream_key: key.to_owned(),
                reason: data["reason"].as_str().map(str::to_owned),
            })
            .into_iter()
            .collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Up to `LIVE_BACKLOG` events wait for the slowest listener, in slots of
    /// one size, and each listener gets a copy: a message in them is shared.
    #[test]
    fn an_event_takes_little_room_whatever_it_carries() {
        let size = size_of::<Live>();
        assert!(
            size <= 256,
            "{size} bytes, {} a message",
            size_of::<Message>()
        );
    }

    #[test]
    fn a_change_to_the_boosts_passes_on_whose_it_is() {
        let names = RwLock::default();
        let live = |event: Event, data: Value| live_events("1", None, &names, &event, &data, None);
        for event in [
            Event::BoostSlotCreate,
            Event::BoostSlotUpdate,
            Event::BoostSlotDelete,
            Event::UserSubscriptionsUpdate,
        ] {
            assert!(matches!(&live(event, json!({}))[..], [Live::BoostsChanged]));
        }
        for event in [
            Event::GuildPowerupEntitlementsCreate,
            Event::GuildPowerupEntitlementsDelete,
        ] {
            let data = json!({"guild_id": "10", "entitlements": [{"id": "9"}]});
            assert!(matches!(
                &live(event.clone(), data)[..],
                [Live::PowerUpsChanged(guild)] if guild == "10"
            ));
            assert!(live(event, json!({"entitlements": []})).is_empty());
        }
    }

    #[test]
    fn a_settings_list_changed_elsewhere_passes_on_by_its_kind() {
        let names = RwLock::default();
        let stale = |event: Event, data: Value| {
            let live = live_events("1", None, &names, &event, &data, None);
            match &live[..] {
                [] => None,
                [Live::SettingsListStale { guild, list }] => {
                    assert_eq!(guild, "10");
                    Some(*list)
                }
                other => panic!("{} events", other.len()),
            }
        };
        let hooks = json!({"guild_id": "10", "channel_id": "11"});
        assert_eq!(
            stale(Event::WebhooksUpdate, hooks),
            Some(SettingsList::Webhooks)
        );
        let entry = |action: u64| {
            let entry = json!({"guild_id": "10", "id": "7", "action_type": action});
            stale(Event::GuildAuditLogEntryCreate, entry)
        };
        assert_eq!(entry(42), Some(SettingsList::Invites));
        assert_eq!(entry(141), Some(SettingsList::AutoMod));
        // A role made is in no list of these.
        assert_eq!(entry(30), None);
    }

    #[test]
    fn what_moderators_and_automod_do_passes_on_whole_and_a_nickname_doesnt() {
        let names = RwLock::default();
        let live = |action: u64, key: &str| {
            let entry = json!({"guild_id": "10", "id": "7", "action_type": action,
                               "changes": [{"key": key, "new_value": "x"}]});
            let event = Event::GuildAuditLogEntryCreate;
            live_events("1", None, &names, &event, &entry, None)
        };
        for (action, key) in [
            (20, ""),
            (22, ""),
            (24, "communication_disabled_until"),
            (143, ""),
            (145, ""),
        ] {
            assert!(
                matches!(
                    &live(action, key)[..],
                    [Live::ServerModerated { guild, entry }]
                        if guild == "10" && entry["action_type"] == action
                ),
                "{action}"
            );
        }
        assert!(live(24, "nick").is_empty());
        assert!(live(10, "").is_empty());
    }

    #[test]
    fn someone_joining_a_server_passes_on_but_not_this_account() {
        let names = RwLock::default();
        let joins = |user: &str| {
            let data = json!({"guild_id": "10", "joined_at": "2026-12-29T10:00:00.500000+00:00",
                              "user": {"id": user, "username": "bob", "global_name": null}});
            live_events("1", None, &names, &Event::GuildMemberAdd, &data, None)
        };
        assert!(matches!(
            &joins("2")[..],
            [Live::ServerMemberJoined { guild, user, name, joined }]
                if guild == "10" && user == "2" && name == "bob" && joined % 1000 == 500
        ));
        assert!(joins("1").is_empty());
    }

    #[test]
    fn a_deleted_thread_passes_on_by_its_server_and_id() {
        let names = RwLock::default();
        let gone = json!({"id": "30", "guild_id": "10", "parent_id": "11", "type": 11});
        let live = live_events("1", None, &names, &Event::ThreadDelete, &gone, None);
        assert!(matches!(
            &live[..],
            [Live::ThreadDeleted { guild, thread }] if guild == "10" && thread == "30"
        ));
    }

    #[test]
    fn someone_leaving_a_server_passes_on_but_not_this_account() {
        let names = RwLock::default();
        let gone = json!({"guild_id": "10", "user": {"id": "2", "username": "bob"}});
        let live = live_events("1", None, &names, &Event::GuildMemberRemove, &gone, None);
        assert!(matches!(
            &live[..],
            [Live::ServerMemberLeft { guild, user }] if guild == "10" && user == "2"
        ));
        // This account leaving goes with GUILD_DELETE.
        let own = json!({"guild_id": "10", "user": {"id": "1"}});
        assert!(live_events("1", None, &names, &Event::GuildMemberRemove, &own, None).is_empty());
    }

    #[test]
    fn applications_to_a_server_pass_on_but_not_ones_own() {
        let names = RwLock::default();
        let made = |user: &str| {
            json!({"guild_id": "10", "status": "SUBMITTED",
                   "request": {"id": "7", "user_id": user, "application_status": "SUBMITTED",
                               "user": {"id": user, "username": "frank"}}})
        };
        let on = |event: Event, data: &Value| live_events("1", None, &names, &event, data, None);
        assert!(matches!(
            &on(Event::GuildJoinRequestCreate, &made("2"))[..],
            [Live::ServerJoinRequest { guild, id, status: Some(status), request: Some(request), created: true }]
                if guild == "10" && id == "7" && status == "SUBMITTED" && request.username == "frank"
        ));
        assert!(on(Event::GuildJoinRequestCreate, &made("1")).is_empty());
        let gone = json!({"guild_id": "10", "id": "7", "user_id": "2"});
        assert!(matches!(
            &on(Event::GuildJoinRequestDelete, &gone)[..],
            [Live::ServerJoinRequest { id, status: None, request: None, created: false, .. }]
                if id == "7"
        ));
    }

    #[test]
    fn saved_messages_made_and_taken_away_pass_on() {
        let names = RwLock::default();
        let saved = json!({
            "message": null,
            "save_data": {"channel_id": "10", "message_id": "20", "due_at": "2026-12-03T10:00:00Z"},
        });
        let made = live_events("1", None, &names, &Event::SavedMessageCreate, &saved, None);
        assert!(matches!(&made[..], [Live::SavedMessage(data)] if data == &saved));
        let gone = json!({"channel_id": "10", "message_id": "20"});
        let taken = live_events("1", None, &names, &Event::SavedMessageDelete, &gone, None);
        assert!(matches!(
            &taken[..],
            [Live::SavedMessageDeleted { channel, message }] if channel == "10" && message == "20"
        ));
    }

    #[test]
    fn a_super_reaction_brings_its_colours() {
        let data = json!({
            "channel_id": "10", "message_id": "20", "user_id": "2", "type": 1,
            "burst": true, "burst_colors": ["#f0ca59"],
            "emoji": {"id": null, "name": "🎉"},
        });
        let names = RwLock::default();
        let live = live_events("3", None, &names, &Event::MessageReactionAdd, &data, None);
        assert!(matches!(
            &live[..],
            [Live::Reaction { burst: Some(colors), added: true, me: false, .. }] if colors == &["#f0ca59"]
        ));
        let plain = json!({"channel_id": "10", "message_id": "20", "user_id": "2", "type": 0,
            "emoji": {"id": null, "name": "🎉"}});
        let live = live_events(
            "3",
            None,
            &names,
            &Event::MessageReactionRemove,
            &plain,
            None,
        );
        assert!(matches!(
            &live[..],
            [Live::Reaction {
                burst: None,
                added: false,
                ..
            }]
        ));
    }

    #[test]
    fn a_burst_of_reactions_adds_one_for_each_person() {
        let data = json!({
            "channel_id": "10",
            "message_id": "20",
            "guild_id": "1",
            "reactions": [
                {"users": ["2", "3"], "emoji": {"id": null, "name": "🎉"}},
                {"users": ["4"], "emoji": {"id": "5", "name": "party"}},
            ],
        });
        let names = RwLock::default();
        let added: Vec<_> = live_events(
            "3",
            None,
            &names,
            &Event::MessageReactionAddMany,
            &data,
            None,
        )
        .into_iter()
        .map(|live| match live {
            Live::Reaction {
                channel,
                message,
                key,
                me,
                added: true,
                ..
            } => (channel, message, key, me),
            other => panic!("not an added reaction: {other:?}"),
        })
        .collect();
        let reaction = |key: &str, me| ("10".to_owned(), "20".to_owned(), key.to_owned(), me);
        assert_eq!(
            added,
            [
                reaction("🎉", false),
                reaction("🎉", true),
                reaction(":party:", false)
            ]
        );
    }

    #[test]
    fn votes_come_one_for_each_person_and_answer() {
        let names = RwLock::default();
        let votes = |event: Event, data: Value| -> Vec<_> {
            live_events("3", None, &names, &event, &data, None)
                .into_iter()
                .map(|live| match live {
                    Live::Vote {
                        channel,
                        message,
                        answer,
                        me,
                        added,
                    } => (channel, message, answer, me, added),
                    other => panic!("not a vote: {other:?}"),
                })
                .collect()
        };
        let vote = |answer, me, added| ("10".to_owned(), "20".to_owned(), answer, me, added);
        assert_eq!(
            votes(
                Event::MessagePollVoteAdd,
                json!({"channel_id": "10", "message_id": "20", "user_id": "3", "answer_id": 2}),
            ),
            [vote(2, true, true)]
        );
        assert_eq!(
            votes(
                Event::MessagePollVoteRemove,
                json!({"channel_id": "10", "message_id": "20", "user_id": "4", "answer_id": "1"}),
            ),
            [vote(1, false, false)]
        );
        assert_eq!(
            votes(
                Event::MessagePollVoteAddMany,
                json!({"channel_id": "10", "message_id": "20", "votes": [
                    {"answer_id": 1, "users": ["2", "3"]},
                    {"answer_id": 4, "users": ["5"]},
                ]}),
            ),
            [
                vote(1, false, true),
                vote(1, true, true),
                vote(4, false, true)
            ]
        );
    }
}
