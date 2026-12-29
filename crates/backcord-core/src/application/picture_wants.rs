//! Which pictures the screen needs now: the lists that decide what is
//! fetched and what is let go of.

use super::*;

/// DM pictures downloaded for the list. An account can have hundreds of
/// DMs, and the ones further down keep their initials.
const LISTED_PICTURES: usize = 150;
/// The people of a voice channel or of the call whose pictures are asked for
/// here, the call's speakers first: a stage may have thousands listening, and
/// the window names those past these as they come near its view.
pub(super) const CALL_PICTURES: usize = 150;
/// Server icons and avatars kept beyond those on screen. One is 64 KB
/// decoded, and the window keeps a copy of each it shows. The rail, the DMs
/// listed, a member list and a timeline show a few hundred at most.
pub(super) const KEPT_PICTURES: usize = 400;
/// The bytes of pictures that arrive before those off screen go, however few
/// they are: a card's banner or a Shop picture takes as much as ten avatars.
/// More than [`KEPT_PICTURES`] avatars take, so these go by their number.
pub(super) const KEPT_PICTURE_BYTES: usize = 32 * 1024 * 1024;
/// The bytes of custom emoji's pictures from which those nothing shows go,
/// about 500 of them: scrolling through chats full of emoji kept each one
/// until an emoji picker closed.
pub(super) const KEPT_EMOJI_BYTES: usize = 8 * 1024 * 1024;
/// Timeline rows either side of those on screen whose avatars stay when
/// pictures go.
const PICTURED_AROUND: usize = 30;

/// Where the messages on screen are in `timeline`: from the first to the
/// last of `visible`, the items the timeline said show; none before it said,
/// or once they've gone.
pub(super) fn visible_range(
    timeline: &[Arc<ChatMessage>],
    visible: &[String],
) -> Option<std::ops::RangeInclusive<usize>> {
    let (first, last) = visible.first().zip(visible.last())?;
    let first = timeline.iter().position(|message| &message.item == first)?;
    let last = timeline.iter().position(|message| &message.item == last)?;
    (first <= last).then_some(first..=last)
}

/// Of a timeline, the rows on screen and those [`PICTURED_AROUND`] either
/// side; with none known on screen, all of it when `all_if_unknown`, else
/// none.
pub(super) fn nearby_timeline<'a>(
    timeline: &'a [Arc<ChatMessage>],
    visible: &[String],
    all_if_unknown: bool,
) -> &'a [Arc<ChatMessage>] {
    match visible_range(timeline, visible) {
        Some(range) => {
            let start = range.start().saturating_sub(PICTURED_AROUND);
            &timeline[start..(range.end() + 1 + PICTURED_AROUND).min(timeline.len())]
        }
        None if all_if_unknown => timeline,
        None => &timeline[..0],
    }
}

/// The Discord server call `call` is connected to, as its server and
/// channel ids; see [`AppState::connected_server_call`].
pub(super) fn server_call(call: &voice::State) -> Option<(String, String)> {
    call.room
        .as_deref()
        .filter(|_| call.phase == voice::Phase::Connected)
        .and_then(crate::discord::parse_room)
        .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()))
}

/// The open server's banner, and its moving one, which top its channel list.
pub(super) fn open_server_banners(state: &AppState) -> Vec<String> {
    let Navigation::Server(open) = &state.navigation else {
        return Vec::new();
    };
    state
        .servers
        .iter()
        .filter(|server| &server.id == open)
        .filter_map(|server| server.banner.as_deref())
        .flat_map(|banner| [Some(banner.to_owned()), chat::moving_banner(banner)])
        .flatten()
        .collect()
}

