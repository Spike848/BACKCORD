//! Moderation in a Discord server's settings: Safety Setup and Bans.

use super::*;
use crate::chat::{
    Ban, BansAction, GuildSettings, RoleMember, ServerSettingsChange, ServerSettingsPage,
    SettingsSection,
};
use backcord_discord::ready::permission;

const SERVER: &str = "discord:10";

/// `discord_server`, with Alice's Mods role holding `bits`.
fn granting(bits: u64) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                            "permissions": bits.to_string()}),
        );
    });
    app
}

fn open(app: &mut Application, section: SettingsSection) -> Vec<Effect> {
    app.dispatch(Action::OpenServerSettings(SERVER.into()));
    app.dispatch(Action::ServerSettingsSection(section))
}

fn settings(app: &Application) -> &ServerSettings {
    app.state.server_settings.as_ref().unwrap()
}

fn ban(id: &str, name: &str, reason: Option<&str>) -> Ban {
    Ban {
        user: RoleMember {
            id: id.into(),
            name: name.into(),
            username: None,
            avatar: String::new(),
        },
        reason: reason.map(str::to_owned),
    }
}

fn bans(app: &Application) -> &BansPage {
    match &settings(app).page {
        Some(SettingsPage::Bans(page)) => page,
        _ => panic!("Bans isn't open"),
    }
}

fn safety(app: &Application) -> &SafetyPage {
    match &settings(app).page {
        Some(SettingsPage::Safety(page)) => page,
        _ => panic!("Safety Setup isn't open"),
    }
}

fn asked(effects: &[Effect]) -> Option<&BansAction> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Bans { server, action }))]
            if server == SERVER =>
        {
            Some(action)
        }
        _ => None,
    }
}

#[test]
fn moderation_lists_safety_setup_with_manage_server_the_log_with_its_permission_and_bans_with_either()
 {
    let app = granting(permission::BAN_MEMBERS);
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::Members,
            SettingsSection::Bans,
            SettingsSection::ModBoard
        ]
    );
    let app = granting(permission::VIEW_AUDIT_LOG);
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::AuditLog,
            SettingsSection::Bans,
            SettingsSection::ModBoard
        ]
    );
    let app = granting(permission::MANAGE_GUILD);
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::Profile,
            SettingsSection::Engagement,
            SettingsSection::BoostPerks,
            SettingsSection::Members,
            SettingsSection::Invites,
            SettingsSection::Access,
            SettingsSection::Safety,
            SettingsSection::AutoMod,
            SettingsSection::ModBoard,
            SettingsSection::Template,
            SettingsSection::Backup
        ]
    );
}

#[test]
fn safety_setup_saves_each_choice_as_its_made_and_puts_it_back_if_refused() {
    let mut app = granting(permission::MANAGE_GUILD);
    open(&mut app, SettingsSection::Safety);
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Safety,
        result: Ok(ServerSettingsPage::Guild(GuildSettings::default())),
    });
    let choose = |app: &mut Application, choice| {
        app.dispatch(Action::ChooseServerSetting(SettingsChoice::Safety(choice)))
    };
    let effects = choose(&mut app, SafetyChoice::Verification(3));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SaveServerSettings { change, .. }))]
            if matches!(**change, ServerSettingsChange::Guild { verification_level: Some(3), .. })
    ));
    assert!(settings(&app).immediate() && !settings(&app).changed());
    assert_eq!(
        safety(&app).verification(),
        3,
        "shown while Discord takes it"
    );
    assert!(
        choose(&mut app, SafetyChoice::ContentFilter(2)).is_empty(),
        "one at a time"
    );
    app.apply(Event::ServerSettingsSaved {
        server: SERVER.into(),
        result: Err("no".into()),
    });
    assert_eq!(safety(&app).verification(), 0);
    assert_eq!(settings(&app).error.as_deref(), Some("no"));

    // She doesn't own the server, so the 2FA switch stays put.
    assert_eq!(app.mfa_rule(SERVER), MfaRule::NotOwner);
    assert!(choose(&mut app, SafetyChoice::RequireMfa(true)).is_empty());
    change_server(&mut app, |server| server.owner_id = Some("1".into()));
    assert_eq!(app.mfa_rule(SERVER), MfaRule::OwnerWithoutMfa);
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account = Some(backcord_discord::service::Account {
        username: String::new(),
        name: "Alice".into(),
        avatar: String::new(),
        decoration: None,
        nameplate: None,
        premium_type: 0,
        mfa_enabled: true,
        has_email: true,
        nsfw_allowed: false,
        nsfw_commands_in_dms: false,
        premium_group: 0,
        reaction_notifications: 0,
        convert_emoticons: true,
        email_verified: false,
        required_action: None,
        typing_style: None,
        auth_session: None,
    });
    app.apply(discord_event(snapshot));
    assert!(matches!(
        choose(&mut app, SafetyChoice::RequireMfa(true)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SaveServerSettings { change, .. }))]
            if matches!(**change, ServerSettingsChange::MfaLevel(1))
    ));
    app.apply(Event::ServerSettingsSaved {
        server: SERVER.into(),
        result: Ok(ServerSettingsPage::Guild(GuildSettings {
            mfa_level: 1,
            ..Default::default()
        })),
    });
    assert!(safety(&app).requires_mfa() && !settings(&app).saving);
    // Leaving needs nothing saved.
    assert!(
        !app.dispatch(Action::ServerSettingsSection(SettingsSection::Profile))
            .is_empty()
    );
}

