//! Profiles: what they show, and editing one's own.

use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn fetches_the_profile_frame_a_profile_names() {
    let Fixture {
        _fake,
        discord,
        guild,
        bob,
        ..
    } = Fixture::start("fetches_the_profile_frame_a_profile_names").await;
    // Dave's profile names a frame, and his banner moves; Bob's has no frame.
    let dave = discord
        .profile(&guild, "1400000000000000004", |_| {})
        .await
        .unwrap();
    let sku = dave.frame.expect("Dave equips a frame");
    assert!(dave.banner.unwrap().contains("/a_davebanner.webp?"));
    let bob = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    assert_eq!(bob.frame, None);
    // The shop describes its layers, the back ones first, and they're kept.
    assert_eq!(discord.kept_frame(&sku), None);
    let layers = discord.profile_frame(&sku).await.unwrap().unwrap();
    assert_eq!(
        layers
            .iter()
            .map(|layer| (layer.kind.as_str(), layer.front))
            .collect::<Vec<_>>(),
        [("border", false), ("staple", true)]
    );
    assert!(
        layers[1]
            .src
            .ends_with(&format!("/collectibles-shop/{sku}/1/static"))
    );
    assert_eq!(discord.kept_frame(&sku), Some(Some(layers)));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn fetches_the_profile_effect_a_profile_names() {
    let Fixture {
        _fake,
        discord,
        guild,
        bob,
        ..
    } = Fixture::start("fetches_the_profile_effect_a_profile_names").await;
    // Bob's profile names an effect; Carol's, none.
    let profile = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    let sku = profile.effect.expect("Bob equips an effect");
    let carol = discord
        .profile(&guild, "1400000000000000003", |_| {})
        .await
        .unwrap();
    assert_eq!(carol.effect, None);
    // The shop describes its layers: an intro that plays once and a loop.
    let effect = discord.profile_effect(&sku).await.unwrap().unwrap();
    assert_eq!(effect.layers.len(), 2);
    let (intro, looping) = (&effect.layers[0], &effect.layers[1]);
    assert_eq!(
        (intro.start, intro.duration, intro.looped),
        (0, 2000, false)
    );
    assert_eq!(
        (
            looping.start,
            looping.duration,
            looping.loop_delay,
            looping.looped,
            looping.y
        ),
        (1500, 3000, 1000, true, 20)
    );
    // Its pictures are on the CDN.
    let layer = discord.download(&looping.src, 1 << 24).await.unwrap();
    assert_eq!(&layer[16..24], &[0, 0, 1, 194, 0, 0, 3, 112], "450x880");
    let still = discord
        .download(effect.still.as_deref().unwrap(), 1 << 20)
        .await
        .unwrap();
    assert!(still.starts_with(b"\x89PNG"));
    // Asked again, it comes from what was kept; a SKU that isn't one is nothing.
    assert!(Arc::ptr_eq(
        &effect,
        &discord.profile_effect(&sku).await.unwrap().unwrap()
    ));
    assert!(discord.profile_effect("1").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn reads_a_wishlist_with_what_each_item_gives() {
    use backcord_discord::shop::ProductKind;
    let Fixture {
        _fake,
        discord,
        guild,
        bob,
        ..
    } = Fixture::start("reads_a_wishlist_with_what_each_item_gives").await;
    let place = |profile: backcord_discord::profile::Profile| profile.wishlist.unwrap();
    let place_of = place(discord.profile(&guild, &bob, |_| {}).await.unwrap());
    assert!(!place_of.private);
    let items = discord.wishlist(&place_of.id).await.unwrap();
    assert_eq!(
        items.iter().map(|item| item.kind).collect::<Vec<_>>(),
        [
            ProductKind::Decoration,
            ProductKind::Nameplate,
            ProductKind::Effect,
            ProductKind::Frame,
            ProductKind::Bundle,
            ProductKind::Decoration,
            ProductKind::Other,
        ]
    );
    assert_eq!(items[2].items[0].effect.as_ref().unwrap().layers.len(), 2);
    assert_eq!(items[3].items[0].frame.len(), 2);
    assert_eq!(items[4].items.len(), 2, "the bundle's parts");
    assert!(items[5].owned && !items[0].owned);
    // Carol's is private, and refused.
    let carol = place(
        discord
            .profile(&guild, "1400000000000000003", |_| {})
            .await
            .unwrap(),
    );
    assert!(carol.private);
    assert!(discord.wishlist(&carol.id).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_decorations_and_nameplates() {
    let Fixture {
        _fake,
        discord,
        snapshot,
        guild,
        general,
        bob,
        ..
    } = Fixture::start("shows_decorations_and_nameplates").await;
    // Alice's own user, from READY, has both; her account card shows them.
    let account = snapshot.account.as_ref().unwrap();
    assert!(account.decoration.as_deref().is_some_and(|url| {
        url.ends_with("/media/v1/collectibles-shop/1500000000000000003/static")
    }));
    let plate = account.nameplate.as_ref().unwrap();
    assert_eq!(plate.colors, Some([0xdc3e97, 0xf957b3]), "bubble gum");
    assert!(
        plate
            .picture
            .ends_with("/collectibles-shop/1500000000000000004/static")
    );

    // The member list's users carry them: both for Bob, a nameplate for Carol.
    let mut live = discord.live();
    discord.view(&guild, Some(&general));
    let members = live_where(&mut live, |event| match event {
        Live::Members {
            channel, members, ..
        } if channel == general => Some(members),
        _ => None,
    })
    .await;
    let person = |name: &str| members.iter().find(|member| member.name == name).unwrap();
    assert!(person("Bob").decoration.is_some() && person("Bob").nameplate.is_some());
    assert!(person("Carol").decoration.is_none());
    assert_eq!(
        person("Carol").nameplate.as_ref().unwrap().colors,
        Some([0x730bc8, 0x972fed])
    );
    // Dave has none of his own, but wears a decoration and a nameplate for
    // this server alone, which member objects carry; Bob's name takes a
    // style there, and Carol's everywhere.
    assert!(
        person("Dave")
            .decoration
            .as_deref()
            .is_some_and(|url| url.ends_with("/collectibles-shop/1500000000000000005/static"))
    );
    assert_eq!(
        person("Dave").nameplate.as_ref().unwrap().colors,
        Some([0x086460, 0x7deed7])
    );
    let bob_style = person("Bob").style.unwrap();
    assert_eq!((bob_style.font, bob_style.effect), (14, 3));
    assert_eq!(bob_style.colors(), [0x00ff99]);
    let carol_style = person("Carol").style.unwrap();
    assert_eq!((carol_style.font, carol_style.effect), (3, 2));
    assert_eq!(carol_style.colors(), [0xff7eb3, 0x7a5cff]);
    assert!(person("Alice").style.is_none());

    // What messages learn of an author is the same as the list's.
    discord
        .history(&guild, &general, Span::Latest)
        .await
        .unwrap();
    assert_eq!(
        discord.decoration(Some(&guild), &bob),
        person("Bob").decoration
    );

    // Both pictures are on the CDN, as PNGs, at the address Discord's client
    // asks for.
    let decoration = discord
        .download(person("Bob").decoration.as_deref().unwrap(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(&decoration[16..24], &[0, 0, 1, 32, 0, 0, 1, 32], "288x288");
    let strip = discord
        .download(
            &person("Carol").nameplate.as_ref().unwrap().picture,
            1 << 20,
        )
        .await
        .unwrap();
    assert_eq!(&strip[16..24], &[0, 0, 1, 192, 0, 0, 0, 84], "448x84");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn shows_profiles() {
    let Fixture {
        _fake,
        discord,
        guild,
        bob,
        server,
        ..
    } = Fixture::start("shows_profiles").await;
    // Bob's profile: in the server, his server bio wins over his own; from
    // a DM, his own shows.
    let mut in_server = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    // The profile's member teaches Names his roles, which colour his name in
    // messages.
    let snapshot = discord.snapshots().borrow().clone();
    let shared = snapshot
        .servers
        .iter()
        .find(|shared| shared.id == guild)
        .unwrap();
    assert_eq!(
        discord.color(shared, &bob),
        Some(0x3498db),
        "Bob's name takes the Mods role's blue"
    );
    assert_eq!(in_server.name, "Bob");
    assert_eq!(in_server.pronouns.as_deref(), Some("he/him"));
    assert_eq!(in_server.bio.as_deref(), Some("Keeps #general tidy."));
    assert!(
        in_server
            .banner
            .as_ref()
            .is_some_and(|banner| banner.contains("/banners/"))
    );
    assert_eq!(in_server.roles.len(), 1, "Bob is a Mod");
    assert!(in_server.joined.is_some());
    assert_eq!(in_server.mutual_servers.len(), 1);
    assert_eq!(in_server.mutual_servers[0].id, guild);
    assert_eq!(in_server.mutual_friends.len(), 1);
    assert_eq!(in_server.mutual_friends[0].name, "Carol");
    // Bob wears the server's tag; Carol has none.
    let tag = in_server.tag.as_ref().expect("Bob has a server tag");
    assert_eq!(&*tag.text, "BOB");
    assert_eq!(
        tag.guild.map(|id| id.to_string()),
        Some(guild.clone()),
        "the server it's from"
    );
    assert!(
        tag.badge
            .as_deref()
            .is_some_and(|url| url.contains(&format!("/clan-badges/{guild}/")))
    );
    assert_eq!(discord.server_tag(&bob).as_ref(), Some(tag));
    let badges: Vec<_> = in_server
        .badges
        .iter()
        .map(|badge| badge.description.as_str())
        .collect();
    assert_eq!(
        badges,
        ["HypeSquad Bravery", "Active Developer", "Spielzeit"]
    );
    assert!(in_server.badges[0].link.is_some() && in_server.badges[1].link.is_none());
    // The levels come after the profile, from /users/{id}/badges, and only the
    // badge that levels up has one.
    assert!(in_server.badges.iter().all(|badge| badge.level.is_none()));
    assert!(
        discord
            .badge_levels(&guild, &bob, &mut in_server.badges)
            .await
    );
    // Discord is asked once while the profile is kept, which has the levels.
    let mut again = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    assert!(again.badges[2].level.is_some());
    assert!(!discord.badge_levels(&guild, &bob, &mut again.badges).await);
    assert_eq!(control(server, "GET", "/_control/badge-reads", ""), "1");
    assert!(
        in_server.badges[..2]
            .iter()
            .all(|badge| badge.level.is_none())
    );
    let level = in_server.badges[2]
        .level
        .as_ref()
        .expect("playing time has a level");
    assert_eq!(level.kind.as_deref(), Some("Spielzeit"));
    assert_eq!(level.title, "Eisern");
    assert_eq!(level.progress, "1.816 Stunden gespielt");
    assert!(
        level
            .picture
            .ends_with("d7a2df844cda56877b016e667f2fecead85a65c68a1487d4b2f94300d9d20f71.svg")
    );
    // A badge clicked shows Discord's badge directory of their badges: those
    // they own, with when each was unlocked and the tiers of one that levels up.
    let directory = discord.badges_of(&bob).await.unwrap();
    assert_eq!(
        directory
            .iter()
            .map(|badge| badge.name.as_str())
            .collect::<Vec<_>>(),
        ["HypeSquad Bravery", "Active Developer", "Spielzeit"],
        "not the one they don't own"
    );
    assert_eq!(directory[0].obtained_ms, Some(1_725_148_800_000));
    assert!(
        directory[0]
            .icon
            .as_deref()
            .is_some_and(|icon| icon.ends_with("/badge-icons/8a88d63823d8a71cd5e390baa45efa02.png")),
        "the same picture as the profile's badge"
    );
    let time = &directory[2];
    assert_eq!(time.current_tier.as_deref(), Some("ironclad"));
    assert_eq!(
        time.tiers
            .iter()
            .map(|tier| (tier.name.as_str(), tier.milestone.as_str(), tier.owned))
            .collect::<Vec<_>>(),
        [
            ("Locker", "10 Stunden", true),
            ("Eisern", "1.000 Stunden", true),
            ("Legendär", "5.000 Stunden", false)
        ]
    );
    // This account's own, for View Your Badges: every badge, owned or not.
    let mine = discord.own_badges().await.unwrap();
    assert_eq!(
        mine.iter()
            .map(|badge| (badge.name.as_str(), badge.owned, badge.earnable))
            .collect::<Vec<_>>(),
        [
            ("Nitro", true, true),
            ("Discord Staff", false, false),
            ("Quest", false, true)
        ]
    );
    assert_eq!(mine[0].info, "Subscriber since 11/19/26");
    assert_eq!(mine[0].tiers.len(), 9);
    assert_eq!(mine[0].tiers[8].milestone, "6+ years");
    let own = discord.profile(PRIVATE, &bob, |_| {}).await.unwrap();
    assert!(own.bio.is_some_and(|bio| bio.starts_with("Plays bass")));
    assert!(own.roles.is_empty() && own.joined.is_none());
    // A bot's profile comes too, and teaches Names it's a bot, which leaves
    // its full profile Mutual Servers alone, listing where it posts.
    let bot = discord
        .profile(PRIVATE, "1400000000000000007", |_| {})
        .await
        .unwrap();
    assert_eq!(bot.name, "Status Bot");
    assert_eq!(bot.mutual_servers.len(), 1, "the server it posts in");
    assert!(snapshot.names.read().is_bot("1400000000000000007"));
    // Friends Since comes from the relationship's `since`.
    let friend = snapshot
        .friend_list
        .iter()
        .find(|friend| friend.user_id == bob)
        .expect("Bob is a friend");
    assert_eq!(friend.since, Some(1_788_253_200_000), "JOINED_AT");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn previews_a_server_for_the_card_of_its_emoji() {
    let Fixture {
        _fake,
        discord,
        guild,
        ..
    } = Fixture::start("previews_a_server_for_the_card_of_its_emoji").await;
    let preview = discord.guild_preview(&guild).await.unwrap();
    assert_eq!(preview.guild, guild);
    assert_eq!(preview.name, "Server");
    assert!(
        preview
            .icon
            .is_some_and(|icon| icon.contains(&format!("/icons/{guild}/")))
    );
    assert_eq!(preview.members, Some(4), "Alice, Bob, Carol and Dave");
    assert_eq!(preview.online, Some(3), "Dave is offline");
    assert!(
        !preview.discoverable,
        "the fake's server lists no DISCOVERABLE"
    );
    assert!(
        discord.guild_preview("1400000000000000999").await.is_err(),
        "not one of Alice's servers"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn blocks_and_unblocks_from_a_profile() {
    let Fixture {
        _fake,
        discord,
        server,
        ..
    } = Fixture::start("blocks_and_unblocks_from_a_profile").await;
    // Bob is Alice's friend; blocking him from his profile's menu ends that.
    let bob = discord.find_people("bob")[0].id.clone();
    snapshot_where(&discord, |snapshot| snapshot.friends.contains(&bob)).await;
    let profile = "user profile overflow menu";
    discord.block(&bob, true, profile).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        snapshot.blocked.contains(&bob)
            && !snapshot.friends.contains(&bob)
            && snapshot
                .blocked_list
                .iter()
                .any(|blocked| blocked.user_id == bob)
    })
    .await;
    discord.block(&bob, false, profile).await.unwrap();
    snapshot_where(&discord, |snapshot| {
        !snapshot.blocked.contains(&bob) && snapshot.blocked_list.is_empty()
    })
    .await;
    // Each says it came from the profile's menu, as Discord's client does.
    assert_eq!(
        self::control(server, "GET", "/_control/relationship-changes", ""),
        format!(
            r#"[{{"method":"PUT","user":"{bob}","type":2,"location":"{profile}"}},{{"method":"DELETE","user":"{bob}","type":null,"location":"{profile}"}}]"#
        )
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn edits_the_server_profile() {
    let Fixture {
        _fake,
        discord,
        server,
        snapshot,
        guild,
        ..
    } = Fixture::start("edits_the_server_profile").await;
    let me = snapshot.user_id.clone().unwrap();
    // Her per-server profile: a nickname and pronouns anyone may set, the
    // rest only with Nitro. Her server avatar comes back with
    // GUILD_MEMBER_UPDATE; her banner, bio and pronouns with her profile.
    let own = discord.own_profile(Some(&guild)).await.unwrap();
    assert_eq!(
        (own.name.as_str(), own.avatar.as_deref(), own.bio.as_str()),
        ("", None, "")
    );
    assert_eq!(own.fallback.name, "Alice");
    let none = serde_json::json!({});
    discord
        .save_server_profile(
            &guild,
            &serde_json::json!({"nick": "Ally"}),
            &serde_json::json!({"pronouns": "she/her"}),
        )
        .await
        .unwrap();
    let bio = serde_json::json!({"bio": "Here for #general."});
    assert!(
        discord
            .save_server_profile(&guild, &none, &bio)
            .await
            .is_err(),
        "a server bio takes Nitro"
    );
    post_control(server, "/_control/nitro", "");
    snapshot_where(&discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| account.premium_type == 2)
    })
    .await;
    let dot = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    discord
        .save_server_profile(
            &guild,
            &serde_json::json!({"avatar": dot}),
            &serde_json::json!({"banner": dot, "bio": "Here for #general."}),
        )
        .await
        .unwrap();
    until("her server avatar shows", || {
        discord
            .avatar(Some(&guild), &me)
            .contains(&format!("/guilds/{guild}/users/{me}/avatars/"))
    })
    .await;
    let own = discord.own_profile(Some(&guild)).await.unwrap();
    assert_eq!(own.name, "Ally");
    assert_eq!(own.pronouns, "she/her");
    assert_eq!(own.bio, "Here for #general.");
    assert!(
        own.banner
            .as_deref()
            .is_some_and(|banner| banner.contains("/banners/"))
    );
    let card = discord.profile(&guild, &me, |_| {}).await.unwrap();
    assert_eq!(card.bio.as_deref(), Some("Here for #general."));
    assert_eq!(card.pronouns.as_deref(), Some("she/her"));
    // Empty texts and no pictures go by her main profile again.
    discord
        .save_server_profile(
            &guild,
            &serde_json::json!({"nick": "", "avatar": null}),
            &serde_json::json!({"banner": null, "bio": "", "pronouns": ""}),
        )
        .await
        .unwrap();
    let own = discord.own_profile(Some(&guild)).await.unwrap();
    assert_eq!(
        (own.name, own.pronouns, own.bio, own.avatar, own.banner),
        (String::new(), String::new(), String::new(), None, None)
    );
    post_control(server, "/_control/nitro?off", "");
    snapshot_where(&discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| account.premium_type == 0)
    })
    .await;
}

/// Editing her main profile as Discord's client does, then putting it
/// back; part of [`talks_to_the_fake_server`], whose session it shares.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn edits_the_main_profile_as_discords_client_does() {
    let fixture = Fixture::start("edits_the_main_profile_as_discords_client_does").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let own = discord.own_profile(None).await.unwrap();
    assert_eq!(
        (own.name.as_str(), own.bio.as_str(), own.accent),
        ("Alice", "", None)
    );
    assert!(own.avatar.is_some());
    assert_eq!(own.fallback.name, "alice", "her username");
    let dot = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    discord
        .save_main_profile(
            &serde_json::json!({"global_name": "Ally", "avatar": dot}),
            &serde_json::json!({"bio": "Hi, I'm **Ally**", "pronouns": "she/her", "accent_color": 0x5865f2}),
            None,
        )
        .await
        .unwrap();
    // USER_UPDATE renames the account and gives it the new avatar.
    let renamed = |name: &'static str| {
        move |snapshot: &Snapshot| {
            snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.name == name)
        }
    };
    let snapshot = snapshot_where(discord, renamed("Ally")).await;
    assert!(!snapshot.account.as_ref().unwrap().avatar.contains("alice1"));
    let own = discord.own_profile(None).await.unwrap();
    assert_eq!(own.name, "Ally");
    assert_eq!(own.bio, "Hi, I'm **Ally**");
    assert_eq!(own.pronouns, "she/her");
    assert_eq!(own.accent, Some(0x5865f2));
    // The editor's answer is kept for the account's card: it comes fresh,
    // with no second request and nothing older shown first.
    let me = discord.snapshots().borrow().user_id.clone().unwrap();
    let (_, card) = discord.own_profile_and_card(None).await.unwrap();
    assert_eq!(card.map(|card| card.name), Some("Ally".into()));
    let card = discord
        .profile(backcord_discord::ready::PRIVATE, &me, |_| {
            panic!("a fresh profile shows nothing kept from before")
        })
        .await
        .unwrap();
    assert_eq!(card.bio.as_deref(), Some("Hi, I'm **Ally**"));
    assert!(
        discord
            .save_main_profile(
                &serde_json::json!({}),
                &serde_json::json!({"banner": dot}),
                None,
            )
            .await
            .is_err(),
        "a banner takes Nitro"
    );
    // An empty display name goes by her username; no avatar, Discord's
    // default.
    discord
        .save_main_profile(
            &serde_json::json!({"global_name": "", "avatar": null}),
            &serde_json::json!({"accent_color": null}),
            None,
        )
        .await
        .unwrap();
    let snapshot = snapshot_where(discord, renamed("alice")).await;
    assert!(
        snapshot
            .account
            .as_ref()
            .unwrap()
            .avatar
            .contains("/embed/avatars/")
    );
    let own = discord.own_profile(None).await.unwrap();
    assert_eq!(
        (own.name.as_str(), own.avatar, own.accent),
        ("", None, None)
    );
    // The server tag she wears goes to its own endpoint, and shows in the
    // profile fetched next; none takes it off.
    let empty = serde_json::json!({});
    let me = discord.snapshots().borrow().user_id.clone().unwrap();
    let tag = async || {
        discord
            .profile(backcord_discord::ready::PRIVATE, &me, |_| {})
            .await
            .unwrap()
            .tag
            .map(|tag| tag.text)
    };
    discord
        .save_main_profile(&empty, &empty, Some(Some(&fixture.guild)))
        .await
        .unwrap();
    assert_eq!(tag().await.as_deref(), Some("CREW"));
    discord
        .save_main_profile(&empty, &empty, Some(None))
        .await
        .unwrap();
    assert_eq!(tag().await, None);
    post_control(server, "/_control/profile-reset", "");
    snapshot_where(discord, renamed("Alice")).await;
}

/// Changed in another client, which only USER_UPDATE tells, the account's
/// kept profile is told of once and fetched again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_profile_changed_elsewhere_is_fetched_again() {
    let fixture = Fixture::start("a_profile_changed_elsewhere_is_fetched_again").await;
    let discord = &fixture.discord;
    let me = discord.snapshots().borrow().user_id.clone().unwrap();
    let card = async || {
        let kept = std::cell::Cell::new(false);
        discord
            .profile(backcord_discord::ready::PRIVATE, &me, |_| kept.set(true))
            .await
            .unwrap();
        kept.get()
    };
    card().await;
    discord.changed_profiles();
    assert!(!card().await, "fetched just now, it's given again");
    post_control(fixture.server, "/_control/nitro", "");
    let mut told = Vec::new();
    for _ in 0..100 {
        told = discord.changed_profiles();
        if !told.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(told, std::slice::from_ref(&me));
    assert!(discord.changed_profiles().is_empty(), "told once");
    assert!(card().await, "asked again, the kept one showing meanwhile");
    assert!(!card().await);
}

/// Her board's lists change one at a time and the rest stays, the games to
/// put on it are found or suggested, a last avatar is worn again, and a
/// friend suggestion is dismissed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn the_board_the_last_avatars_and_friend_suggestions_reach_discord() {
    use backcord_discord::widgets::{ListEdit, ListedGame};
    let fixture =
        Fixture::start("the_board_the_last_avatars_and_friend_suggestions_reach_discord").await;
    let discord = &fixture.discord;
    let suggested = discord.board_games("").await.unwrap();
    assert_eq!(
        suggested
            .iter()
            .map(|game| game.name.as_str())
            .collect::<Vec<_>>(),
        ["Moss Garden", "Starfall Tactics"],
        "each once, in Discord's order"
    );
    let found = discord.board_games(" moss ").await.unwrap();
    assert_eq!(found.len(), 1);
    let moss = found[0].id.clone();
    let list = |kind, games: &[(&str, Option<&str>)]| ListEdit {
        kind,
        games: games
            .iter()
            .map(|(id, comment)| ListedGame {
                id: (*id).to_owned(),
                comment: comment.map(str::to_owned),
                tags: comment.iter().map(|_| "expert".to_owned()).collect(),
            })
            .collect(),
    };
    discord
        .save_board(&[list("favorite_games", &[(moss.as_str(), Some("So quiet"))])])
        .await
        .unwrap();
    discord
        .save_board(&[list("played_games", &[(suggested[1].id.as_str(), None)])])
        .await
        .unwrap();
    let board = async || discord.own_profile(None).await.unwrap().fallback.widgets;
    let widgets = board().await;
    assert_eq!(
        widgets
            .iter()
            .map(|widget| widget.title.as_str())
            .collect::<Vec<_>>(),
        ["Favorite Game", "Games I Like"]
    );
    assert_eq!(widgets[0].games[0].comment.as_deref(), Some("So quiet"));
    assert_eq!(widgets[0].games[0].tags, ["expert"]);
    discord
        .save_board(&[list("favorite_games", &[]), list("played_games", &[])])
        .await
        .unwrap();
    assert!(board().await.is_empty());

    let avatars = discord.recent_avatars().await.unwrap();
    assert_eq!(avatars.len(), 2);
    let empty = serde_json::json!({});
    discord
        .save_main_profile(
            &serde_json::json!({"avatar_id": avatars[1].id}),
            &empty,
            None,
        )
        .await
        .unwrap();
    let own = discord.own_profile(None).await.unwrap();
    assert_eq!(own.avatar.as_ref(), Some(&avatars[1].picture));
    discord.delete_recent_avatar(&avatars[1].id).await.unwrap();
    assert_eq!(discord.recent_avatars().await.unwrap().len(), 1);

    let mut live = discord.live();
    let people = discord.friend_suggestions().await.unwrap();
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].known_as.as_deref(), Some("Frankie"));
    discord
        .dismiss_friend_suggestion(&people[0].user_id)
        .await
        .unwrap();
    assert!(discord.friend_suggestions().await.unwrap().is_empty());
    // Her other devices hear of it, as this one does.
    let gone = timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Live::FriendSuggestionGone(user)) = live.recv().await {
                break user;
            }
        }
    })
    .await
    .expect("FRIEND_SUGGESTION_DELETE");
    assert_eq!(gone, people[0].user_id);
    post_control(fixture.server, "/_control/profile-reset", "");
}