/// The server icons and avatars on screen: the rail, the first DMs listed,
/// the first [`CALL_PICTURES`] people in each listed voice channel and in the
/// call, `timeline` (with the
/// servers on its invites' cards) and the member list, profiles and people to start a DM with, with the server tags
/// and role icons by their names. Without `list_avatars`, it leaves out
/// those the UI's virtualized rows ask for; without `rooms`, the people in
/// the rooms in scope, which take going through every room.
pub(super) fn pictures_on_screen<'a>(
    state: &'a AppState,
    timeline: &'a [Arc<ChatMessage>],
    list_avatars: bool,
    rooms: bool,
) -> impl Iterator<Item = &'a str> {
    let cosmetics = state.cosmetics;
    state
        .servers
        .iter()
        .filter(move |_| list_avatars)
        .filter_map(|server| server.icon.as_deref())
        .chain(state.account_avatar.as_deref())
        // Switch Accounts' list: each saved account's avatar, which nothing
        // else on screen may ask for.
        .chain(
            state
                .saved_accounts
                .iter()
                .filter_map(|saved| saved.avatar.as_deref()),
        )
        .chain(cosmetics.decoration(state.account_decoration.as_deref()))
        .chain(
            state
                .account_profile
                .iter()
                .filter_map(|profile| profile.banner.as_deref()),
        )
        .chain(
            state
                .account_nameplate
                .as_ref()
                .filter(|_| !state.hide_nameplates)
                .map(|plate| &*plate.picture),
        )
        .chain(
            list_avatars
                .then(|| state.scoped_rooms())
                .into_iter()
                .flatten()
                .flat_map(move |room| {
                    [
                        room.avatar.as_deref(),
                        cosmetics.decoration(room.decoration.as_deref()),
                        tag_badge(cosmetics, &room.tag),
                    ]
                    .into_iter()
                    .chain(
                        room.people
                            .iter()
                            .map(move |person| tag_badge(cosmetics, &person.tag)),
                    )
                })
                .flatten()
                .take(LISTED_PICTURES),
        )
        .chain(
            state
                .selected_room()
                .and_then(|room| room.avatar.as_deref()),
        )
        // The other DMs' nameplates are the rows' in view, which the window
        // names.
        .chain(
            state
                .selected_room()
                .filter(|_| !state.hide_nameplates)
                .and_then(|room| room.nameplate.as_ref())
                .map(|plate| &*plate.picture),
        )
        .chain(
            state
                .friend_requests
                .iter()
                .filter(move |_| list_avatars)
                .filter(|_| state.navigation == Navigation::DirectMessages)
                .filter_map(|request| request.avatar.as_deref()),
        )
        .chain(
            state
                .friends
                .iter()
                .filter(move |_| list_avatars)
                .filter(|_| state.dm_screen == Some(DmScreen::Friends))
                .flat_map(move |friend| {
                    [
                        friend.avatar.as_deref(),
                        cosmetics.decoration(friend.decoration.as_deref()),
                    ]
                })
                .flatten(),
        )
        // The friends Select Friends lists, and who calls: both show
        // whatever else is on screen.
        .chain(
            state
                .add_people
                .iter()
                .flat_map(move |_| state.friends.iter())
                .filter_map(|friend| friend.avatar.as_deref()),
        )
        .chain(
            state
                .rooms
                .iter()
                .filter(|room| room.incoming)
                .filter_map(|room| room.avatar.as_deref()),
        )
        // The server dialogs': the people Invite lists, the server Join a
        // Server would join, Explore servers' icons and a joining server's
        // question emoji. Without them the pictures they show would go as
        // others came, and be asked for again: they'd blink.
        .chain(state.invite.iter().flat_map(|invite| {
            invite
                .people
                .iter()
                .filter_map(|person| person.avatar.as_deref())
        }))
        .chain(
            state
                .join
                .iter()
                .filter_map(|join| join.preview.as_ref()?.icon.as_deref()),
        )
        .chain(state.explore.iter().flat_map(|explore| {
            explore
                .servers
                .iter()
                .filter_map(|server| server.icon.as_deref())
        }))
        .chain(state.quests.pictures())
        // The Shop's cards in view and a screen away, and what they play:
        // without them they'd go as others came, be asked for again and
        // blink.
        .chain(state.shop.pictures(state.shop_shown()))
        .chain(
            state
                .membership
                .iter()
                .filter_map(|dialog| dialog.gate.as_ref())
                .flat_map(|gate| &gate.questions)
                .flat_map(|question| &question.options)
                .filter_map(|option| option.emoji_picture.as_deref()),
        )
        .chain(state.server_settings.iter().flat_map(|settings| {
            let (first, second) = match &settings.page {
                Some(server_settings::Page::Profile(page)) => (page.original.icon.as_deref(), None),
                Some(server_settings::Page::ServerTag(page)) => {
                    (page.original.badge_url.as_deref(), None)
                }
                Some(server_settings::Page::BoostPerks(page)) => (
                    page.original.banner.as_deref(),
                    page.original.splash.as_deref(),
                ),
                Some(
                    server_settings::Page::Engagement(_)
                    | server_settings::Page::Emoji(_)
                    | server_settings::Page::Stickers(_)
                    | server_settings::Page::Members(_)
                    | server_settings::Page::Roles(_)
                    | server_settings::Page::Invites(_)
                    | server_settings::Page::Access(_)
                    | server_settings::Page::Safety(_)
                    | server_settings::Page::AutoMod(_)
                    | server_settings::Page::AuditLog(_)
                    | server_settings::Page::Webhooks(_)
                    | server_settings::Page::Soundboard(_)
                    | server_settings::Page::Applications(_)
                    | server_settings::Page::Community(_)
                    | server_settings::Page::WelcomeScreen(_)
                    | server_settings::Page::Onboarding(_)
                    | server_settings::Page::Template(_)
                    | server_settings::Page::Official(_)
                    | server_settings::Page::Insights(_)
                    | server_settings::Page::ModBoard(_)
                    | server_settings::Page::Backup(_)
                    | server_settings::Page::Bans(_),
                )
                | None => (None, None),
            };
            // The page of Bans shown.
            let banned = match &settings.page {
                Some(server_settings::Page::Bans(page)) => page.on_page(),
                _ => vec![],
            }
            .into_iter()
            .map(|ban| ban.user.avatar.as_str());
            // The page of Members shown, and Invites' inviters.
            let listed = match &settings.page {
                Some(server_settings::Page::Members(page)) => page.on_page(),
                _ => &[],
            }
            .iter()
            .map(|member| member.person.avatar.as_str());
            let inviters = match &settings.page {
                Some(server_settings::Page::Invites(page)) => page.invites.as_slice(),
                _ => &[],
            }
            .iter()
            .filter_map(|invite| invite.inviter.as_ref())
            .map(|inviter| inviter.avatar.as_str());
            // Audit Log's moderators, beside its rows and in its user
            // filter.
            let logged = match &settings.page {
                Some(server_settings::Page::AuditLog(page)) => Some(page),
                _ => None,
            };
            let moderators = logged
                .into_iter()
                .flat_map(|page| page.actors.iter().map(|(_, user)| user.avatar.as_str()))
                .filter(|avatar| !avatar.is_empty());
            // Emoji and their uploaders; stickers and theirs.
            let emojis = match &settings.page {
                Some(server_settings::Page::Emoji(page)) => page.emojis.as_slice(),
                _ => &[],
            }
            .iter()
            .flat_map(|emoji| {
                let uploader = emoji.user.as_ref().map(|user| user.avatar.as_str());
                [Some(emoji.picture.as_str()), uploader]
            })
            .flatten()
            .filter(|url| !url.is_empty());
            let stickers = match &settings.page {
                Some(server_settings::Page::Stickers(page)) => page.stickers.as_slice(),
                _ => &[],
            }
            .iter()
            .flat_map(|sticker| {
                let uploader = sticker.user.as_ref().map(|user| user.avatar.as_str());
                [sticker.picture.as_deref(), uploader]
            })
            .flatten()
            .filter(|url| !url.is_empty());
            // Roles' icons, the open role's members and Add Members' finds.
            let roles = match &settings.page {
                Some(server_settings::Page::Roles(page)) => Some(page),
                _ => None,
            };
            let icons = roles
                .into_iter()
                .flat_map(|page| page.original.roles.iter())
                .filter_map(|role| role.icon.as_deref());
            let members = roles
                .into_iter()
                .flat_map(|page| page.shown_members())
                .map(|member| member.avatar.as_str());
            let found = roles
                .into_iter()
                .flat_map(|page| page.adding.iter())
                .flat_map(|adding| adding.found.iter().chain(&adding.chosen))
                .map(|member| member.avatar.as_str());
            first
                .into_iter()
                .chain(second)
                .chain(icons)
                .chain(emojis)
                .chain(stickers)
                .chain(members)
                .chain(found)
                .chain(banned)
                .chain(listed)
                .chain(inviters)
                .chain(moderators)
        }))
        .chain(state.profile_editor.iter().flat_map(|editor| {
            // The profile's pictures and its fallback's, which show where
            // the profile's are reset.
            editor.profile.iter().flat_map(|profile| {
                [
                    &profile.avatar,
                    &profile.banner,
                    &profile.fallback.avatar,
                    &profile.fallback.banner,
                ]
                .into_iter()
                .filter_map(Option::as_deref)
            })
        }))
        .chain(
            state
                .profile
                .iter()
                .chain(&state.panel_profile)
                .flat_map(move |view| {
                    let profile = &view.profile;
                    let effect = cosmetics.effect(profile.effect.as_deref()).and_then(|sku| {
                        state
                            .profile_effects
                            .iter()
                            .find(|effect| effect.sku == sku)
                    });
                    [&profile.avatar, &profile.banner]
                        .into_iter()
                        .chain(
                            profile
                                .servers
                                .iter()
                                .flat_map(|server| [&server.icon, &server.banner]),
                        )
                        .chain(profile.friends.iter().map(|friend| &friend.avatar))
                        .filter_map(Option::as_deref)
                        .chain(cosmetics.decoration(profile.decoration.as_deref()))
                        .chain(tag_badge(cosmetics, &profile.tag))
                        .chain(
                            cosmetics
                                .frame(Some(&profile.frame))
                                .into_iter()
                                .flat_map(|frame| frame.iter().map(|layer| layer.src.as_str())),
                        )
                        .chain(profile.bio_emoji.iter().map(|emoji| emoji.picture.as_str()))
                        // Its layers are asked for when it first plays.
                        .chain(effect.into_iter().flat_map(move |effect| {
                            effect.still.as_deref().into_iter().chain(
                                effect
                                    .layers
                                    .iter()
                                    .filter(move |_| list_avatars)
                                    .map(|layer| layer.src.as_str()),
                            )
                        }))
                        .chain(profile.badges.iter().flat_map(|badge| {
                            std::iter::once(badge.icon.as_str())
                                .chain(badge.level.iter().map(|level| level.picture.as_str()))
                        }))
                }),
        )
        .chain(
            rooms
                .then(|| state.scoped_rooms())
                .into_iter()
                .flatten()
                .flat_map(|room| room.people.iter().take(CALL_PICTURES))
                .filter_map(|person| person.avatar.as_deref()),
        )
        .chain(
            state
                .voice
                .participants
                .iter()
                .take(CALL_PICTURES)
                .filter_map(|person| person.avatar.as_deref()),
        )
        .chain(
            timeline
                .iter()
                .filter(move |_| list_avatars)
                .flat_map(move |message| {
                    let reply = message
                        .reply
                        .as_ref()
                        .and_then(|reply| reply.avatar.as_deref());
                    let used = message
                        .used
                        .as_ref()
                        .and_then(|used| used.avatar.as_deref());
                    message
                        .avatar
                        .as_deref()
                        .into_iter()
                        .chain(cosmetics.decoration(message.decoration.as_deref()))
                        .chain(reply)
                        .chain(used)
                        .chain(tag_badge(cosmetics, &message.tag))
                })
                .chain(
                    timeline.iter().flat_map(|message| {
                        message.all_emoji().map(|emoji| emoji.picture.as_str())
                    }),
                )
                // The servers' icons on the cards of the invites linked to.
                .chain(
                    timeline
                        .iter()
                        .filter(|message| message.notice.is_none())
                        .flat_map(|message| discord::invite_codes(&message.body))
                        .filter_map(move |code| match state.invite_cards.get(&code)? {
                            InviteCard::Found(preview) | InviteCard::Full(preview) => {
                                preview.icon.as_deref()
                            }
                            InviteCard::Loading | InviteCard::Invalid => None,
                        }),
                )
                // The games' tiles on the cards of the quests linked to.
                .chain(
                    timeline
                        .iter()
                        .filter(|message| message.notice.is_none())
                        .flat_map(|message| discord::quest_links(&message.body))
                        .filter_map(move |quest| state.linked_quest(&quest)?.tile.as_deref()),
                ),
        )
        .chain(
            state
                .members
                .iter()
                .filter(move |_| list_avatars)
                .flatten()
                .flat_map(|members| members.iter())
                .chain(&state.found_members)
                .chain(
                    state
                        .role
                        .iter()
                        .filter(move |_| list_avatars)
                        .flat_map(|role| role.members.iter().flatten()),
                )
                .flat_map(move |member| {
                    [
                        member.avatar.as_deref(),
                        cosmetics.decoration(member.decoration.as_deref()),
                        member
                            .nameplate
                            .as_ref()
                            .filter(|_| !state.hide_nameplates)
                            .map(|plate| &*plate.picture),
                        member.group_icon.as_deref(),
                        member.role_icon.as_deref(),
                        tag_badge(cosmetics, &member.tag),
                    ]
                    .into_iter()
                    .flatten()
                }),
        )
        .chain(
            state
                .new_dm
                .iter()
                .flat_map(|new_dm| new_dm.chosen.iter().chain(new_dm.people()))
                .filter_map(|person| person.avatar.as_deref()),
        )
}

/// The address of the picture of a server tag's badge.
fn tag_badge(cosmetics: Cosmetics, tag: &Option<chat::ServerTag>) -> Option<&str> {
    cosmetics.tag(tag.as_ref())?.badge.as_deref()
}

/// Discord's CDN keeps custom emoji under /emojis/.
pub(super) fn is_custom_emoji(url: &str) -> bool {
    url.contains("/emojis/")
}