#[test]
fn a_community_servers_checklist_counts_automods_rules() {
    use crate::chat::{AutomodKind, AutomodRule};
    let mut app = granting(permission::MANAGE_GUILD);
    open(&mut app, SettingsSection::Safety);
    let loaded = |section, page| Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section,
        result: Ok(page),
    };
    let rules = app.apply(loaded(
        SettingsSection::Safety,
        ServerSettingsPage::Guild(GuildSettings {
            features: vec!["COMMUNITY".into()],
            ..Default::default()
        }),
    ));
    assert!(matches!(
        rules.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerSettings {
                section: SettingsSection::AutoMod,
                ..
            }
        ))]
    ));
    assert_eq!(safety(&app).automod, None);
    let rule = |id: &str, enabled| AutomodRule {
        id: id.into(),
        name: "Words".into(),
        kind: AutomodKind::Keyword,
        enabled,
        keywords: vec![],
        regex: vec![],
        allowed: vec![],
        presets: vec![],
        mention_limit: 0,
        raid_protection: false,
        actions: vec![],
        exempt_roles: vec![],
        exempt_channels: vec![],
    };
    app.apply(loaded(
        SettingsSection::AutoMod,
        ServerSettingsPage::AutoMod(vec![rule("1", true), rule("2", false)]),
    ));
    // Two of one kind, and one for each of the four kinds without any.
    assert_eq!(safety(&app).automod, Some((1, 6)));
    // A choice saved keeps the count.
    app.dispatch(Action::ChooseServerSetting(SettingsChoice::Safety(
        SafetyChoice::Verification(3),
    )));
    assert!(settings(&app).saving);
    app.apply(Event::ServerSettingsSaved {
        server: SERVER.into(),
        result: Ok(ServerSettingsPage::Guild(GuildSettings {
            features: vec!["COMMUNITY".into()],
            verification_level: 3,
            ..Default::default()
        })),
    });
    assert_eq!(safety(&app).automod, Some((1, 6)));
}

