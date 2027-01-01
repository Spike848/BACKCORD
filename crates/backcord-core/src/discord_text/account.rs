//! Commands about the account rather than a channel: finding people,
//! profiles, role members, member search, friends, the status, calls
//! ringing, message requests, a channel's pins and search, the messages
//! links lead to, group DMs,
//! notification settings and invites.

use super::{
    channels::SEARCH_PAUSE,
    channels::SharedPreviews,
    commands::NOT_DISCORD,
    render::{
        chat_badges, chat_profile, found_in, hits_in, rendered, wanted_previews, with_previews,
    },
    *,
};
use crate::chat::{
    EventPreview, GiftPreview, InboxMessage, InvitePreview, JoinedServer, MemberChange, Muting,
    NotificationChange, NotifyLevel, OAuthGuild, OAuthPreview, PacedStep, RelationshipChange,
    SearchSort, Searched,
};

/// How many pages of 50 pins a channel fills at most: it holds 250.
const PIN_PAGES: usize = 5;

/// Carries out a command about the account, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    searches: &Arc<std::sync::atomic::AtomicU64>,
    previews: &SharedPreviews,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    // Matrix looks for people too.
    if let Command::FindPeople { query } = &command {
        if let Ok(discord) = discord {
            let people = discord
                .find_people(query)
                .into_iter()
                .map(|person| Contact {
                    detail: if person.friend {
                        "Discord friend".into()
                    } else {
                        "On Discord".into()
                    },
                    id: person.id,
                    name: person.name,
                    avatar: Some(person.avatar),
                    discord: true,
                })
                .collect();
            let _ = events.send(Event::People {
                query: query.clone(),
                discord: true,
                people,
            });
        }
        return None;
    }
    if let Command::StartDm { id, discord: true } = command {
        let discord = match discord {
            Ok(discord) => discord,
            Err(why) => {
                let _ = events.send(Event::DmStarted(Err(why.into())));
                return None;
            }
        };
        let (discord, events) = (discord.clone(), events.clone());
        tokio::spawn(async move {
            let result = discord
                .open_dm(&id)
                .await
                .map(|channel| discord::room_id(backcord_discord::ready::PRIVATE, &channel))
                .map_err(|error| format!("Could not start the DM: {error}"));
            let _ = events.send(Event::DmStarted(result));
        });
        return None;
    }
    if let Command::Discord(DiscordCommand::RoleMembers { room, role }) = command {
        if let (Ok(discord), Some((guild, _))) = (discord, discord::parse_room(&room)) {
            let snapshot = discord.snapshots().borrow().clone();
            let server = snapshot.servers.iter().find(|server| server.id == guild);
            let mut members: Vec<ChatMember> = discord
                .members_with_role(guild, &role)
                .into_iter()
                .map(|user| ChatMember {
                    bot: false,
                    name: discord.name(guild, &user).unwrap_or_else(|| user.clone()),
                    username: discord.username(&user),
                    avatar: Some(discord.avatar(Some(guild), &user)),
                    decoration: None,
                    nameplate: None,
                    style: None,
                    color: server.and_then(|server| discord.color(server, &user)),
                    role: Role::Member,
                    group: None,
                    presence: None,
                    activity: None,
                    activities: Default::default(),
                    roles: discord.roles(guild, &user),
                    timed_out_until: None,
                    tag: None,
                    boosting_since: None,
                    id: user,
                    group_icon: None,
                    role_icon: None,
                })
                .collect();
            members.sort_by_key(|member| member.name.to_lowercase());
            let _ = events.send(Event::RoleMembers {
                name: server
                    .and_then(|server| server.role_names.get(&role))
                    .cloned()
                    .unwrap_or_else(|| "role".into()),
                color: server
                    .and_then(|server| server.role_colors.get(&role))
                    .map(|(_, color)| *color),
                room,
                role,
                members,
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SearchMembers { room, query }) = command {
        if let (Ok(discord), Some((guild, _))) = (discord, discord::parse_room(&room))
            && guild != backcord_discord::ready::PRIVATE
        {
            let (discord, events, guild) = (discord.clone(), events.clone(), guild.to_owned());
            let searches = searches.clone();
            let search = searches.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            tokio::spawn(async move {
                // Typing on asks for a longer name, which covers this one.
                tokio::time::sleep(SEARCH_PAUSE).await;
                if searches.load(std::sync::atomic::Ordering::Relaxed) != search {
                    return;
                }
                let found = match discord.search_members(&guild, &query).await {
                    Ok(found) => found,
                    Err(error) => {
                        tracing::debug!(%error, "could not search Discord members");
                        return;
                    }
                };
                let snapshot = discord.snapshots().borrow().clone();
                let server = snapshot.servers.iter().find(|server| server.id == guild);
                let members = found
                    .into_iter()
                    .map(|user| ChatMember {
                        bot: false,
                        name: discord.name(&guild, &user).unwrap_or_else(|| user.clone()),
                        username: discord.username(&user),
                        avatar: Some(discord.avatar(Some(&guild), &user)),
                        decoration: None,
                        nameplate: None,
                        style: None,
                        color: server.and_then(|server| discord.color(server, &user)),
                        role: Role::Member,
                        group: None,
                        presence: None,
                        activity: None,
                        activities: Default::default(),
                        roles: discord.roles(&guild, &user),
                        timed_out_until: None,
                        tag: None,
                        boosting_since: None,
                        id: user,
                        group_icon: None,
                        role_icon: None,
                    })
                    .collect();
                let _ = events.send(Event::MemberMatches {
                    room,
                    query,
                    members,
                });
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SwitcherPeople { query }) = command {
        if let Ok(discord) = discord {
            let (discord, events) = (discord.clone(), events.clone());
            let searches = searches.clone();
            let search = searches.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            tokio::spawn(async move {
                // Typing on asks for a longer name, which covers this one.
                tokio::time::sleep(SEARCH_PAUSE).await;
                if searches.load(std::sync::atomic::Ordering::Relaxed) != search {
                    return;
                }
                let people = match discord.search_people(&query).await {
                    Ok(people) => people,
                    Err(error) => {
                        tracing::debug!(%error, "could not search Discord for people");
                        return;
                    }
                };
                let people = people
                    .into_iter()
                    .map(|person| crate::chat::SwitcherPerson {
                        id: person.id,
                        name: person.name,
                        username: person.username,
                        avatar: Some(person.avatar),
                        friend: person.friend,
                        server: person.server,
                        tag: crate::discord::server_tag(person.tag),
                    })
                    .collect();
                let _ = events.send(Event::SwitcherPeople { query, people });
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ActivityFeed) = command {
        match discord {
            Ok(discord) => {
                tokio::spawn(activity_feed(discord.clone(), events.clone()));
            }
            Err(_) => {
                let _ = events.send(Event::ActivityFeed(Arc::default()));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ActivityButton {
        user,
        session,
        application,
        at,
    }) = command
    {
        if let Ok(discord) = discord {
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                match discord
                    .activity_button(&user, &session, &application, at)
                    .await
                {
                    Ok(Some(url)) => {
                        let _ = events.send(Event::ActivityButton(url));
                    }
                    Ok(None) => tracing::info!("the activity's button has no link"),
                    Err(error) => tracing::warn!(%error, "could not get the button's link"),
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::JoinGame(invite)) = command {
        if let Ok(discord) = discord {
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                let result = discord
                    .join_game(
                        &invite.user,
                        &invite.channel,
                        &invite.message,
                        &invite.application,
                    )
                    .await
                    .map(|joined| match joined {
                        backcord_discord::service::GameJoin::Joined => {
                            crate::chat::GameJoin::Joined
                        }
                        backcord_discord::service::GameJoin::Ended => crate::chat::GameJoin::Ended,
                        backcord_discord::service::GameJoin::NotRunning => {
                            crate::chat::GameJoin::NotRunning
                        }
                    })
                    .map_err(|error| error.to_string());
                let _ = events.send(Event::GameJoined { invite, result });
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ListenAlong { user, message }) = command {
        if let Ok(discord) = discord {
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                use crate::chat::ListenAlong;
                use backcord_discord::ListenAlong as Along;
                let result = discord
                    .listen_along(&user)
                    .await
                    .map(|along| match along {
                        Along::Playing => ListenAlong::Playing,
                        Along::Already => ListenAlong::Already,
                        Along::Premium => ListenAlong::Premium,
                        Along::NoDevice => ListenAlong::NoDevice,
                        Along::Refused => ListenAlong::Refused,
                        Along::NoSpotify => ListenAlong::NoSpotify,
                        Along::Ended => ListenAlong::Ended,
                        Along::Yourself => ListenAlong::Yourself,
                    })
                    .map_err(|error| error.to_string());
                let _ = events.send(Event::ListenedAlong { message, result });
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::InviteToListenAlong { room }) = command {
        if let (Ok(discord), Some((_, channel))) = (discord, discord::parse_room(&room)) {
            let (discord, events) = (discord.clone(), events.clone());
            let channel = channel.to_owned();
            tokio::spawn(async move {
                if let Err(error) = discord.invite_to_listen_along(&channel).await {
                    let _ = events.send(Event::ListenInviteFailed(error.to_string()));
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::AskToJoin {
        user,
        application,
        party,
    }) = command
    {
        if let Ok(discord) = discord {
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                if let Err(error) = discord
                    .ask_to_join(&user, &application, party.as_deref())
                    .await
                {
                    let _ = events.send(Event::AskedToJoin(error.to_string()));
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ActivityPeople { room, users }) = command {
        if let (Ok(discord), Some((guild, channel))) = (discord, discord::parse_room(&room)) {
            let (discord, events) = (discord.clone(), events.clone());
            let (guild, channel) = (guild.to_owned(), channel.to_owned());
            tokio::spawn(async move {
                let people = discord.activity_people(&guild, &channel, &users).await;
                let _ = events.send(Event::ActivityPeople {
                    room,
                    people: people.into(),
                });
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Profile {
        room,
        user,
        effect,
        frame,
    }) = command
    {
        match (discord, discord::parse_room(&room)) {
            (Ok(discord), Some((guild, _))) => {
                let (discord, events, guild) = (discord.clone(), events.clone(), guild.to_owned());
                tokio::spawn(async move {
                    // A frame the shop described already comes with the card.
                    let framed = |profile: backcord_discord::profile::Profile| {
                        let layers = profile
                            .frame
                            .as_deref()
                            .filter(|_| frame)
                            .and_then(|sku| discord.kept_frame(sku))
                            .flatten();
                        let mut shown = chat_profile(&discord, &guild, profile);
                        // Their game, music or stream, as last seen anywhere:
                        // neither the profile nor the lists may carry it.
                        if let Some((line, activities)) = backcord_discord::sightings::of(&shown.id)
                        {
                            shown.activity = shown.activity.take().or(line);
                            shown.activities = activities;
                        }
                        if let Some(layers) = layers {
                            shown.frame = layers.iter().map(Into::into).collect();
                        }
                        shown
                    };
                    let kept = |profile| {
                        let _ = events.send(Event::KeptProfile {
                            user: user.clone(),
                            profile: framed(profile),
                        });
                    };
                    let profile = match discord.profile(&guild, &user, kept).await {
                        Ok(profile) => profile,
                        Err(error) => {
                            tracing::warn!(%error, "could not fetch a Discord profile");
                            let _ = events.send(Event::Profile {
                                room: Some(room),
                                user,
                                result: Err(error.to_string()),
                            });
                            return;
                        }
                    };
                    // The effect over the card is the shop's to describe, and
                    // comes after the card does.
                    let effect = profile.effect.clone().filter(|_| effect);
                    // A frame not yet described comes after the card, as the
                    // effect does.
                    let frame_sku = profile
                        .frame
                        .clone()
                        .filter(|sku| frame && discord.kept_frame(sku).is_none());
                    let mut badges = profile.badges.clone();
                    let _ = events.send(Event::Profile {
                        room: Some(room),
                        user: user.clone(),
                        result: Ok(framed(profile)),
                    });
                    // The effect and the badges' levels come after the card is
                    // on screen, and together, as neither waits for the other.
                    let effect_events = events.clone();
                    let effect_discord = discord.clone();
                    let effect_task = async move {
                        let Some(sku) = effect else { return };
                        match effect_discord.profile_effect(&sku).await {
                            Ok(Some(effect)) => {
                                let _ = effect_events
                                    .send(Event::ProfileEffect(Arc::new((&*effect).into())));
                            }
                            Ok(None) => {}
                            Err(error) => {
                                tracing::warn!(%error, "could not fetch a Discord profile effect");
                            }
                        }
                    };
                    let badges_task = async {
                        if discord.badge_levels(&guild, &user, &mut badges).await {
                            let _ = events.send(Event::BadgeLevels {
                                user: user.clone(),
                                badges: chat_badges(std::mem::take(&mut badges)),
                            });
                        }
                    };
                    // The note this account keeps on them fills the full
                    // profile's, which can't be written in until it's known.
                    let note_task = async {
                        let result = discord.note(&user).await.map_err(|error| {
                            tracing::warn!(%error, "could not fetch a note");
                            error.to_string()
                        });
                        let _ = events.send(Event::Note {
                            user: user.clone(),
                            result,
                        });
                    };
                    let frame_task = async {
                        let Some(sku) = frame_sku else { return };
                        match discord.profile_frame(&sku).await {
                            Ok(Some(layers)) => {
                                let _ = events.send(Event::ProfileFrame {
                                    user: user.clone(),
                                    frame: layers.iter().map(Into::into).collect(),
                                });
                            }
                            Ok(None) => {}
                            Err(error) => {
                                tracing::warn!(%error, "could not fetch a Discord profile frame");
                            }
                        }
                    };
                    tokio::join!(effect_task, badges_task, note_task, frame_task);
                });
            }
            (discord, _) => {
                let _ = events.send(Event::Profile {
                    room: Some(room),
                    user,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::CallProfiles { room, users }) = command {
        let (Ok(discord), Some((guild, _))) = (discord, discord::parse_room(&room)) else {
            return None;
        };
        let (discord, events, guild) = (discord.clone(), events.clone(), guild.to_owned());
        tokio::spawn(async move {
            // One at a time, a moment apart, as a card opened by hand would
            // be; a 429 waits and goes again, up to a few times.
            for user in users {
                let colours = |profile| {
                    let shown = chat_profile(&discord, &guild, profile);
                    let _ = events.send(Event::ProfileColours {
                        user: user.clone(),
                        theme: shown.theme,
                        accent: shown.accent,
                    });
                };
                let mut tries = 0;
                let profile = loop {
                    // The one kept from before colours the tile at once.
                    match discord.profile(&guild, &user, &colours).await {
                        Ok(profile) => break Some(profile),
                        Err(error)
                            if tries < 3 && backcord_discord::api::may_work_later(&error) =>
                        {
                            tries += 1;
                            tokio::time::sleep(std::time::Duration::from_secs(5 * tries)).await;
                        }
                        Err(error) => {
                            tracing::debug!(%error, "no profile for a call tile's colours");
                            break None;
                        }
                    }
                };
                if let Some(profile) = profile {
                    colours(profile);
                }
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }
        });
        return None;
    }
    if let Command::Discord(DiscordCommand::Friend { user, add }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                // The lists change when Discord confirms it.
                tokio::spawn(async move {
                    let result = if add {
                        discord.befriend(&user).await
                    } else {
                        discord.remove_friend_request(&user).await
                    };
                    if let Err(error) = result {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not change a friend request"
                        );
                        let why = format!(
                            "Could not {} the friend request: {error}",
                            if add { "send or accept" } else { "remove" }
                        );
                        let _ = events.send(if add {
                            Event::Error(why)
                        } else {
                            Event::Removed {
                                place: user,
                                result: Err(why),
                            }
                        });
                    }
                });
            }
            Err(why) => {
                let _ = events.send(if add {
                    Event::Error(why.into())
                } else {
                    Event::Removed {
                        place: user,
                        result: Err(why.into()),
                    }
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::AddFriend { username }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .add_friend_by_username(&username)
                        .await
                        .map(|()| username)
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not send a friend request by username"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::FriendAdded(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::FriendAdded(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::CommandsUsed) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .commands_used()
                        .await
                        .map(places_used)
                        .map_err(|error| error.to_string());
                    let _ = events.send(Event::CommandsUsed(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::CommandsUsed(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::PlacesUsed) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .places_used()
                        .await
                        .map(places_used)
                        .map_err(|error| error.to_string());
                    let _ = events.send(Event::PlacesUsed(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::PlacesUsed(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetCustomStatus(custom, from)) = command {
        match discord {
            Ok(discord) => {
                let events = events.clone();
                let custom = custom.map(|custom| backcord_discord::settings::CustomStatus {
                    text: custom.text,
                    emoji_name: custom.emoji,
                    emoji_id: custom.emoji_id,
                    emoji_animated: custom.emoji_animated,
                    expires_at_ms: custom.expires_at_ms,
                });
                // Made now, so changes keep the order they were asked in.
                let change = discord.set_custom_status(custom);
                tokio::spawn(async move {
                    let result = change.await.map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not set the custom status"
                        );
                        error.to_string()
                    });
                    let _ = events.send(Event::CustomStatusSet(from, result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::CustomStatusSet(from, Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Inactive { since, show_idle }) = command {
        if let Ok(discord) = discord {
            discord.set_inactive(since, show_idle);
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SoundboardVolume(volume)) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .set_soundboard_volume(volume)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not change the soundboard volume"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::SoundboardVolumeSet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::SoundboardVolumeSet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SaveSound { id, name, path }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let saved = async {
                        let data = discord.sound_file(&id).await?;
                        super::link::write_whole(&path, data).await?;
                        anyhow::Ok(())
                    };
                    let result = saved.await.map_err(|error| {
                        tracing::warn!(error = format!("{error:#}"), "could not download a sound");
                        error.to_string()
                    });
                    let _ = events.send(Event::SoundSaved { name, result });
                });
            }
            Err(why) => {
                let _ = events.send(Event::SoundSaved {
                    name,
                    result: Err(why.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ClipsVoice(allowed)) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .set_clips_voice_allowed(allowed)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not change whether the voice may be in clips"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::ClipsVoiceSet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::ClipsVoiceSet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::HideStreamPreviews(hidden)) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result =
                        discord
                            .set_stream_previews_hidden(hidden)
                            .await
                            .map_err(|error| {
                                tracing::warn!(
                                    error = format!("{error:#}"),
                                    "could not change whether stream previews show"
                                );
                                error.to_string()
                            });
                    let _ = events.send(Event::StreamPreviewsSet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::StreamPreviewsSet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SoundCatalog) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = match crate::soundboard::Catalog::load(&discord).await {
                        Ok(catalog) => Ok(catalog.groups(&discord.snapshots().borrow()).into()),
                        Err(error) => {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not list the soundboard's sounds"
                            );
                            Err(error.to_string())
                        }
                    };
                    let _ = events.send(Event::SoundCatalog(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::SoundCatalog(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetJoinSound { server, sound }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let sound = sound
                        .as_ref()
                        .map(|(id, guild)| (id.as_str(), guild.as_deref()));
                    let result = discord
                        .set_join_sound(server.as_deref(), sound)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not change the join sound"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::JoinSoundSet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::JoinSoundSet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Spotify(control)) = command {
        if let Ok(discord) = discord {
            use backcord_discord::SpotifyControl as Asked;
            discord.spotify(match control {
                crate::chat::SpotifyControl::Play => Asked::Play,
                crate::chat::SpotifyControl::Pause => Asked::Pause,
                crate::chat::SpotifyControl::Next => Asked::Next,
                crate::chat::SpotifyControl::Previous => Asked::Previous,
                crate::chat::SpotifyControl::Like(on) => Asked::Like(on),
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ShowGame(shown)) = command {
        match discord {
            Ok(discord) => {
                let events = events.clone();
                let change = discord.set_show_game(shown);
                tokio::spawn(async move {
                    let result = change.await.map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not change sharing the game played"
                        );
                        error.to_string()
                    });
                    let _ = events.send(Event::ShowGameSet { shown, result });
                });
            }
            Err(why) => {
                let _ = events.send(Event::ShowGameSet {
                    shown,
                    result: Err(why.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::MoveServer {
        moved,
        before,
        into,
    }) = command
    {
        if let Ok(discord) = discord {
            let change = discord.move_server(&moved, before.as_deref(), into.as_deref());
            tokio::spawn(async move {
                if let Err(error) = change.await {
                    tracing::warn!(error = format!("{error:#}"), "could not move a server");
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetFolder {
        folder,
        name,
        color,
    }) = command
    {
        if let Ok(discord) = discord {
            let change = discord.set_folder(&folder, name.as_deref(), color);
            tokio::spawn(async move {
                if let Err(error) = change.await {
                    tracing::warn!(error = format!("{error:#}"), "could not change a folder");
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetFavorites(items)) = command {
        if let Ok(discord) = discord {
            discord.set_favorites(
                items
                    .into_iter()
                    .map(|item| backcord_discord::favorites::Favorite {
                        id: item.id,
                        category: item.category,
                        nickname: item.name,
                        parent: item.parent,
                        collapsed: item.collapsed,
                        channel_type: item.channel_type,
                    })
                    .collect(),
            );
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Privacy(change)) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord.set_privacy(change).await.map_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not change the privacy settings"
                        );
                        error.to_string()
                    });
                    let _ = events.send(Event::PrivacySet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::PrivacySet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetStatus(status, until)) = command {
        match discord {
            Ok(discord) => {
                let events = events.clone();
                let change = discord.set_status_until(&status, until);
                tokio::spawn(async move {
                    let result = change.await.map_err(|error| {
                        tracing::warn!(error = format!("{error:#}"), "could not set the status");
                        error.to_string()
                    });
                    let _ = events.send(Event::StatusSet(result));
                });
            }
            Err(why) => {
                let _ = events.send(Event::StatusSet(Err(why.into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::DeclineCall { room }) = command {
        if let (Ok(discord), Some((_, channel))) = (discord, discord::parse_room(&room)) {
            let (discord, events, channel) = (discord.clone(), events.clone(), channel.to_owned());
            // The call stops ringing when Discord confirms it.
            tokio::spawn(async move {
                if let Err(error) = discord.decline(&channel).await {
                    let _ = events.send(Event::RoomError {
                        room,
                        message: format!("Could not decline the call: {error}"),
                    });
                }
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::AnswerRequest { room, accept }) = command {
        match (discord, discord::parse_room(&room)) {
            (Ok(discord), Some((_, channel))) => {
                let (discord, events, channel) =
                    (discord.clone(), events.clone(), channel.to_owned());
                // The DM list changes when Discord confirms it.
                tokio::spawn(async move {
                    if let Err(error) = discord.answer_request(&channel, accept).await {
                        let _ = events.send(Event::RoomError {
                            room,
                            message: format!(
                                "Could not {} the message request: {error}",
                                if accept { "accept" } else { "ignore" }
                            ),
                        });
                    }
                });
            }
            (discord, _) => {
                let _ = events.send(Event::RoomError {
                    room,
                    message: discord.err().unwrap_or(NOT_DISCORD).into(),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Pins { room }) = command {
        let place = discord::parse_room(&room)
            .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, channel))) => {
                let (discord, events) = (discord.clone(), events.clone());
                let previews = previews.clone();
                tokio::spawn(async move {
                    list_pins(&discord, &previews, (&guild, &channel), &room, &events).await;
                });
            }
            (discord, _) => {
                let _ = events.send(Event::Pins {
                    room,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::LinkedMessage { room, id }) = command {
        let place = discord::parse_room(&room)
            .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, channel))) => {
                let (discord, events) = (discord.clone(), events.clone());
                let previews = previews.clone();
                tokio::spawn(async move {
                    let linked = match discord.linked_message(&guild, &channel, &id).await {
                        Ok(Some(linked)) => linked,
                        Ok(None) => {
                            let _ = events.send(Event::LinkedMessage {
                                id,
                                result: Ok(None),
                            });
                            return;
                        }
                        Err(error) => {
                            tracing::debug!(
                                error = format!("{error:#}"),
                                "could not look up a linked message"
                            );
                            let result = Err(crate::chat::failure_text(&error));
                            let _ = events.send(Event::LinkedMessage { id, result });
                            return;
                        }
                    };
                    // Its card shows at once, its pictures as they come.
                    let linked = std::slice::from_ref(&linked);
                    let mut found = found_in(&discord, &room, linked);
                    let _ = events.send(Event::LinkedMessage {
                        id: id.clone(),
                        result: Ok(found.first().cloned().map(Box::new)),
                    });
                    if found[0]
                        .attachments
                        .iter()
                        .any(|file| file.image || file.video)
                    {
                        let mut show = |found: &[crate::chat::ChatMessage]| {
                            let _ = events.send(Event::LinkedMessage {
                                id: id.clone(),
                                result: Ok(found.first().cloned().map(Box::new)),
                            });
                        };
                        with_previews(&discord, &previews, linked, &mut found, &mut show).await;
                        let _ = events.send(Event::LinkedMessage {
                            id,
                            result: Ok(found.pop().map(Box::new)),
                        });
                    }
                });
            }
            (discord, _) => {
                let _ = events.send(Event::LinkedMessage {
                    id,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Threads {
        room,
        query,
        offset,
    }) = command
    {
        let place = discord::parse_room(&room)
            .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, channel))) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let mut starters = vec![];
                    let result = match discord
                        .threads(&guild, &channel, query.as_deref(), offset)
                        .await
                    {
                        Ok(page) => {
                            let snapshot = discord.snapshots().borrow().clone();
                            let names = snapshot.names.read();
                            let threads = snapshot
                                .servers
                                .iter()
                                .find(|server| server.id == guild)
                                .map(|server| {
                                    starters = post_starters(server, &names, &page.starters);
                                    page.threads
                                        .iter()
                                        .filter_map(|thread| {
                                            // A page's threads have no marks.
                                            discord::listed_thread(
                                                server,
                                                &names,
                                                thread,
                                                Default::default(),
                                            )
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            Ok((threads, page.more))
                        }
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), "could not list threads");
                            Err(format!("Couldn't load the threads: {error}"))
                        }
                    };
                    let _ = events.send(Event::Threads {
                        room,
                        query,
                        offset,
                        result,
                        starters,
                    });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::Threads {
                    room,
                    query,
                    offset,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                    starters: vec![],
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::StartThread {
        room,
        message,
        name,
        private,
        location,
    }) = command
    {
        let place = discord::parse_room(&room)
            .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()));
        let message = message
            .as_deref()
            .and_then(|item| item.strip_prefix("d:"))
            .map(str::to_owned);
        match (discord, place) {
            (Ok(discord), Some((guild, channel))) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .start_thread(
                            &guild,
                            &channel,
                            message.as_deref(),
                            &name,
                            private,
                            location,
                        )
                        .await
                        .map(|thread| discord::room_id(&guild, &thread))
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not start a thread"
                            );
                            format!("Couldn't start the thread: {error}")
                        });
                    let _ = events.send(Event::ThreadStarted { room, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::ThreadStarted {
                    room,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::PostInForum {
        room,
        title,
        tags,
        body,
        files,
    }) = command
    {
        let place =
            discord::parse_room(&room).map(|(guild, forum)| (guild.to_owned(), forum.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, forum))) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = async {
                        // Read as a message's files are: under the name the
                        // composer gave them, with Image Metadata and the
                        // other outgoing-file settings applied, and their
                        // descriptions.
                        let read = super::open_channel::read_files(&files).await?;
                        discord
                            .post_in_forum(&guild, &forum, &title, &tags, &body, read)
                            .await
                            .map(|post| discord::room_id(&guild, &post))
                            .map_err(|error| {
                                tracing::warn!(
                                    error = format!("{error:#}"),
                                    "could not post in a forum"
                                );
                                format!("Couldn't create the post: {error}")
                            })
                    }
                    .await;
                    let _ = events.send(Event::ForumPosted { room, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::ForumPosted {
                    room,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::PeekServer { server }) = &command {
        if let (Ok(discord), Some(guild)) = (discord, discord::parse_server(server)) {
            discord.peek(guild);
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::HearServers { servers }) = &command {
        if let Ok(discord) = discord {
            let guilds = servers.iter().filter_map(|id| discord::parse_server(id));
            discord.hear(guilds.map(str::to_owned).collect());
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ScrollMembers { room, first }) = &command {
        if let (Ok(discord), Some((guild, _))) = (discord, discord::parse_room(room)) {
            discord.scroll_members(guild, *first);
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ViewServer { room }) = &command {
        if let (Ok(discord), Some((guild, _))) = (discord, discord::parse_room(room)) {
            discord.view(guild, None);
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ViewForum { room }) = &command {
        if let (Ok(discord), Some((guild, forum))) = (discord, discord::parse_room(room)) {
            // Its posts come with the server's threads; it has no member list.
            discord.view(guild, None);
            // Its topic is the guidelines the form for a post shows.
            let topic = super::render::forum_topic(discord, guild, forum);
            let _ = events.send(Event::Topic {
                room: room.clone(),
                topic,
            });
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Posts { room, posts }) = command {
        let place =
            discord::parse_room(&room).map(|(guild, forum)| (guild.to_owned(), forum.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, forum))) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let ids: Vec<&str> = posts
                        .iter()
                        .filter_map(|post| Some(discord::parse_room(post)?.1))
                        .collect();
                    let result = match discord.posts(&guild, &forum, &ids).await {
                        Ok(found) => {
                            let snapshot = discord.snapshots().borrow().clone();
                            let names = snapshot.names.read();
                            Ok(snapshot
                                .servers
                                .iter()
                                .find(|server| server.id == guild)
                                .map(|server| post_starters(server, &names, &found))
                                .unwrap_or_default())
                        }
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), "could not load posts");
                            Err(format!("Couldn't load the posts: {error}"))
                        }
                    };
                    let _ = events.send(Event::Posts {
                        room,
                        posts,
                        result,
                    });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::Posts {
                    room,
                    posts,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::CloseThreads) = command {
        if let Ok(discord) = discord {
            discord.forget_listed_threads();
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::Search {
        place,
        query,
        sort,
        offset,
    }) = command
    {
        // A DM is searched on its own, and a server as a whole.
        let scope = discord::parse_room(&place)
            .map(|(guild, channel)| (guild.to_owned(), Some(channel.to_owned())))
            .or_else(|| discord::parse_server(&place).map(|guild| (guild.to_owned(), None)));
        let found = {
            let query = query.clone();
            move |result| Event::Found {
                place: place.clone(),
                query: query.clone(),
                sort,
                offset,
                result,
            }
        };
        match (discord, scope) {
            (Ok(discord), Some((guild, channel))) => {
                let (discord, events) = (discord.clone(), events.clone());
                let previews = previews.clone();
                tokio::spawn(async move {
                    let search_found = &found;
                    let indexing = || {
                        let _ = events.send(found(Ok(Searched::Indexing { again: true })));
                    };
                    let sort = match sort {
                        SearchSort::Newest => backcord_discord::search::Sort::Newest,
                        SearchSort::Oldest => backcord_discord::search::Sort::Oldest,
                        SearchSort::Relevant => backcord_discord::search::Sort::Relevant,
                    };
                    let searched = discord
                        .search(&guild, channel.as_deref(), &query, sort, offset, &indexing)
                        .await;
                    let result = match searched {
                        Ok(backcord_discord::service::Searched::Found(page)) => {
                            let mut hits = hits_in(&discord, &guild, &page.messages, &page.threads);
                            let mut found: Vec<_> = hits
                                .iter_mut()
                                .map(|hit| std::mem::take(&mut hit.message))
                                .collect();
                            // The results show at once, their pictures as
                            // they come: a slow site held them all back.
                            let mut show = |found: &[crate::chat::ChatMessage]| {
                                let so_far = hits
                                    .iter()
                                    .zip(found)
                                    .map(|(hit, message)| crate::chat::SearchHit {
                                        room: hit.room.clone(),
                                        message: message.clone(),
                                        thread: hit.thread.clone(),
                                    })
                                    .collect();
                                let _ = events.send(search_found(Ok(Searched::Page {
                                    total: page.total,
                                    hits: so_far,
                                    words: page.words.clone(),
                                    indexing_older: page.indexing_older,
                                })));
                            };
                            let messages = &page.messages;
                            if !wanted_previews(messages, &found).is_empty() {
                                show(&found);
                                with_previews(&discord, &previews, messages, &mut found, &mut show)
                                    .await;
                            }
                            for (hit, message) in hits.iter_mut().zip(found) {
                                hit.message = message;
                            }
                            Ok(Searched::Page {
                                total: page.total,
                                hits,
                                words: page.words,
                                indexing_older: page.indexing_older,
                            })
                        }
                        Ok(backcord_discord::service::Searched::Indexing) => {
                            Ok(Searched::Indexing { again: false })
                        }
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), "could not search");
                            Err(error.to_string())
                        }
                    };
                    let _ = events.send(found(result));
                });
            }
            (discord, _) => {
                let _ = events.send(found(Err(discord.err().unwrap_or(NOT_DISCORD).into())));
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::MediaWall {
        place,
        query,
        offset,
    }) = command
    {
        // With Discord it's looked for in `Chat`, which can stop it: this
        // says why there's none.
        super::media_wall::look(discord, place, query, offset, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::StopMediaWall) = command {
        return None;
    }
    if let Command::Discord(DiscordCommand::AddToGroup { room, users, ring }) = command {
        let discord = match discord {
            Ok(discord) => discord.clone(),
            Err(why) => {
                let _ = events.send(Event::GroupChanged(Err(why.into())));
                return None;
            }
        };
        let events = events.clone();
        tokio::spawn(async move {
            let channel = room
                .as_deref()
                .and_then(discord::parse_room)
                .map(|(_, channel)| channel.to_owned());
            let result = match (&room, channel) {
                (Some(room), Some(channel)) => {
                    let added = discord.add_to_group(&channel, &users).await;
                    // Added to the call this account is in, they're rung.
                    if added.is_ok()
                        && ring
                        && let Err(error) = discord.ring_people(&channel, &users).await
                    {
                        tracing::warn!(error = format!("{error:#}"), "could not ring them");
                    }
                    added.map(|()| room.clone())
                }
                (Some(_), None) => Err(anyhow::anyhow!(NOT_DISCORD)),
                (None, _) => discord
                    .create_group(&users)
                    .await
                    .map(|channel| discord::room_id(backcord_discord::ready::PRIVATE, &channel)),
            };
            let result = result.map_err(|error| {
                tracing::warn!(error = format!("{error:#}"), "could not add to a group DM");
                if room.is_some() {
                    format!("Could not add them: {error}")
                } else {
                    format!("Could not make the group: {error}")
                }
            });
            let _ = events.send(Event::GroupChanged(result));
        });
        return None;
    }
    if let Command::Discord(DiscordCommand::CreateInvite {
        room,
        max_age,
        max_uses,
        temporary,
        guest,
        ask,
    }) = command
    {
        let channel = discord::parse_room(&room).map(|(_, channel)| channel.to_owned());
        match (discord, channel) {
            (Ok(discord), Some(channel)) => {
                let (discord, events) = (discord.clone(), events.clone());
                // A group DM's invite takes its age alone.
                let group =
                    discord::parse_room(&room).is_some_and(|(guild, _)| guild == discord::DM_GUILD);
                tokio::spawn(async move {
                    let made = if group {
                        discord.create_group_invite(&channel).await
                    } else {
                        discord
                            .create_invite(&channel, max_age, max_uses, temporary, guest)
                            .await
                    };
                    let result = made.map_err(|error| {
                        tracing::warn!(error = format!("{error:#}"), "could not make an invite");
                        format!("Could not make an invite: {error}")
                    });
                    let _ = events.send(Event::InviteMade { room, ask, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::InviteMade {
                    room,
                    ask,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::CreateActivityInvite {
        room,
        application,
        max_age,
        max_uses,
        ask,
    }) = command
    {
        let channel = discord::parse_room(&room).map(|(_, channel)| channel.to_owned());
        match (discord, channel) {
            (Ok(discord), Some(channel)) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .create_activity_invite(&channel, &application, max_age, max_uses)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not make an Activity's invite"
                            );
                            format!("Could not make an invite: {error}")
                        });
                    let _ = events.send(Event::InviteMade { room, ask, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::InviteMade {
                    room,
                    ask,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SendInviteLink { user, room, link }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .send_invite_link(&user, &link)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not send an invite"
                            );
                            format!("Couldn't send the invite: {error}")
                        });
                    let _ = events.send(Event::InviteSent { user, room, result });
                });
            }
            Err(error) => {
                let _ = events.send(Event::InviteSent {
                    user,
                    room,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SendInvite { user, room, event }) = command {
        let channel = discord::parse_room(&room).map(|(_, channel)| channel.to_owned());
        match (discord, channel) {
            (Ok(discord), Some(channel)) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .send_invite(&user, &channel, event.as_deref())
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not send an invite"
                            );
                            format!("Couldn't send the invite: {error}")
                        });
                    let _ = events.send(Event::InviteSent { user, room, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::InviteSent {
                    user,
                    room,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ResolveInvite { code, typed }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .invite(&code, typed.as_deref())
                        .await
                        .map(|preview| invite_preview(&preview))
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not look up an invite"
                            );
                            crate::chat::failure_text(&error)
                        });
                    let _ = events.send(Event::InviteResolved { code, result });
                });
            }
            Err(error) => {
                let _ = events.send(Event::InviteResolved {
                    code,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::JoinServer { preview, from_link }) = command {
        let code = preview.code.clone();
        let invite = discord::parse_room(&preview.room).map(|(guild, channel)| {
            backcord_discord::invite::Preview {
                code: preview.code.clone(),
                guild: guild.to_owned(),
                name: preview.name.clone(),
                icon: preview.icon.clone(),
                channel: channel.to_owned(),
                channel_name: preview.channel.clone(),
                channel_type: preview.channel_type,
                members: preview.members,
                online: preview.online,
                expires: preview.expires,
                inviter: preview.inviter.clone(),
                description: preview.description.clone(),
                background: preview.background.clone(),
                verified: preview.verified,
            }
        });
        match (discord, invite) {
            (Ok(discord), Some(invite)) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    use backcord_discord::invite::JoinFrom;
                    let from = if from_link {
                        JoinFrom::Link
                    } else {
                        JoinFrom::Dialog
                    };
                    let captchas = events.clone();
                    let result = discord
                        .join_invite(&invite, from, |page| {
                            let _ = captchas.send(Event::JoinCaptcha {
                                code: invite.code.clone(),
                                page: page.to_owned(),
                            });
                        })
                        .await
                        .map(|joined| JoinedServer {
                            server: discord::server_id(&joined.guild),
                            room: discord::room_id(&joined.guild, &joined.channel),
                            form: joined.verification_form,
                        })
                        .map_err(|error| {
                            tracing::warn!(error = format!("{error:#}"), "could not join a server");
                            format!("Couldn't join the server: {error}")
                        });
                    let _ = events.send(Event::ServerJoined { code, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::ServerJoined {
                    code,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ResolveEvent { guild, event }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .scheduled_event(&guild, &event)
                        .await
                        .map(|preview| event_preview(&preview))
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not look up a scheduled event"
                            );
                            crate::chat::failure_text(&error)
                        });
                    let _ = events.send(Event::EventResolved { event, result });
                });
            }
            Err(error) => {
                let _ = events.send(Event::EventResolved {
                    event,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SetEventInterest {
        preview,
        interested,
    }) = command
    {
        let event = preview.event.clone();
        let guild = preview.guild.clone();
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .set_event_interest(&guild, &event, interested)
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not change event interest"
                            );
                            format!("Couldn't change your interest: {error}")
                        });
                    let _ = events.send(Event::EventInterestSet {
                        event,
                        interested,
                        result,
                    });
                });
            }
            Err(error) => {
                let _ = events.send(Event::EventInterestSet {
                    event,
                    interested,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ResolveGift { code }) = command {
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .gift(&code)
                        .await
                        .map(gift_preview)
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not look up a gift"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::GiftResolved { code, result });
                });
            }
            Err(error) => {
                let _ = events.send(Event::GiftResolved {
                    code,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::RedeemGift { code, room }) = command {
        let channel = room
            .as_deref()
            .and_then(discord::parse_room)
            .map(|(_, channel)| channel.to_owned());
        match discord {
            Ok(discord) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .redeem_gift(&code, channel.as_deref())
                        .await
                        .map_err(|error| {
                            tracing::warn!(error = format!("{error:#}"), "could not redeem a gift");
                            format!("Couldn't redeem the gift: {error}")
                        });
                    let _ = events.send(Event::GiftRedeemed { code, result });
                });
            }
            Err(error) => {
                let _ = events.send(Event::GiftRedeemed {
                    code,
                    result: Err(error.into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::RpcAnswer { id, answer }) = command {
        if let Ok(discord) = discord {
            discord.rpc_answer(id, answer);
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::ResolveOAuth { query }) = command {
        let request = backcord_discord::oauth::Request::parse(&query);
        match (discord, request) {
            (Ok(discord), Some(request)) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .oauth_preview(&request)
                        .await
                        .map(|preview| oauth_preview(&query, &preview, &request))
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not look up an authorization"
                            );
                            error.to_string()
                        });
                    let _ = events.send(Event::OAuthResolved { query, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::OAuthResolved {
                    query,
                    result: Err(discord
                        .err()
                        .unwrap_or("That isn't an authorization link.")
                        .into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::AuthorizeOAuth { query, guild }) = command {
        let request = backcord_discord::oauth::Request::parse(&query);
        match (discord, request) {
            (Ok(discord), Some(request)) => {
                let (discord, events) = (discord.clone(), events.clone());
                tokio::spawn(async move {
                    let result = discord
                        .authorize_oauth(&request, guild.as_deref())
                        .await
                        .map_err(|error| {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "could not authorize an application"
                            );
                            format!("Couldn't authorize it: {error}")
                        });
                    let _ = events.send(Event::OAuthAuthorized { query, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::OAuthAuthorized {
                    query,
                    result: Err(discord
                        .err()
                        .unwrap_or("That isn't an authorization link.")
                        .into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::OpenThread { room, beside }) = command {
        let place =
            discord::parse_room(&room).map(|(guild, thread)| (guild.to_owned(), thread.to_owned()));
        match (discord, place) {
            (Ok(discord), Some((guild, thread))) => {
                let (discord, events) = (discord.clone(), events.clone());
                // Now, before the list of threads it was in may close.
                let listed = discord.listed_thread(&thread);
                tokio::spawn(async move {
                    let result = discord
                        .open_thread(&guild, &thread, listed, beside)
                        .await
                        .map_err(|error| {
                            tracing::warn!(error = format!("{error:#}"), "could not open a thread");
                            format!("Couldn't open the thread: {error}")
                        });
                    let _ = events.send(Event::ThreadOpened { room, result });
                });
            }
            (discord, _) => {
                let _ = events.send(Event::ThreadOpened {
                    room,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
                });
            }
        }
        return None;
    }
    if let Command::Discord(DiscordCommand::SaveUrl { room, url, path }) = command {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(discord) = discord else {
            let _ = events.send(Event::Saved {
                room,
                name,
                result: Err("Discord isn't connected."),
            });
            return None;
        };
        let (discord, events) = (discord.clone(), events.clone());
        tokio::spawn(async move {
            let result = super::open_channel::download_to(&discord, &url, &path).await;
            let _ = events.send(Event::Saved { room, name, result });
        });
        return None;
    }
    if let Command::Discord(DiscordCommand::Inbox {
        mentions,
        rooms,
        filter,
        wanted,
    }) = command
    {
        inbox(mentions, rooms, filter, wanted, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::Peek { room }) = command {
        peek(room, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::DeleteRecentMention { message }) = command {
        if let Ok(discord) = discord {
            let discord = discord.clone();
            tokio::spawn(async move {
                if let Err(error) = discord.delete_recent_mention(&message).await {
                    tracing::warn!(%error, "could not take a mention off the inbox");
                }
            });
        }
        return None;
    }
    if let Command::Discord(
        command @ (DiscordCommand::LeaveServer { .. } | DiscordCommand::LeaveGroup { .. }),
    ) = command
    {
        leave(command, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::LeaveGroups { rooms }) = command {
        leave_groups(rooms, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::Mass { steps }) = command {
        mass_actions(steps, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::StopMass) = command {
        stop_bulk();
        return None;
    }
    if let Command::Discord(DiscordCommand::SearchClosed { channels, query }) = command {
        search_closed(channels, query, discord, events);
        return None;
    }
    if let Command::Discord(
        command @ (DiscordCommand::RemoveFromGroup { .. } | DiscordCommand::MakeGroupOwner { .. }),
    ) = command
    {
        change_group_member(command, discord, events);
        return None;
    }
    if let Command::Discord(DiscordCommand::ForumTags { room, tags }) = command {
        save_forum_tags(room, tags, discord, events);
        return None;
    }
    if let Command::Discord(
        command @ (DiscordCommand::CreateChannel { .. }
        | DiscordCommand::ChannelSettings { .. }
        | DiscordCommand::EditChannel { .. }
        | DiscordCommand::VoiceRegions { .. }
        | DiscordCommand::Publish { .. }
        | DiscordCommand::FollowAnnouncements { .. }
        | DiscordCommand::DeleteChannel { .. }
        | DiscordCommand::SetVoiceStatus { .. }
        | DiscordCommand::EditGroup { .. }),
    ) = command
    {
        manage_channel(command, discord, events);
        return None;
    }
    if let Command::Discord(
        command @ (DiscordCommand::Relationship { .. }
        | DiscordCommand::Note { .. }
        | DiscordCommand::SetNote { .. }
        | DiscordCommand::SetNickname { .. }
        | DiscordCommand::CloseDm { .. }
        | DiscordCommand::Mute { .. }
        | DiscordCommand::Notifications { .. }
        | DiscordCommand::ThreadNotifications { .. }
        | DiscordCommand::PinChannel { .. }
        | DiscordCommand::MoveChannels { .. }
        | DiscordCommand::FollowChannel { .. }
        | DiscordCommand::ShowAllChannels { .. }
        | DiscordCommand::JoinThread { .. }
        | DiscordCommand::ThreadState { .. }
        | DiscordCommand::Member { .. }
        | DiscordCommand::OwnNickname { .. }),
    ) = command
    {
        change_person(command, discord, events);
        return None;
    }
    Some(command)
}

/// Whether a member's change comes from a dialog, which waits for how it
/// went; a role, the end of a timeout, or a change to their voice is
/// chosen from the menu.
fn from_dialog(change: &MemberChange) -> bool {
    !matches!(
        change,
        MemberChange::Role { .. }
            | MemberChange::Timeout { until_ms: None, .. }
            | MemberChange::ServerMute(_)
            | MemberChange::ServerDeafen(_)
            | MemberChange::Move(_)
    )
}

/// Carries out a choice from a Discord server's, category's or channel's
/// menu that makes, reads, changes or deletes a channel, and says how it went.
/// Leaves Discord group DMs silently, as Clean Up Inactive Group DMs
/// does, answering with [`Event::GroupsLeft`].
fn leave_groups(
    rooms: Vec<String>,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let channels: Vec<String> = rooms
        .iter()
        .filter_map(|room| discord::parse_room(room))
        .filter(|(guild, _)| *guild == discord::DM_GUILD)
        .map(|(_, channel)| channel.to_owned())
        .collect();
    let discord = match discord {
        Ok(discord) if !channels.is_empty() => discord.clone(),
        discord => {
            let why = discord.err().unwrap_or(NOT_DISCORD);
            let _ = events.send(Event::GroupsLeft(Err(why.into())));
            return;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let result = discord
            .bulk_leave_groups(&channels)
            .await
            .map(|()| channels.len())
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::GroupsLeft(result));
    });
}

/// How long Bulk Actions waits between two steps, and after one refused
/// before it goes again, once.
const BULK_GAP: std::time::Duration = std::time::Duration::from_millis(900);
const BULK_RETRY: std::time::Duration = std::time::Duration::from_secs(5);

/// The Stop of each Bulk Actions run and search going on.
static BULK_STOPS: std::sync::Mutex<Vec<std::sync::Weak<std::sync::atomic::AtomicBool>>> =
    std::sync::Mutex::new(Vec::new());

/// A Stop for a run that starts, which [`stop_bulk`] raises.
fn bulk_stop() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut stops = BULK_STOPS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    stops.retain(|stop| stop.strong_count() > 0);
    stops.push(std::sync::Arc::downgrade(&stop));
    stop
}

/// Stops every Bulk Actions run and search: their account goes, and they
/// would go on with its login.
fn stop_bulk() {
    let mut stops = BULK_STOPS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for stop in stops.drain(..).filter_map(|stop| stop.upgrade()) {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Searches each DM in turn, a little apart, telling what each found.
fn search_closed(
    channels: Vec<String>,
    query: String,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    use crate::application::ClosedHit;
    let Ok(discord) = discord else {
        let _ = events.send(Event::ClosedFound {
            hits: Vec::new(),
            missed: channels.len(),
            ended: true,
        });
        return;
    };
    let (discord, events) = (discord.clone(), events.clone());
    let stop = bulk_stop();
    let stopped = move || stop.load(std::sync::atomic::Ordering::Relaxed);
    tokio::spawn(async move {
        for (index, channel) in channels.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(BULK_GAP * 2).await;
            }
            if stopped() {
                return;
            }
            let searched = discord
                .search(
                    discord::DM_GUILD,
                    Some(channel),
                    &query,
                    backcord_discord::search::Sort::Newest,
                    0,
                    &|| {},
                )
                .await;
            let hits: Option<Vec<ClosedHit>> = match searched {
                Ok(backcord_discord::service::Searched::Found(page)) => Some(
                    page.messages
                        .iter()
                        .map(|message| ClosedHit {
                            channel: channel.clone(),
                            id: message.id.clone(),
                            author: message.author.clone(),
                            content: message.content.clone(),
                            at: backcord_discord::message::snowflake_ms(&message.id),
                        })
                        .collect(),
                ),
                // Discord is still indexing it.
                Ok(_) => None,
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "could not search a closed DM");
                    None
                }
            };
            if stopped() {
                return;
            }
            let _ = events.send(Event::ClosedFound {
                missed: usize::from(hits.is_none()),
                hits: hits.unwrap_or_default(),
                ended: false,
            });
        }
        let _ = events.send(Event::ClosedFound {
            hits: Vec::new(),
            missed: 0,
            ended: true,
        });
    });
}

/// Carries out Bulk Actions' steps one at a time, answering with
/// [`Event::MassDone`].
fn mass_actions(
    steps: Vec<crate::application::MassStep>,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    use crate::application::MassStep;
    let Ok(discord) = discord else {
        let _ = events.send(Event::MassDone {
            done: 0,
            failed: steps.len(),
        });
        return;
    };
    let (discord, events) = (discord.clone(), events.clone());
    let stop = bulk_stop();
    tokio::spawn(async move {
        let stopped = || stop.load(std::sync::atomic::Ordering::Relaxed);
        let (mut done, mut failed) = (0, 0);
        for (index, step) in steps.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(BULK_GAP).await;
            }
            if stopped() {
                return;
            }
            let once = || async {
                match step {
                    MassStep::CloseDm(room) => match discord::parse_room(room) {
                        Some((_, channel)) => discord.close_dm(channel).await,
                        None => Err(anyhow::anyhow!("not a Discord DM")),
                    },
                    MassStep::IgnoreRequest(user) => discord.remove_friend_request(user).await,
                    MassStep::AddFriend(user) => discord.befriend(user).await,
                    MassStep::WipeDm(channel) => discord
                        .delete_own_messages(None, channel, &stop, &|_| {})
                        .await
                        .map(|_| ()),
                    MassStep::LeaveServer(server) => match discord::parse_server(server) {
                        Some(guild) => discord.leave_server(guild).await,
                        None => Err(anyhow::anyhow!("not a Discord server")),
                    },
                }
            };
            let result = match once().await {
                Ok(()) => Ok(()),
                Err(_) => {
                    tokio::time::sleep(BULK_RETRY).await;
                    if stopped() {
                        return;
                    }
                    once().await
                }
            };
            match result {
                Ok(()) => {
                    done += 1;
                    // Closed, it isn't pinned or in a folder either.
                    if let MassStep::CloseDm(room) = step {
                        let _ = events.send(Event::Removed {
                            place: room.clone(),
                            result: Ok(()),
                        });
                    }
                }
                Err(error) => {
                    failed += 1;
                    tracing::warn!(error = format!("{error:#}"), ?step, "a bulk action failed");
                }
            }
        }
        if !stopped() {
            let _ = events.send(Event::MassDone { done, failed });
        }
    });
}

/// Leaves a Discord server or group DM, answering with [`Event::Left`].
fn leave(
    command: DiscordCommand,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let (place, target) = match command {
        DiscordCommand::LeaveServer { server } => {
            let guild = discord::parse_server(&server).map(str::to_owned);
            (server, guild.map(|guild| (guild, None)))
        }
        DiscordCommand::LeaveGroup { room, silent } => {
            let channel = discord::parse_room(&room)
                .filter(|(guild, _)| *guild == discord::DM_GUILD)
                .map(|(_, channel)| channel.to_owned());
            (room, channel.map(|channel| (channel, Some(silent))))
        }
        _ => return,
    };
    let (discord, (id, silent)) = match (discord, target) {
        (Ok(discord), Some(target)) => (discord.clone(), target),
        (discord, _) => {
            let _ = events.send(Event::Left {
                place,
                result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
            });
            return;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let (result, what) = match silent {
            None => (discord.leave_server(&id).await, "server"),
            Some(silent) => (discord.leave_group(&id, silent).await, "group"),
        };
        let result = result.map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), what, "could not leave");
            format!("Couldn't leave the {what}: {error}")
        });
        let _ = events.send(Event::Left { place, result });
    });
}

/// As a group DM's owner, removes someone from it or gives it to them,
/// answering with [`Event::GroupMemberChanged`].
fn change_group_member(
    command: DiscordCommand,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let (room, user, remove) = match command {
        DiscordCommand::RemoveFromGroup { room, user } => (room, user, true),
        DiscordCommand::MakeGroupOwner { room, user } => (room, user, false),
        _ => return,
    };
    let channel = discord::parse_room(&room)
        .filter(|(guild, _)| *guild == discord::DM_GUILD)
        .map(|(_, channel)| channel.to_owned());
    let (discord, channel) = match (discord, channel) {
        (Ok(discord), Some(channel)) => (discord.clone(), channel),
        (discord, _) => {
            let _ = events.send(Event::GroupMemberChanged {
                room,
                user,
                result: Err(discord.err().unwrap_or(NOT_DISCORD).into()),
            });
            return;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let (result, what) = if remove {
            (
                discord.remove_from_group(&channel, &user).await,
                "remove them from the group",
            )
        } else {
            (
                discord.make_group_owner(&channel, &user).await,
                "make them the group's owner",
            )
        };
        let result = result.map_err(|error| {
            tracing::warn!(
                error = format!("{error:#}"),
                what,
                "could not change the group"
            );
            format!("Couldn't {what}: {error}")
        });
        let _ = events.send(Event::GroupMemberChanged { room, user, result });
    });
}

fn manage_channel(
    command: DiscordCommand,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    use crate::chat::{ChannelKind, ChannelSettings};
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(match command {
                DiscordCommand::ChannelSettings { room } => Event::ChannelLoaded {
                    room,
                    result: Err(why.into()),
                },
                DiscordCommand::VoiceRegions { server } => Event::VoiceRegions {
                    server,
                    regions: vec![],
                },
                DiscordCommand::Publish { .. } => Event::Published(Err(why.into())),
                DiscordCommand::FollowAnnouncements { .. } => {
                    Event::FollowedAnnouncements(Err(why.into()))
                }
                _ => Event::ChannelSaved(Err(why.into())),
            });
            return;
        }
    };
    let events = events.clone();
    let channel = |room: &str| discord::parse_room(room).map(|(_, channel)| channel.to_owned());
    // A text or announcement channel's type follows Announcement
    // Channel; the rest keep `kind`'s.
    let settings =
        |settings: &ChannelSettings, kind: u8| backcord_discord::service::ChannelSettings {
            name: settings.name.clone(),
            topic: settings.topic.clone(),
            slowmode: settings.slowmode,
            nsfw: settings.nsfw,
            kind: match settings.announcement {
                Some(true) => 5,
                Some(false) => 0,
                None => kind,
            },
            user_limit: settings.user_limit,
            bitrate: settings.bitrate,
            region: settings.region.clone(),
            video_quality: settings.video_quality,
            archive_after: settings.archive_after,
            flags: settings.flags,
            forum: settings.forum.as_ref().map(forum_defaults),
        };
    tokio::spawn(async move {
        let (result, what) = match command {
            DiscordCommand::ChannelSettings { room } => {
                let result = match channel(&room) {
                    Some(id) => discord
                        .channel_settings(&id)
                        .await
                        .map(|known| ChannelSettings {
                            announcement: matches!(known.kind, 0 | 5).then_some(known.kind == 5),
                            name: known.name,
                            topic: known.topic,
                            slowmode: known.slowmode,
                            nsfw: known.nsfw,
                            user_limit: known.user_limit,
                            bitrate: known.bitrate,
                            region: known.region,
                            video_quality: known.video_quality,
                            archive_after: known.archive_after,
                            flags: known.flags,
                            forum: known.forum.map(|forum| crate::chat::ForumDefaults {
                                media: u64::from(known.kind)
                                    == backcord_discord::forum::GUILD_MEDIA,
                                reaction: forum.reaction.as_ref().map(discord::picked_emoji),
                                by_creation: forum.by_creation,
                                gallery: forum.gallery,
                                post_slowmode: forum.post_slowmode,
                            }),
                        })
                        .map_err(|error| format!("Couldn't load the channel: {error}")),
                    None => Err(NOT_DISCORD.into()),
                };
                let _ = events.send(Event::ChannelLoaded { room, result });
                return;
            }
            DiscordCommand::CreateChannel {
                server,
                kind,
                parent,
                copy_of,
                settings: chosen,
                overwrites,
            } => {
                let guild = discord::parse_server(&server)
                    .unwrap_or_default()
                    .to_owned();
                let code = match kind {
                    ChannelKind::Text => 0,
                    ChannelKind::Voice => 2,
                    ChannelKind::Category => 4,
                    ChannelKind::Announcement => 5,
                    ChannelKind::Stage => 13,
                    ChannelKind::Forum => 15,
                };
                let overwrites: Vec<_> = overwrites
                    .into_iter()
                    .map(|overwrite| backcord_discord::ready::Overwrite {
                        id: overwrite.id,
                        member: overwrite.member,
                        allow: overwrite.allow,
                        deny: overwrite.deny,
                    })
                    .collect();
                let parent = parent.as_deref().and_then(channel);
                let copy_of = copy_of.as_deref().and_then(channel);
                let chosen = settings(&chosen, code);
                let made = discord
                    .stepping_up(|| {
                        discord.create_channel(
                            &guild,
                            code,
                            parent.as_deref(),
                            copy_of.as_deref(),
                            &chosen,
                            &overwrites,
                        )
                    })
                    .await
                    .map(|id| Some(discord::room_id(&guild, &id)));
                (made, "make the channel")
            }
            DiscordCommand::VoiceRegions { server } => {
                let guild = discord::parse_server(&server)
                    .unwrap_or_default()
                    .to_owned();
                let regions = match discord.voice_regions(&guild).await {
                    Ok(regions) => regions
                        .into_iter()
                        .map(|region| crate::chat::VoiceRegion {
                            id: region.id,
                            name: region.name,
                        })
                        .collect(),
                    Err(error) => {
                        tracing::info!(error = format!("{error:#}"), "no voice regions");
                        vec![]
                    }
                };
                let _ = events.send(Event::VoiceRegions { server, regions });
                return;
            }
            DiscordCommand::Publish { room, message } => {
                let result = match channel(&room) {
                    Some(id) => discord.publish(&id, &message).await.map_err(|error| {
                        tracing::info!(error = format!("{error:#}"), "couldn't publish");
                        "Sorry, something went wrong.".to_owned()
                    }),
                    None => Err(NOT_DISCORD.into()),
                };
                let _ = events.send(Event::Published(result));
                return;
            }
            DiscordCommand::FollowAnnouncements { room, into } => {
                let result = match (channel(&room), channel(&into)) {
                    (Some(id), Some(into)) => discord
                        .follow_announcements(&id, &into)
                        .await
                        .map_err(|error| {
                            tracing::info!(error = format!("{error:#}"), "couldn't follow");
                            // Too many webhooks in the channel chosen.
                            if backcord_discord::api::code(&error) == Some(30007) {
                                "The selected channel has too many webhooks. Please remove a webhook or select another channel.".to_owned()
                            } else {
                                "Failed to follow the channel, please try again.".to_owned()
                            }
                        }),
                    _ => Err(NOT_DISCORD.into()),
                };
                let _ = events.send(Event::FollowedAnnouncements(result));
                return;
            }
            DiscordCommand::EditChannel {
                room,
                kind,
                was,
                settings: chosen,
            } => {
                // Only the text and announcement channels' type changes.
                let code = match kind {
                    ChannelKind::Text | ChannelKind::Forum | ChannelKind::Announcement => {
                        u8::from(was.announcement == Some(true)) * 5
                    }
                    ChannelKind::Voice | ChannelKind::Stage => 2,
                    ChannelKind::Category => 4,
                };
                let (was, chosen) = (settings(&was, code), settings(&chosen, code));
                let result = match channel(&room) {
                    Some(id) => discord
                        .stepping_up(|| discord.edit_channel(&id, &was, &chosen))
                        .await
                        .map(|()| None),
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "save the channel")
            }
            DiscordCommand::DeleteChannel { room } => {
                let result = match channel(&room) {
                    Some(id) => discord
                        .stepping_up(|| discord.delete_channel(&id))
                        .await
                        .map(|()| None),
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "delete the channel")
            }
            DiscordCommand::SetVoiceStatus { room, status } => {
                let result = match channel(&room) {
                    Some(id) => {
                        let status = status.trim();
                        discord
                            .stepping_up(|| {
                                discord
                                    .set_voice_status(&id, (!status.is_empty()).then_some(status))
                            })
                            .await
                            .map(|()| None)
                    }
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "set the channel status")
            }
            DiscordCommand::EditGroup { room, name, icon } => {
                let result = match channel(&room) {
                    Some(id) => {
                        // Shaped as Discord's client sends a group's icon.
                        let picked = match icon {
                            // An empty path takes the icon away.
                            Some(path) if path.is_empty() => Ok(Some(serde_json::Value::Null)),
                            // Decoded off the threads the connection runs on.
                            Some(path) => tokio::task::spawn_blocking(move || {
                                super::own_profile::read_shaped(
                                    std::path::Path::new(&path),
                                    (1024, 1024),
                                    (80, 80),
                                    "a group icon",
                                )
                                .map(|picked| Some(super::own_profile::picture(&Some(picked))))
                            })
                            .await
                            .unwrap_or_else(|error| Err(error.to_string())),
                            None => Ok(None),
                        };
                        match picked {
                            Ok(icon) => discord
                                .edit_group(&id, name.as_deref().map(str::trim), icon)
                                .await
                                .map(|()| None),
                            Err(why) => Err(anyhow::anyhow!(why)),
                        }
                    }
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "change the group")
            }
            _ => return,
        };
        let result = result.map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "could not {what}");
            format!("Couldn't {what}: {error}")
        });
        let _ = events.send(Event::ChannelSaved(result));
    });
}

/// What a forum's settings choose for its posts, as the service takes it.
fn forum_defaults(forum: &crate::chat::ForumDefaults) -> backcord_discord::forum::Defaults {
    use backcord_discord::forum::Emoji;
    backcord_discord::forum::Defaults {
        reaction: forum.reaction.as_ref().map(|emoji| match &emoji.id {
            Some(id) => Emoji::Custom {
                id: id.clone(),
                name: emoji.name.clone(),
                animated: false,
            },
            None => Emoji::Unicode(emoji.name.clone()),
        }),
        by_creation: forum.by_creation,
        gallery: forum.gallery,
        post_slowmode: forum.post_slowmode,
    }
}

/// Gives a forum, by its room id, these tags, telling how it went.
fn save_forum_tags(
    room: String,
    tags: Vec<crate::chat::ForumTagEdit>,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    use backcord_discord::forum::{Emoji, TagEdit};
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::ForumTagsSaved {
                room,
                result: Err(why.into()),
            });
            return;
        }
    };
    let events = events.clone();
    let tags: Vec<TagEdit> = tags
        .into_iter()
        .map(|tag| TagEdit {
            id: tag.id,
            name: tag.name,
            moderated: tag.moderated,
            emoji: match (tag.emoji_id, tag.emoji_name) {
                (Some(id), name) => Some(Emoji::Custom {
                    id,
                    name: name.unwrap_or_default(),
                    animated: false,
                }),
                (None, Some(name)) if !name.is_empty() => Some(Emoji::Unicode(name)),
                _ => None,
            },
        })
        .collect();
    tokio::spawn(async move {
        let result = match discord::parse_room(&room) {
            Some((_, channel)) => {
                discord
                    .stepping_up(|| discord.edit_forum_tags(channel, &tags))
                    .await
            }
            None => Err(anyhow::anyhow!(NOT_DISCORD)),
        };
        let result = result.map_err(|error| {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not save a forum's tags"
            );
            format!("Couldn't save the tags: {error}")
        });
        let _ = events.send(Event::ForumTagsSaved { room, result });
    });
}

/// Whether `muting` mutes, and for how many seconds; none for good.
fn mute(muting: Muting) -> (bool, Option<u64>) {
    match muting {
        Muting::Off => (false, None),
        Muting::Minutes(minutes) => (true, Some(u64::from(minutes) * 60)),
        Muting::Always => (true, None),
    }
}

/// A change to notification settings as the Discord service takes it,
/// with the server's or override's `flags` the core worked out for a level
/// or an override taken off: "@mentions + Unreads" is Only @mentions with
/// an unread flag.
pub(super) fn notification_change(
    change: NotificationChange,
    flags: Option<u64>,
) -> backcord_discord::notifications::Change {
    use backcord_discord::notifications::{Change, Level};
    match change {
        NotificationChange::Mute(muting) => {
            let (muted, seconds) = mute(muting);
            Change::Mute { muted, seconds }
        }
        NotificationChange::Level(level) => {
            let level = level.map(|level| match level {
                NotifyLevel::All => Level::All,
                NotifyLevel::Hybrid | NotifyLevel::Mentions => Level::Mentions,
                NotifyLevel::Nothing => Level::Nothing,
            });
            match flags {
                Some(flags) => Change::Preset { level, flags },
                None => Change::Level(level),
            }
        }
        NotificationChange::Clear => Change::Clear {
            flags: flags.unwrap_or_default(),
        },
        NotificationChange::HideMuted(on) => Change::HideMutedChannels(on),
        NotificationChange::SuppressEveryone(on) => Change::SuppressEveryone(on),
        NotificationChange::SuppressRoles(on) => Change::SuppressRoles(on),
        NotificationChange::SuppressHighlights(on) => Change::SuppressHighlights(on),
        NotificationChange::MuteEvents(on) => Change::MuteEvents(on),
        NotificationChange::MobilePush(on) => Change::MobilePush(on),
    }
}

/// Carries out a choice from a DM's menu: a change to a relationship, a note
/// or a nickname, or to the DM itself. Each says how it went.
fn change_person(
    command: DiscordCommand,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    // What this account takes away answers by its id, whichever way it went.
    let removed = match &command {
        DiscordCommand::Relationship {
            user,
            change: RelationshipChange::Unfriend | RelationshipChange::Block,
            ..
        } => Some(user.clone()),
        DiscordCommand::CloseDm { room } => Some(room.clone()),
        _ => None,
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(match command {
                DiscordCommand::Note { user } => Event::Note {
                    user,
                    result: Err(why.into()),
                },
                DiscordCommand::SetNote { .. } | DiscordCommand::SetNickname { .. } => {
                    Event::PersonSaved(Err(why.into()))
                }
                DiscordCommand::Member { user, change, .. } if from_dialog(&change) => {
                    Event::MemberSaved {
                        user,
                        result: Err(why.into()),
                    }
                }
                _ => match removed {
                    Some(place) => Event::Removed {
                        place,
                        result: Err(why.into()),
                    },
                    None => Event::Error(why.into()),
                },
            });
            return;
        }
    };
    let events = events.clone();
    let channel = |room: &str| {
        discord::parse_room(room)
            .map(|(_, channel)| channel.to_owned())
            .unwrap_or_default()
    };
    tokio::spawn(async move {
        let (result, what) = match command {
            DiscordCommand::Note { user } => {
                let result = discord.note(&user).await.map_err(|error| error.to_string());
                let _ = events.send(Event::Note { user, result });
                return;
            }
            DiscordCommand::SetNote { user, note } => {
                let result = discord.set_note(&user, &note).await;
                let _ = events.send(Event::PersonSaved(
                    result.map_err(|error| error.to_string()),
                ));
                return;
            }
            DiscordCommand::SetNickname { user, nickname } => {
                let result = discord.set_friend_nickname(&user, &nickname).await;
                let _ = events.send(Event::PersonSaved(
                    result.map_err(|error| error.to_string()),
                ));
                return;
            }
            DiscordCommand::OwnNickname { server, user, nick } => {
                let guild = discord::parse_server(&server).unwrap_or_default();
                // Discord's words, as its `/nick` answers.
                let said = match discord.set_member_nick(guild, &user, &nick).await {
                    Err(error) => {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not change the nickname"
                        );
                        "Your nickname could not be changed on this server.".to_owned()
                    }
                    Ok(()) if nick.is_empty() => {
                        "Your nickname on this server has been reset.".to_owned()
                    }
                    Ok(()) => format!("Your nickname on this server has been changed to {nick}."),
                };
                let _ = events.send(Event::Error(said));
                return;
            }
            DiscordCommand::Member {
                server,
                user,
                change,
            } => {
                let guild = discord::parse_server(&server).unwrap_or_default();
                let dialog = from_dialog(&change);
                let (result, what) = member_change(&discord, guild, &user, change.clone()).await;
                super::paced::tell_change(
                    PacedStep::Member {
                        server: server.clone(),
                        user: user.clone(),
                        change,
                    },
                    result.is_ok(),
                    &events,
                );
                if !dialog {
                    (result, what)
                } else {
                    if let Err(error) = &result {
                        tracing::warn!(error = format!("{error:#}"), "could not {what}");
                    }
                    let result = result.map_err(|error| format!("Could not {what}: {error}"));
                    let _ = events.send(Event::MemberSaved { user, result });
                    return;
                }
            }
            DiscordCommand::Relationship {
                user,
                change,
                location,
            } => match change {
                RelationshipChange::Unfriend => {
                    (discord.unfriend(&user, location).await, "remove the friend")
                }
                RelationshipChange::Block => {
                    (discord.block(&user, true, location).await, "block them")
                }
                RelationshipChange::Unblock => {
                    (discord.block(&user, false, location).await, "unblock them")
                }
                RelationshipChange::Ignore => (discord.ignore(&user, true).await, "ignore them"),
                RelationshipChange::Unignore => {
                    (discord.ignore(&user, false).await, "stop ignoring them")
                }
            },
            DiscordCommand::CloseDm { room } => {
                (discord.close_dm(&channel(&room)).await, "close the DM")
            }
            DiscordCommand::Notifications {
                place,
                change,
                flags,
            } => {
                let (guild, channel) = match discord::parse_room(&place) {
                    Some((guild, channel)) => (guild, Some(channel)),
                    None => (discord::parse_server(&place).unwrap_or_default(), None),
                };
                let result = discord
                    .change_notifications(guild, channel, notification_change(change, flags))
                    .await;
                (result, "change the notification settings")
            }
            DiscordCommand::ThreadNotifications { room, change } => {
                let result = discord
                    .change_thread_notifications(&channel(&room), notification_change(change, None))
                    .await;
                (result, "change the thread's notification settings")
            }
            DiscordCommand::PinChannel { room, flags } => {
                let result = match discord::parse_room(&room) {
                    Some((guild, channel)) => discord.channel_flags(guild, channel, flags).await,
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                let pinned = flags & backcord_discord::notifications::PINNED != 0;
                (
                    result,
                    if pinned {
                        "pin the channel"
                    } else {
                        "unpin the channel"
                    },
                )
            }
            DiscordCommand::MoveChannels {
                server,
                placements,
                lock,
            } => {
                let id = |room: &str| {
                    discord::parse_room(room).map_or_else(String::new, |(_, id)| id.to_owned())
                };
                let placements: Vec<_> = placements
                    .iter()
                    .map(|placement| backcord_discord::ready::Placement {
                        id: id(&placement.room),
                        position: placement.position,
                        parent: placement
                            .parent
                            .as_ref()
                            .map(|parent| parent.as_deref().map(id)),
                    })
                    .collect();
                let lock = lock.as_deref().map(id);
                let result = match discord::parse_server(&server) {
                    Some(guild) => {
                        discord
                            .stepping_up(|| {
                                discord.move_channels(guild, placements.clone(), lock.as_deref())
                            })
                            .await
                    }
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "move the channel")
            }
            DiscordCommand::FollowChannel { room, flags } => {
                let result = match discord::parse_room(&room) {
                    Some((guild, channel)) => discord.channel_flags(guild, channel, flags).await,
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                let followed = backcord_discord::notifications::Override {
                    flags,
                    ..Default::default()
                }
                .followed();
                (
                    result,
                    if followed {
                        "add it to the channel list"
                    } else {
                        "remove it from the channel list"
                    },
                )
            }
            DiscordCommand::ShowAllChannels {
                server,
                flags,
                follow,
            } => {
                let result = match discord::parse_server(&server) {
                    Some(guild) => discord.show_all_channels(guild, flags, &follow).await,
                    None => Err(anyhow::anyhow!(NOT_DISCORD)),
                };
                (result, "change which channels show")
            }
            DiscordCommand::JoinThread {
                room,
                join,
                reopen,
                location,
            } => (
                if join && reopen {
                    discord.join_closed_thread(&channel(&room), location).await
                } else {
                    discord.join_thread(&channel(&room), join, location).await
                },
                if join {
                    "join the thread"
                } else {
                    "leave the thread"
                },
            ),
            DiscordCommand::ThreadState {
                room,
                archived,
                locked,
            } => (
                discord
                    .set_thread_state(&channel(&room), archived, locked)
                    .await,
                match (archived, locked) {
                    (_, Some(true)) => "lock the thread",
                    (_, Some(false)) => "unlock the thread",
                    (Some(true), None) => "close the thread",
                    _ => "open the thread",
                },
            ),
            DiscordCommand::Mute { room, muting } => {
                let (muted, seconds) = mute(muting);
                let result = discord.mute_private(&channel(&room), muted, seconds).await;
                (
                    result,
                    if muted {
                        "mute the DM"
                    } else {
                        "unmute the DM"
                    },
                )
            }
            _ => return,
        };
        let result = result.map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "could not {what}");
            format!("Could not {what}: {error}")
        });
        match (removed, result) {
            (Some(place), result) => {
                let _ = events.send(Event::Removed { place, result });
            }
            (None, Err(why)) => {
                let _ = events.send(Event::Error(why));
            }
            (None, Ok(())) => {}
        }
    });
}

/// Makes one change to a member of the server `guild`, confirmed with
/// two-factor authentication when the server asks for it; what it was
/// doing, for an error to say. A paced bulk action
/// ([`super::paced`]) makes its changes through it too.
pub(super) async fn member_change(
    discord: &Discord,
    guild: &str,
    user: &str,
    change: MemberChange,
) -> (anyhow::Result<()>, &'static str) {
    match change {
        MemberChange::Nickname(nick) => (
            discord
                .stepping_up(|| discord.set_member_nick(guild, user, &nick))
                .await,
            "change the nickname",
        ),
        MemberChange::Role { role, add } => (
            discord
                .stepping_up(|| discord.member_role(guild, user, &role, add))
                .await,
            if add {
                "give the role"
            } else {
                "take the role away"
            },
        ),
        MemberChange::Timeout { until_ms, reason } => (
            discord
                .stepping_up(|| discord.time_out(guild, user, until_ms, &reason))
                .await,
            if until_ms.is_some() {
                "time them out"
            } else {
                "remove the timeout"
            },
        ),
        MemberChange::Kick { reason } => (
            discord
                .stepping_up(|| discord.kick(guild, user, &reason))
                .await,
            "kick them",
        ),
        MemberChange::Ban {
            delete_seconds,
            reason,
        } => (
            discord
                .stepping_up(|| discord.ban(guild, user, delete_seconds, &reason))
                .await,
            "ban them",
        ),
        MemberChange::Unban { reason } => (
            discord
                .stepping_up(|| discord.lift_own_ban(guild, user, &reason))
                .await,
            "unban them",
        ),
        MemberChange::ServerMute(mute) => (
            discord
                .stepping_up(|| discord.server_mute(guild, user, mute))
                .await,
            if mute {
                "server mute them"
            } else {
                "unmute them"
            },
        ),
        MemberChange::ServerDeafen(deaf) => (
            discord
                .stepping_up(|| discord.server_deafen(guild, user, deaf))
                .await,
            if deaf {
                "server deafen them"
            } else {
                "undeafen them"
            },
        ),
        MemberChange::Move(to) => {
            let channel = to
                .as_deref()
                .and_then(discord::parse_room)
                .map(|(_, channel)| channel);
            (
                discord
                    .stepping_up(|| discord.move_member(guild, user, channel))
                    .await,
                if to.is_some() {
                    "move them"
                } else {
                    "disconnect them"
                },
            )
        }
    }
}

/// Forum posts' first messages from Discord, by room id, as their cards
/// show them.
fn post_starters(
    server: &backcord_discord::ready::Server,
    names: &backcord_discord::message::Names,
    starters: &backcord_discord::service::Starters,
) -> crate::chat::PostStarters {
    starters
        .iter()
        .map(|(post, starter)| {
            (
                discord::room_id(&server.id, post),
                starter
                    .as_ref()
                    .map(|starter| discord::post_starter(server, names, starter)),
            )
        })
        .collect()
}

/// The places used as [`Event::PlacesUsed`] carries them.
pub(super) fn places_used(
    places: Vec<(String, backcord_discord::frecency::Uses)>,
) -> Vec<(String, crate::chat::PlaceUses)> {
    places
        .into_iter()
        .map(|(id, uses)| {
            let uses = crate::chat::PlaceUses {
                total: uses.total,
                recent: uses.recent,
            };
            (id, uses)
        })
        .collect()
}

/// The favourite and used emoji, as the application keeps them.
pub(super) fn emojis(emojis: backcord_discord::frecency::Emojis) -> crate::chat::DiscordEmojis {
    crate::chat::DiscordEmojis {
        favorites: emojis.favorites,
        used: emojis.used.map(places_used),
        reactions: emojis.reactions.map(places_used),
    }
}

/// What an invite shows, as the application keeps it.
fn invite_preview(preview: &backcord_discord::invite::Preview) -> InvitePreview {
    InvitePreview {
        code: preview.code.clone(),
        server: discord::server_id(&preview.guild),
        name: preview.name.clone(),
        icon: preview.icon.clone(),
        room: discord::room_id(&preview.guild, &preview.channel),
        channel: preview.channel_name.clone(),
        channel_type: preview.channel_type,
        voice: preview.voice(),
        members: preview.members,
        online: preview.online,
        expires: preview.expires,
        inviter: preview.inviter.clone(),
        description: preview.description.clone(),
        background: preview.background.clone(),
        verified: preview.verified,
    }
}

fn event_preview(preview: &backcord_discord::scheduled_event::Preview) -> EventPreview {
    EventPreview {
        event: preview.id.clone(),
        guild: preview.guild.clone(),
        name: preview.name.clone(),
        description: preview.description.clone(),
        starts_at: unix_seconds(&preview.starts_at),
        ends_at: preview.ends_at.as_deref().map(unix_seconds),
        room: preview
            .channel
            .as_deref()
            .map(|channel| discord::room_id(&preview.guild, channel)),
        location: preview.location.clone(),
        creator: preview.creator.clone(),
        interested_count: preview.interested_count,
        active: preview.active,
        over: preview.over,
        interested: preview.interested,
    }
}

/// A Discord timestamp in Unix seconds; 0 for one Discord wrote oddly.
fn unix_seconds(timestamp: &str) -> u64 {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|time| u64::try_from(time.timestamp()).unwrap_or_default())
        .unwrap_or_default()
}

fn gift_preview(preview: backcord_discord::gift::Preview) -> GiftPreview {
    GiftPreview {
        name: preview.name,
        plan: preview.plan,
        gifter: preview.gifter,
        redeemed: preview.redeemed,
        spent: preview.spent,
        in_discord: preview.in_discord,
    }
}

fn oauth_preview(
    query: &str,
    preview: &backcord_discord::oauth::Preview,
    request: &backcord_discord::oauth::Request,
) -> OAuthPreview {
    OAuthPreview {
        query: query.to_owned(),
        name: preview.name.clone(),
        about: preview.about.clone(),
        icon: preview.icon.clone(),
        bot: preview.bot.clone(),
        wants: request
            .scopes
            .iter()
            .filter_map(|scope| backcord_discord::oauth::scope_wants(scope))
            .collect(),
        permissions: request.permissions,
        controls_client: request.controls_client(),
        authorized: preview.authorized,
        redirect: preview.redirect_uri.clone(),
        guild_install: request.guild_install(),
        guild_locked: request.guild_locked,
        wanted_guild: request.guild.clone(),
        guilds: preview
            .guilds
            .iter()
            .map(|guild| OAuthGuild {
                id: guild.id.clone(),
                name: guild.name.clone(),
                icon: guild.icon.clone(),
                can_add: guild.can_add,
            })
            .collect(),
    }
}

/// Fetches the Activity panel's feed, retrying as Discord's client does, and
/// says when to ask again if the feed doesn't leave that to Discord.
async fn activity_feed(discord: Discord, events: UnboundedSender<Event>) {
    let mut retries = [1, 2, 4, 8].into_iter();
    let feed = loop {
        match discord.activity_feed().await {
            Ok(feed) => break feed,
            Err(error) => {
                tracing::warn!(%error, "could not fetch the Discord activity feed");
                let Some(minutes) = retries.next() else {
                    let _ = events.send(Event::ActivityFeed(Arc::default()));
                    return;
                };
                tokio::time::sleep(Duration::from_secs(minutes * 60)).await;
            }
        }
    };
    drop(discord);
    let _ = events.send(Event::ActivityFeed(feed.entries));
    if feed.stale_after_ms.is_none() {
        let wait = feed.wait_ms.unwrap_or(FEED_WAIT_MS).max(FEED_LEAST_WAIT_MS);
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let _ = events.send(Event::ActivityFeedDue);
    }
}

/// How long until asking again when Discord doesn't say, in milliseconds.
const FEED_WAIT_MS: u64 = 5 * 60 * 1000;
/// The least wait however Discord answers, in milliseconds.
const FEED_LEAST_WAIT_MS: u64 = 60 * 1000;

/// The most messages the inbox shows of each channel.
const INBOX_EACH: usize = 5;

/// How many of the inbox's rooms are asked about at once.
const INBOX_AT_ONCE: usize = 4;

/// Asks about each of `rooms` with `ask`, a few at once, telling `came` of
/// each as it answers; then all of them, in the rooms' order, or why, if
/// nothing came. None once nobody waits, which asks about no more.
async fn unread_rooms<Asked>(
    rooms: Vec<(String, Option<String>)>,
    wanted: &crate::chat::Wanted,
    ask: impl Fn((String, Option<String>)) -> Asked,
    came: impl Fn(&str, &[InboxMessage]),
) -> Option<Result<Vec<InboxMessage>, String>>
where
    Asked: Future<Output = Option<(String, Result<Vec<InboxMessage>, String>)>>,
{
    use futures_util::StreamExt;
    let (ask, came) = (&ask, &came);
    let rooms = rooms.into_iter().take(crate::chat::INBOX_ROOMS);
    let mut answers: Vec<(usize, Result<Vec<InboxMessage>, String>)> =
        futures_util::stream::iter(rooms.enumerate())
            .map(|(at, room)| async move {
                if !wanted.still() {
                    return None;
                }
                let (room, found) = ask(room).await?;
                if let Ok(messages) = &found
                    && wanted.still()
                {
                    came(&room, messages);
                }
                Some((at, found))
            })
            .buffer_unordered(INBOX_AT_ONCE)
            .filter_map(std::future::ready)
            .collect()
            .await;
    if !wanted.still() {
        return None;
    }
    answers.sort_by_key(|(at, _)| *at);
    let (mut all, mut failed) = (Vec::new(), None);
    for (_, found) in answers {
        match found {
            Ok(messages) => all.extend(messages),
            Err(error) => failed = Some(error),
        }
    }
    Some(match failed {
        Some(error) if all.is_empty() => Err(error),
        _ => Ok(all),
    })
}

/// The inbox's messages: those that mention this account, or the newest
/// unread of each of `rooms` after the one last read there.
fn inbox(
    mentions: bool,
    rooms: Vec<(String, Option<String>)>,
    filter: crate::chat::MentionFilter,
    wanted: crate::chat::Wanted,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Inbox {
                mentions,
                filter,
                result: Err(why.into()),
            });
            return;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let result = if mentions {
            discord
                .recent_mentions(filter.everyone, filter.roles, filter.server.as_deref())
                .await
                .map(|found| {
                    found
                        .iter()
                        .filter_map(|value| inbox_message(&discord, value, None))
                        .collect()
                })
                .map_err(|error| error.to_string())
        } else {
            let ask = |(room, after): (String, Option<String>)| {
                let discord = &discord;
                async move {
                    let found = newest_unread(discord, &room, after.as_deref()).await?;
                    Some((room, found))
                }
            };
            let came = |room: &str, messages: &[InboxMessage]| {
                let _ = events.send(Event::InboxRoom {
                    room: room.to_owned(),
                    messages: messages.to_vec(),
                });
            };
            match unread_rooms(rooms, &wanted, ask, came).await {
                Some(result) => result,
                None => return,
            }
        };
        if let Err(error) = &result {
            tracing::warn!(%error, "could not load the inbox");
        }
        let _ = events.send(Event::Inbox {
            mentions,
            filter,
            result,
        });
    });
}

/// The newest unread messages of `room`, after the one last read there, the
/// oldest first; none for a room that isn't Discord's.
async fn newest_unread(
    discord: &Discord,
    room: &str,
    after: Option<&str>,
) -> Option<Result<Vec<InboxMessage>, String>> {
    let (_, channel) = discord::parse_room(room)?;
    let after: Option<u64> = after
        .and_then(|item| item.strip_prefix("d:"))
        .and_then(|id| id.parse().ok());
    // The newest page, not the one right after the last read: with more
    // unread than a page, that would be the oldest.
    let page = match discord.messages_after(channel, None).await {
        Ok(page) => page,
        Err(error) => return Some(Err(error.to_string())),
    };
    let unread = |value: &&serde_json::Value| {
        after.is_none_or(|after| {
            value["id"]
                .as_str()
                .and_then(|id| id.parse::<u64>().ok())
                .is_some_and(|id| id > after)
        })
    };
    let mut found: Vec<InboxMessage> = page
        .iter()
        .filter(unread)
        .filter_map(|value| inbox_message(discord, value, Some(room)))
        .collect();
    found.sort_by_key(|message| message.at);
    let skip = found.len().saturating_sub(INBOX_EACH);
    Some(Ok(found.split_off(skip)))
}

/// A channel's pins as they come: the pages one after another, each shown at
/// once, and their pictures beside them as they arrive.
struct PinsComing<'a> {
    room: &'a str,
    events: &'a UnboundedSender<Event>,
    shown: std::sync::Mutex<Vec<crate::chat::ChatMessage>>,
}

impl PinsComing<'_> {
    /// Changes the pins that came, and shows them all.
    fn change<T>(&self, change: impl FnOnce(&mut Vec<crate::chat::ChatMessage>) -> T) -> T {
        let mut shown = self
            .shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let changed = change(&mut shown);
        let _ = self.events.send(Event::Pins {
            room: self.room.to_owned(),
            result: Ok(shown.clone()),
        });
        changed
    }
}

/// Lists the pins of `channel` of `guild`, which is `room`. A slow picture
/// holds back neither the others nor the next page.
async fn list_pins(
    discord: &Discord,
    previews: &SharedPreviews,
    (guild, channel): (&str, &str),
    room: &str,
    events: &UnboundedSender<Event>,
) {
    let list = &PinsComing {
        room,
        events,
        shown: std::sync::Mutex::default(),
    };
    let (listed, mut pages) =
        tokio::sync::mpsc::unbounded_channel::<(usize, Vec<Message>, Vec<ChatMessage>)>();
    // It owns `listed`: the pictures end with the last page's.
    let ask = async move {
        let mut before: Option<String> = None;
        // Most channels have one page; the rest follow, up to as many as a
        // channel holds.
        for page in 0..PIN_PAGES {
            let asked = discord.pins_page(guild, channel, before.as_deref()).await;
            let (pins, next) = match asked {
                Ok(page) => page,
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "could not list pins");
                    // Those that came stay.
                    if page == 0 {
                        let _ = events.send(Event::Pins {
                            room: room.to_owned(),
                            result: Err(error.to_string()),
                        });
                    }
                    return;
                }
            };
            let found = found_in(discord, room, &pins);
            let from = list.change(|shown| {
                let from = shown.len();
                shown.extend_from_slice(&found);
                from
            });
            let _ = listed.send((from, pins, found));
            before = next;
            if before.is_none() {
                return;
            }
        }
    };
    let pictures = async {
        while let Some((from, pins, mut found)) = pages.recv().await {
            let mut show = |found: &[crate::chat::ChatMessage]| {
                list.change(|shown| shown[from..from + found.len()].clone_from_slice(found));
            };
            with_previews(discord, previews, &pins, &mut found, &mut show).await;
            show(&found);
        }
    };
    tokio::join!(ask, pictures);
}

/// How many of a room's newest messages Channel Peek shows.
const PEEKED: usize = 15;

/// Reads the newest messages of `room`, the oldest first, and nothing else:
/// Discord isn't told they were seen.
fn peek(room: String, discord: Result<&Discord, &str>, events: &UnboundedSender<Event>) {
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Peeked {
                room,
                result: Err(why.into()),
            });
            return;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let Some((_, channel)) = discord::parse_room(&room) else {
            return;
        };
        let result = match discord.messages_after(channel, None).await {
            Ok(page) => {
                let mut found: Vec<InboxMessage> = page
                    .iter()
                    .filter_map(|value| inbox_message(&discord, value, Some(&room)))
                    .collect();
                found.sort_by_key(|message| message.at);
                let skip = found.len().saturating_sub(PEEKED);
                Ok(found.split_off(skip))
            }
            Err(error) => {
                tracing::warn!(%error, "could not peek a channel");
                Err(error.to_string())
            }
        };
        let _ = events.send(Event::Peeked { room, result });
    });
}

/// The picture an inbox row shows, its first image neither a spoiler nor
/// marked as sensitive, and how many more files it carries: of those
/// attached, not link previews or stickers.
pub(super) fn inbox_files(
    attachments: &[backcord_discord::message::Attachment],
) -> (Option<(String, u32, u32)>, usize) {
    let mut attached = attachments
        .iter()
        .filter(|file| file.shown == backcord_discord::message::Shown::Message);
    let files = attached.clone().count();
    let picture = attached
        .find(|file| file.image && !file.spoiler && !file.sensitive.any())
        .map(|file| {
            let (width, height) = file.dimensions.unwrap_or((400, 300));
            (
                file.preview_url
                    .clone()
                    .unwrap_or_else(|| file.url.to_string()),
                width,
                height,
            )
        });
    let more = files - usize::from(picture.is_some());
    (picture, more)
}

/// A message as the inbox shows it, in `room` or the room of its channel.
pub(super) fn inbox_message(
    discord: &Discord,
    value: &serde_json::Value,
    room: Option<&str>,
) -> Option<InboxMessage> {
    let message = backcord_discord::message::parse(value)?;
    if message.system.is_some() {
        return None;
    }
    let guild = value["guild_id"].as_str();
    let room = match room {
        Some(room) => room.to_owned(),
        None => discord::room_id(guild.unwrap_or(discord::DM_GUILD), &message.channel_id),
    };
    let (picture, files) = inbox_files(&message.attachments);
    let mut raw = backcord_discord::message::without_sound_tags(&message.content).into_owned();
    if raw.is_empty()
        && let Some(embed) = value["embeds"].as_array().and_then(|embeds| embeds.first())
    {
        raw = [embed["title"].as_str(), embed["description"].as_str()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n");
    }
    // As the timeline writes it, by the names known in its server.
    let place = discord::parse_room(&room).map_or(discord::DM_GUILD, |(guild, _)| guild);
    let raw = named_by(&raw, value, |id| discord.name(place, id).is_some());
    let snapshot = discord.snapshots().borrow().clone();
    let server = snapshot
        .servers
        .iter()
        .find(|server| server.id == place)
        .map(|server| &*server.server);
    let (text, mentions) = rendered(discord, server, &raw);
    let kind = if message.poll.is_some() {
        Some("Poll")
    } else {
        message
            .attachments
            .iter()
            .any(|file| file.shown == backcord_discord::message::Shown::Sticker)
            .then_some("Sticker")
    };
    Some(InboxMessage {
        at: backcord_discord::message::snowflake_ms(&message.id),
        avatar: Some(discord.avatar(guild, &message.author_id)),
        id: message.id,
        room,
        author: message.author,
        author_id: message.author_id,
        text,
        mentions,
        kind,
        picture,
        files,
    })
}

/// Discord's markup with the people in it whom the message names, and
/// BACKCORD doesn't know, by the name the message gives them; `known` says
/// by id whom it knows.
fn named_by(content: &str, value: &serde_json::Value, known: impl Fn(&str) -> bool) -> String {
    let mut text = content.to_owned();
    for person in value["mentions"].as_array().into_iter().flatten() {
        let Some(id) = person["id"].as_str().filter(|id| !known(id)) else {
            continue;
        };
        let name = person["global_name"]
            .as_str()
            .or_else(|| person["username"].as_str())
            .unwrap_or("someone");
        for marker in [format!("<@{id}>"), format!("<@!{id}>")] {
            text = text.replace(&marker, &format!("@{name}"));
        }
    }
    text
}

#[cfg(test)]
mod inbox_tests {
    use std::{
        cell::{Cell, RefCell},
        time::Duration,
    };

    use super::{INBOX_AT_ONCE, InboxMessage, named_by, unread_rooms};
    use crate::chat::Wait;

    fn rooms(count: usize) -> Vec<(String, Option<String>)> {
        (0..count).map(|at| (format!("r{at}"), None)).collect()
    }

    fn said(room: &str) -> Vec<InboxMessage> {
        vec![InboxMessage {
            id: format!("in {room}"),
            room: room.into(),
            ..InboxMessage::default()
        }]
    }

    /// Each unread chat is told of as it answers, a slow one holding up
    /// none; few are asked at once, and all of them come in their order.
    #[tokio::test]
    async fn each_unread_chat_is_told_of_as_it_answers() {
        let wait = Wait::default();
        let (now, most) = (Cell::new(0_usize), Cell::new(0_usize));
        let told = RefCell::new(Vec::new());
        let ask = |(room, _): (String, Option<String>)| {
            let (now, most) = (&now, &most);
            async move {
                now.set(now.get() + 1);
                most.set(most.get().max(now.get()));
                let slow = if room == "r0" { 200 } else { 5 };
                tokio::time::sleep(Duration::from_millis(slow)).await;
                now.set(now.get() - 1);
                let found = match room.as_str() {
                    "r2" => Err("busy".to_owned()),
                    _ => Ok(said(&room)),
                };
                Some((room, found))
            }
        };
        let came = |room: &str, messages: &[InboxMessage]| {
            assert_eq!(messages, said(room));
            told.borrow_mut().push(room.to_owned());
        };
        let all = unread_rooms(rooms(9), &wait.wanted(), ask, came).await;
        let all = all.expect("waited for").expect("some came");
        let order: Vec<&str> = all.iter().map(|message| message.room.as_str()).collect();
        assert_eq!(order, ["r0", "r1", "r3", "r4", "r5", "r6", "r7", "r8"]);
        assert_eq!(most.get(), INBOX_AT_ONCE);
        assert_eq!(told.borrow().len(), 8);
        assert_eq!(told.borrow().last().map(String::as_str), Some("r0"));
    }

    /// Once the Unreads are left, chats not asked about yet aren't, and
    /// nothing is told of; with every chat refused, it says why.
    #[tokio::test]
    async fn unread_chats_are_asked_about_only_while_someone_waits() {
        let wait = RefCell::new(Some(Wait::default()));
        let wanted = wait.borrow().as_ref().expect("waiting").wanted();
        let asked = Cell::new(0_usize);
        let ask = |(room, _): (String, Option<String>)| {
            asked.set(asked.get() + 1);
            // Left as the first few are asked about.
            *wait.borrow_mut() = None;
            std::future::ready(Some((room.clone(), Ok(said(&room)))))
        };
        let came = |room: &str, _: &[InboxMessage]| panic!("{room} told of");
        assert!(unread_rooms(rooms(9), &wanted, ask, came).await.is_none());
        assert_eq!(asked.get(), 1);

        let wait = Wait::default();
        let ask = |(room, _): (String, Option<String>)| {
            std::future::ready(Some((room, Err("busy".to_owned()))))
        };
        let result = unread_rooms(rooms(3), &wait.wanted(), ask, |_, _| {}).await;
        assert_eq!(result, Some(Err("busy".to_owned())));
    }

    #[test]
    fn people_unknown_go_by_the_name_the_message_gives() {
        let value = serde_json::json!({"mentions": [
            {"id": "1", "username": "ann", "global_name": "Ann"},
            {"id": "2", "username": "bob"},
        ]});
        assert_eq!(
            named_by("<@1> <@!2> <@3> <:pog:5>", &value, |id| id == "1"),
            "<@1> @bob <@3> <:pog:5>",
            "the rest is left for the names BACKCORD knows"
        );
    }
}