/// The rest of the main profile's styles, as Discord's client saves them:
/// the name style on the user and the theme on the profile, each taking
/// Nitro, then a decoration and nameplate worn on the user and an effect and
/// frame on the profile. USER_UPDATE brings each back everywhere, and a
/// card asked for again shows what she now wears.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn the_main_profiles_styles_and_collectibles_reach_discord() {
    use backcord_discord::wardrobe::Kind;
    let fixture = Fixture::start("the_main_profiles_styles_and_collectibles_reach_discord").await;
    let discord = &fixture.discord;
    let server = fixture.server;
    let me = discord.snapshots().borrow().user_id.clone().unwrap();
    let private = backcord_discord::ready::PRIVATE;
    let card = discord.profile(private, &me, |_| {}).await.unwrap();
    assert_eq!((card.theme, card.effect, card.frame), (None, None, None));
    let empty = serde_json::json!({});
    let style = serde_json::json!({"display_name_font_id": 4, "display_name_effect_id": 2, "display_name_colors": [0xff0000, 0x00ff00]});
    let theme = serde_json::json!({"theme_colors": [0x112233, 0x445566]});
    assert!(
        discord
            .save_main_profile(&style, &empty, None)
            .await
            .is_err(),
        "a name style takes Nitro"
    );
    assert!(
        discord
            .save_main_profile(&empty, &theme, None)
            .await
            .is_err(),
        "a theme takes Nitro"
    );
    post_control(server, "/_control/nitro", "");
    snapshot_where(discord, |snapshot| {
        snapshot
            .account
            .as_ref()
            .is_some_and(|account| account.premium_type == 2)
    })
    .await;
    discord
        .save_main_profile(&style, &theme, None)
        .await
        .unwrap();
    until("USER_UPDATE brings her name style", || {
        discord
            .style(None, &me)
            .is_some_and(|style| (style.font, style.effect) == (4, 2))
    })
    .await;
    let own = discord.own_profile(None).await.unwrap();
    assert_eq!(own.fallback.theme, Some([0x112233, 0x445566]));
    // A decoration goes on and her nameplate comes off, on the user.
    let wisp = "1600000000000000010";
    discord.wear(Kind::Decoration, Some(wisp)).await.unwrap();
    until("her new decoration shows everywhere", || {
        discord
            .decoration(None, &me)
            .is_some_and(|decoration| decoration.contains(wisp))
    })
    .await;
    discord.wear(Kind::Nameplate, None).await.unwrap();
    until("her nameplate is off everywhere", || {
        discord.nameplate(None, &me).is_none()
    })
    .await;
    // An effect and a frame go on the profile, which a card asked for again
    // shows, the one kept before dropped.
    let (effect, frame) = ("1700000000000000001", "1700000000000000002");
    discord.wear(Kind::Effect, Some(effect)).await.unwrap();
    discord.wear(Kind::Frame, Some(frame)).await.unwrap();
    let card = discord.profile(private, &me, |_| {}).await.unwrap();
    assert_eq!(card.effect.as_deref(), Some(effect));
    assert_eq!(card.frame.as_deref(), Some(frame));
    assert_eq!(card.theme, Some([0x112233, 0x445566]));
    // None takes each off again.
    discord
        .save_main_profile(
            &serde_json::json!({"display_name_font_id": null, "display_name_effect_id": null, "display_name_colors": null}),
            &serde_json::json!({"theme_colors": null}),
            None,
        )
        .await
        .unwrap();
    until("her name style is off", || {
        discord.style(None, &me).is_none()
    })
    .await;
    discord.wear(Kind::Effect, None).await.unwrap();
    let card = discord.profile(private, &me, |_| {}).await.unwrap();
    assert_eq!((card.theme, card.effect), (None, None));
}

/// Someone who changes how they show on another client: a card of theirs
/// kept from before is asked for again once the gateway says so, not five
/// minutes later.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts testing/fake_discord.ts with bun; run scripts/test-fake-discord"]
async fn a_profile_is_asked_for_again_once_its_person_changes() {
    let Fixture {
        _fake,
        discord,
        server,
        guild,
        bob,
        ..
    } = Fixture::start("a_profile_is_asked_for_again_once_its_person_changes").await;
    let card = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    assert_eq!(card.name, "Bob");
    // Kept, it comes again with no request.
    let again = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    assert_eq!(again.name, "Bob");
    post_control(server, "/_control/restyle-bob", "Bobby");
    until("GUILD_MEMBER_UPDATE brings his style", || {
        discord.style(Some(&guild), &bob).is_some()
    })
    .await;
    let card = discord.profile(&guild, &bob, |_| {}).await.unwrap();
    assert_eq!(card.name, "Bobby");
}