#[test]
fn a_page_changed_elsewhere_is_fetched_anew_once_for_a_run_of_changes() {
    use crate::chat::Webhook;
    let mut app = granting(permission::MANAGE_WEBHOOKS);
    let stale = |section| Event::ServerSettingsStale {
        server: SERVER.into(),
        section,
    };
    let answer = |names: &[&str]| Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Webhooks,
        result: Ok(ServerSettingsPage::Webhooks(
            names
                .iter()
                .map(|name| Webhook {
                    id: (*name).into(),
                    name: (*name).into(),
                    ..Default::default()
                })
                .collect(),
        )),
    };
    let asks = |effects: &[Effect]| {
        matches!(
            effects,
            [Effect::Backend(Command::Discord(
                DiscordCommand::FollowServerSettings {
                    section: SettingsSection::Webhooks,
                    ..
                }
            ))]
        )
    };
    let names = |app: &Application| match &settings(app).page {
        Some(SettingsPage::Webhooks(page)) => page
            .webhooks
            .iter()
            .map(|hook| hook.name.clone())
            .collect::<Vec<_>>(),
        _ => panic!("Webhooks isn't open"),
    };
    // Nothing is asked while no page shows them.
    assert!(app.apply(stale(SettingsSection::Webhooks)).is_empty());
    open(&mut app, SettingsSection::Webhooks);
    app.apply(answer(&["a"]));
    assert!(app.apply(stale(SettingsSection::Invites)).is_empty());

    assert!(asks(&app.apply(stale(SettingsSection::Webhooks))));
    assert!(app.apply(stale(SettingsSection::Webhooks)).is_empty());
    // It changed since that was asked, so it's asked again.
    assert!(asks(&app.apply(answer(&["b"]))));
    assert_eq!(names(&app), ["a"]);
    assert!(app.apply(answer(&["b", "c"])).is_empty());
    assert_eq!(names(&app), ["b", "c"]);
    let Some(SettingsPage::Webhooks(page)) = &settings(&app).page else {
        panic!("Webhooks isn't open");
    };
    assert!(page.open.is_none(), "someone else's doesn't open");
}

#[test]
fn bans_page_search_and_revoke_as_discords_client_does() {
    let mut app = granting(permission::BAN_MEMBERS);
    let loading = open(&mut app, SettingsSection::Bans);
    assert!(matches!(
        loading.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerSettings {
                section: SettingsSection::Bans,
                ..
            }
        ))]
    ));
    let first: Vec<Ban> = (0..BANS_BATCH)
        .map(|n| ban(&(n + 100).to_string(), "someone", None))
        .collect();
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Bans,
        result: Ok(ServerSettingsPage::Bans(first)),
    });
    assert_eq!(bans(&app).pages(), 11);

    // The page past those fetched asks for the next batch.
    let more = app.dispatch(Action::Bans(BanInput::Page(10)));
    assert_eq!(asked(&more), Some(&BansAction::More("1099".into())));
    app.apply(Event::BansLoaded {
        server: SERVER.into(),
        searched: false,
        result: Ok(vec![ban("5000", "Mallory", Some("spam"))]),
    });
    assert_eq!(bans(&app).on_page().len(), 1);

    // A search asks Discord, and shows what it and those fetched match.
    app.dispatch(Action::Bans(BanInput::Query("mal".into())));
    let search = app.dispatch(Action::Bans(BanInput::Search));
    assert_eq!(asked(&search), Some(&BansAction::Search("mal".into())));
    assert_eq!(bans(&app).page, 0);
    assert_eq!(bans(&app).shown().len(), 1);

    // Revoke Ban lifts it, and the dialog closes.
    app.dispatch(Action::Bans(BanInput::Open("5000".into())));
    assert_eq!(
        bans(&app).open_ban().and_then(|ban| ban.reason.as_deref()),
        Some("spam")
    );
    let unban = app.dispatch(Action::Bans(BanInput::Unban));
    assert_eq!(asked(&unban), Some(&BansAction::Unban("5000".into())));
    // Put away and opened again meanwhile, it isn't sent twice, and still
    // waits.
    app.dispatch(Action::Bans(BanInput::Close));
    assert!(bans(&app).open.is_none());
    app.dispatch(Action::Bans(BanInput::Open("5000".into())));
    assert!(bans(&app).unbanning);
    assert!(app.dispatch(Action::Bans(BanInput::Unban)).is_empty());
    app.apply(Event::Unbanned {
        server: SERVER.into(),
        user: "5000".into(),
        result: Err("no".into()),
    });
    assert_eq!(bans(&app).open_error.as_deref(), Some("no"));
    let again = app.dispatch(Action::Bans(BanInput::Unban));
    assert_eq!(asked(&again), Some(&BansAction::Unban("5000".into())));
    app.apply(Event::Unbanned {
        server: SERVER.into(),
        user: "5000".into(),
        result: Ok(()),
    });
    assert!(bans(&app).open.is_none() && bans(&app).shown().is_empty());

    // A ban made elsewhere shows, without a reason.
    app.apply(Event::ServerBan {
        server: SERVER.into(),
        ban: Box::new(ban("6000", "Malcolm", None)),
        banned: true,
    });
    assert_eq!(bans(&app).shown().len(), 1);
    assert!(!settings(&app).changed() && !settings(&app).saving);
}

#[test]
fn a_ban_not_revoked_after_leaving_bans_says_why() {
    let mut app = granting(permission::BAN_MEMBERS);
    app.apply(Event::Unbanned {
        server: SERVER.into(),
        user: "5".into(),
        result: Err("no".into()),
    });
    assert_eq!(app.state.notice.as_deref(), Some("no"));
}

#[test]
fn a_ban_put_away_while_its_revoked_says_a_refusal_as_a_notice() {
    let mut app = granting(permission::BAN_MEMBERS);
    open(&mut app, SettingsSection::Bans);
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Bans,
        result: Ok(ServerSettingsPage::Bans(vec![
            ban("5", "Mallory", None),
            ban("6", "Trent", None),
        ])),
    });
    app.dispatch(Action::Bans(BanInput::Open("5".into())));
    app.dispatch(Action::Bans(BanInput::Unban));
    app.dispatch(Action::Bans(BanInput::Close));
    // Another ban opens on its own, not waiting.
    app.dispatch(Action::Bans(BanInput::Open("6".into())));
    assert!(!bans(&app).unbanning);
    app.apply(Event::Unbanned {
        server: SERVER.into(),
        user: "5".into(),
        result: Err("no".into()),
    });
    assert_eq!(app.state.notice.as_deref(), Some("no"));
    assert_eq!(bans(&app).open.as_deref(), Some("6"));
    assert_eq!(bans(&app).open_error, None);
    // Refused, it may be asked for again.
    app.dispatch(Action::Bans(BanInput::Open("5".into())));
    let again = app.dispatch(Action::Bans(BanInput::Unban));
    assert_eq!(asked(&again), Some(&BansAction::Unban("5".into())));
}

#[test]
fn only_ban_members_revokes_a_ban() {
    let mut app = granting(permission::VIEW_AUDIT_LOG);
    open(&mut app, SettingsSection::Bans);
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Bans,
        result: Ok(ServerSettingsPage::Bans(vec![ban("5", "Mallory", None)])),
    });
    app.dispatch(Action::Bans(BanInput::Open("5".into())));
    assert!(bans(&app).open_ban().is_some());
    assert!(app.dispatch(Action::Bans(BanInput::Unban)).is_empty());
}

#[test]
fn automod_loads_with_manage_server_and_sends_each_change_at_once() {
    use crate::chat::{AutomodAction, AutomodAsk, AutomodDid, AutomodKind, AutomodRule};
    let mut app = granting(permission::MANAGE_GUILD);
    let loading = open(&mut app, SettingsSection::AutoMod);
    assert!(matches!(
        loading.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerSettings {
                section: SettingsSection::AutoMod,
                ..
            }
        ))]
    ));
    let rule = AutomodRule {
        id: "900".into(),
        name: "Mentions".into(),
        kind: AutomodKind::MentionSpam,
        enabled: true,
        keywords: vec![],
        regex: vec![],
        allowed: vec![],
        presets: vec![],
        mention_limit: 20,
        raid_protection: false,
        actions: vec![AutomodAction::Block { message: None }],
        exempt_roles: vec![],
        exempt_channels: vec![],
    };
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::AutoMod,
        result: Ok(ServerSettingsPage::AutoMod(vec![rule.clone()])),
    });
    assert!(settings(&app).immediate());
    let page = |app: &Application| match &settings(app).page {
        Some(SettingsPage::AutoMod(page)) => page.rules.clone(),
        _ => panic!("AutoMod isn't open"),
    };
    let sent = app.dispatch(Action::Automod(AutomodInput::Enable("900".into())));
    assert!(matches!(
        sent.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Automod {
            server,
            ask: AutomodAsk::Enable { rule, enabled: false },
        }))] if server == SERVER && rule == "900"
    ));
    let mut off = rule;
    off.enabled = false;
    app.apply(Event::AutomodDone {
        server: SERVER.into(),
        did: AutomodDid::Enabled("900".into()),
        result: Ok(Some(Box::new(off.clone()))),
    });
    assert_eq!(page(&app), [off]);
    // Another server's answer isn't this page's.
    app.apply(Event::AutomodDone {
        server: "discord:11".into(),
        did: AutomodDid::Deleted("900".into()),
        result: Ok(None),
    });
    assert_eq!(page(&app).len(), 1);
    assert!(!settings(&app).changed());
}

/// Alice's #general holding Bob's message "d:5", with a reaction and a
/// link's embed, and her own "d:6" with an embed.
fn general_with_reactions(app: &mut Application) {
    let room = "discord:10:11";
    app.dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.dispatch(Action::SelectRoom(room.into()));
    let decorated = |item: &str, own: bool| ChatMessage {
        reactions: vec![crate::chat::Reaction {
            key: "🎉".into(),
            count: 2,
            mine: false,
            ..Default::default()
        }],
        embeds: vec![crate::chat::Embed::default()],
        ..message(item, own)
    };
    app.apply(Event::Timeline {
        room: room.into(),
        messages: timeline(vec![decorated("d:5", false), decorated("d:6", true)]),
    });
}

#[test]
fn a_moderator_removes_reactions_and_embeds_once_asked() {
    use crate::application::MessageAsk;
    let mut app = granting(permission::MANAGE_MESSAGES);
    general_with_reactions(&mut app);
    assert!(app.removes_reactions("d:5") && app.removes_embeds("d:5"));
    let ask = |app: &mut Application, ask: MessageAsk| {
        app.dispatch(Action::AskAboutMessage {
            item: "d:5".into(),
            ask,
        })
    };
    assert!(ask(&mut app, MessageAsk::RemoveAllReactions).is_empty());
    assert!(app.state.asked.is_some(), "asked first");
    assert!(app.dispatch(Action::AnswerAboutMessage(false)).is_empty());
    assert!(app.state.asked.is_none());
    ask(&mut app, MessageAsk::RemoveAllReactions);
    assert!(matches!(
        app.dispatch(Action::AnswerAboutMessage(true)).as_slice(),
        [Effect::Backend(Command::RemoveReactions { key: None, item, .. })] if item == "d:5"
    ));
    ask(&mut app, MessageAsk::RemoveReactions("🎉".into()));
    assert!(matches!(
        app.dispatch(Action::AnswerAboutMessage(true)).as_slice(),
        [Effect::Backend(Command::RemoveReactions { key: Some(key), .. })] if key == "🎉"
    ));
    // A reaction the message hasn't isn't asked about.
    ask(&mut app, MessageAsk::RemoveReactions("👍".into()));
    assert!(app.state.asked.is_none());
    // Shift on the embeds' X removes them without asking.
    assert!(matches!(
        app.dispatch(Action::ActOnMessage {
            item: "d:5".into(),
            ask: MessageAsk::RemoveEmbeds,
        })
        .as_slice(),
        [Effect::Backend(Command::SuppressEmbeds { item, .. })] if item == "d:5"
    ));
}

#[test]
fn without_manage_messages_only_ones_own_embeds_go() {
    use crate::application::MessageAsk;
    let mut app = granting(0);
    general_with_reactions(&mut app);
    assert!(!app.removes_reactions("d:5"));
    assert!(!app.removes_embeds("d:5"));
    assert!(app.removes_embeds("d:6"), "her own");
    app.dispatch(Action::AskAboutMessage {
        item: "d:5".into(),
        ask: MessageAsk::RemoveAllReactions,
    });
    assert!(app.state.asked.is_none());
    assert!(
        app.dispatch(Action::ActOnMessage {
            item: "d:5".into(),
            ask: MessageAsk::RemoveEmbeds,
        })
        .is_empty()
    );
}

#[test]
fn a_pinned_message_unpins_from_the_pins_once_asked_with_pin_messages() {
    use crate::application::{MessageAsk, Pins};
    let room = "discord:10:11";
    let pins = |app: &mut Application| {
        app.dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
        app.dispatch(Action::SelectRoom(room.into()));
        app.state.pins = Some(Pins {
            room: room.into(),
            messages: Some(Ok(vec![message("d:7", false), message("d:8", false)])),
            ..Default::default()
        });
    };
    let ask = |app: &mut Application, item: &str| {
        app.dispatch(Action::AskAboutMessage {
            item: item.into(),
            ask: MessageAsk::Unpin,
        })
    };
    let mut app = granting(0);
    pins(&mut app);
    assert!(!app.unpins("d:7"), "without Pin Messages");
    ask(&mut app, "d:7");
    assert!(app.state.asked.is_none());
    let mut app = granting(permission::PIN_MESSAGES);
    pins(&mut app);
    assert!(app.unpins("d:7") && !app.unpins("d:9"), "only those listed");
    assert!(ask(&mut app, "d:7").is_empty());
    assert!(app.state.asked.is_some(), "asked first");
    assert!(matches!(
        app.dispatch(Action::AnswerAboutMessage(true)).as_slice(),
        [Effect::Backend(Command::Pin { room: unpinned, item, pinned: false })]
            if item == "d:7" && unpinned == room
    ));
    let listed = |app: &Application| -> Vec<String> {
        match &app.state.pins.as_ref().unwrap().messages {
            Some(Ok(pinned)) => pinned.iter().map(|message| message.item.clone()).collect(),
            _ => vec![],
        }
    };
    assert_eq!(listed(&app), ["d:8"], "gone from the list at once");
    // Shift on the X unpins without asking.
    assert!(matches!(
        app.dispatch(Action::ActOnMessage {
            item: "d:8".into(),
            ask: MessageAsk::Unpin,
        })
        .as_slice(),
        [Effect::Backend(Command::Pin { item, pinned: false, .. })] if item == "d:8"
    ));
    assert!(listed(&app).is_empty());
    // Those Discord refuses to unpin are listed again, where they were.
    let refused = |app: &mut Application, room: &str, item: &str| {
        app.apply(Event::UnpinRefused {
            room: room.into(),
            item: item.into(),
        });
    };
    refused(&mut app, "discord:10:99", "d:8");
    assert!(listed(&app).is_empty(), "another channel's");
    refused(&mut app, room, "d:8");
    assert_eq!(listed(&app), ["d:8"]);
    refused(&mut app, room, "d:7");
    refused(&mut app, room, "d:7");
    assert_eq!(listed(&app), ["d:7", "d:8"]);
    assert!(app.unpins("d:7"), "to try again");
}

/// `granting(bits)` with #general's thread "Plans", which `owner` started,
/// and #ideas, a forum, with its post "Welcome", both open and unlocked.
fn with_threads(bits: u64, owner: &str) -> Application {
    let mut app = granting(bits);
    change_server(&mut app, |server| {
        server.put_channel(&serde_json::json!({
            "id": "15", "type": 15, "name": "ideas", "position": 4, "parent_id": "4"}));
        for (id, parent, name) in [("50", "11", "Plans"), ("51", "15", "Welcome")] {
            server.put_channel(&serde_json::json!({
                "id": id, "type": 11, "name": name, "parent_id": parent, "guild_id": "10",
                "owner_id": owner, "member": {"id": id, "user_id": "1", "flags": 1},
                "thread_metadata": {"archived": false, "locked": false}}));
        }
    });
    // Open, as a closed thread must be to list.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.viewing = vec!["50".into()];
    app.apply(discord_event(snapshot));
    app
}

/// Changes a thread of `with_threads`, as Discord's THREAD_UPDATE does.
fn thread_now(app: &mut Application, id: &str, archived: bool, locked: bool) {
    change_server(app, |server| {
        let thread = server.thread_mut(id).unwrap();
        thread.archived = archived;
        thread.locked = locked;
    });
}

fn thread_choices(app: &Application, room: &str) -> Vec<MenuChoice> {
    app.menu_choices(room)
        .into_iter()
        .filter(|choice| {
            matches!(
                choice,
                MenuChoice::CloseThread(_)
                    | MenuChoice::OpenThread(_)
                    | MenuChoice::LockThread(_)
                    | MenuChoice::UnlockThread(_)
            )
        })
        .collect()
}

#[test]
fn a_moderator_closes_and_locks_threads_and_posts_from_their_menu() {
    let mut app = with_threads(permission::MANAGE_THREADS, "2");
    let plans = "discord:10:50";
    assert_eq!(
        thread_choices(&app, plans),
        [
            MenuChoice::CloseThread(false),
            MenuChoice::LockThread(false)
        ]
    );
    // A forum's post says so.
    assert_eq!(
        thread_choices(&app, "discord:10:51"),
        [MenuChoice::CloseThread(true), MenuChoice::LockThread(true)]
    );
    // Before its link, as in Discord's menu.
    let choices = app.menu_choices(plans);
    let at = |wanted: MenuChoice| choices.iter().position(|choice| *choice == wanted);
    assert!(at(MenuChoice::LockThread(false)) < at(MenuChoice::CopyLink));
    let change = |app: &mut Application, choice| {
        app.dispatch(Action::ChangeThread {
            room: plans.into(),
            choice,
        })
    };
    let sent = |effects: &[Effect]| match effects {
        [
            Effect::Backend(Command::Discord(DiscordCommand::ThreadState {
                room,
                archived,
                locked,
            })),
        ] if room == plans => Some((*archived, *locked)),
        _ => None,
    };
    assert_eq!(
        sent(&change(&mut app, MenuChoice::LockThread(false))),
        Some((None, Some(true)))
    );
    assert_eq!(
        sent(&change(&mut app, MenuChoice::CloseThread(false))),
        Some((Some(true), None))
    );
    assert!(
        change(&mut app, MenuChoice::OpenThread(false)).is_empty(),
        "not offered while it's open"
    );
    // Locked, then closed and locked: it opens, and unlocking a closed one
    // opens it too, as Discord changes a closed thread only so.
    thread_now(&mut app, "50", false, true);
    assert_eq!(
        thread_choices(&app, plans),
        [
            MenuChoice::CloseThread(false),
            MenuChoice::UnlockThread(false)
        ]
    );
    thread_now(&mut app, "50", true, true);
    assert_eq!(
        thread_choices(&app, plans),
        [
            MenuChoice::OpenThread(false),
            MenuChoice::UnlockThread(false)
        ]
    );
    assert_eq!(
        sent(&change(&mut app, MenuChoice::OpenThread(false))),
        Some((Some(false), None))
    );
    assert_eq!(
        sent(&change(&mut app, MenuChoice::UnlockThread(false))),
        Some((Some(false), Some(false)))
    );
    let status = app.thread_status(plans).unwrap();
    assert!(status.archived && status.locked && status.manages && !status.post);
}

#[test]
fn a_threads_owner_closes_and_opens_it_while_it_isnt_locked() {
    let mut app = with_threads(0, "1");
    let plans = "discord:10:50";
    assert_eq!(
        thread_choices(&app, plans),
        [MenuChoice::CloseThread(false)]
    );
    thread_now(&mut app, "50", true, false);
    assert_eq!(thread_choices(&app, plans), [MenuChoice::OpenThread(false)]);
    thread_now(&mut app, "50", true, true);
    assert!(
        thread_choices(&app, plans).is_empty(),
        "locked by a moderator"
    );
    assert!(
        app.dispatch(Action::ChangeThread {
            room: plans.into(),
            choice: MenuChoice::OpenThread(false),
        })
        .is_empty()
    );
    // Someone else's thread offers neither.
    let app = with_threads(0, "2");
    assert!(thread_choices(&app, plans).is_empty());
}
