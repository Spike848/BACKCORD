//! Members and Invites in a Discord server's settings.

use super::*;
use crate::chat::{
    GuildSettings, InvitesAction, JoinMethod, ListedMember, MembersQuery, RoleMember, ServerInvite,
    ServerSettingsPage, SettingsSection,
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

fn person(id: &str, name: &str) -> RoleMember {
    RoleMember {
        id: id.into(),
        name: name.into(),
        username: None,
        avatar: format!("https://cdn/{id}.png"),
    }
}

/// A member who joined `joined` milliseconds in.
fn member(id: u64, joined: u64) -> ListedMember {
    ListedMember {
        person: person(&id.to_string(), &format!("member{id}")),
        roles: vec![],
        joined,
        timed_out_until: 0,
        unusual_dms: false,
        spammer: false,
        quarantined: false,
        pending: false,
        bypassed: false,
        joined_by: JoinMethod::Invite("abc".into()),
        bot: false,
    }
}

fn members(app: &Application) -> &MembersPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Members(page)) => page,
        _ => panic!("Members isn't open"),
    }
}

fn invites(app: &Application) -> &InvitesPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Invites(page)) => page,
        _ => panic!("Invites isn't open"),
    }
}

/// What Members asked Discord for, among the avatars it loads.
fn searched(effects: &[Effect]) -> Option<&MembersQuery> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::Members { server, query }))
            if server == SERVER =>
        {
            Some(query)
        }
        _ => None,
    })
}

fn asked(effects: &[Effect]) -> Option<&InvitesAction> {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Invites { server, action }))]
            if server == SERVER =>
        {
            Some(action)
        }
        _ => None,
    }
}

/// Members open with `listed`, newest first, of `total`.
fn listing(app: &mut Application, listed: Vec<ListedMember>, total: Option<u64>) {
    open(app, SettingsSection::Members);
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Members,
        result: Ok(ServerSettingsPage::Members {
            members: listed,
            total,
        }),
    });
}

/// Server Insights shows to those with View Server Insights alone, opens
/// on Overview as Discord read it, and reads another tab once.
#[test]
fn server_insights_opens_on_overview_and_reads_each_tab_once() {
    use crate::chat::{Insights, InsightsTab};
    assert!(
        !discord_server()
            .settings_sections(SERVER)
            .contains(&SettingsSection::Insights)
    );
    let mut app = granting(permission::VIEW_GUILD_ANALYTICS);
    assert_eq!(app.settings_sections(SERVER), [SettingsSection::Insights]);
    // It's the first page, so the settings open on it.
    let effects = app.dispatch(Action::OpenServerSettings(SERVER.into()));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::ServerSettings {
            section: SettingsSection::Insights,
            ..
        }))
    )));
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Insights,
        result: Ok(ServerSettingsPage::Insights(Box::default())),
    });
    let insights = |app: &Application| match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Insights(page)) => (**page).clone(),
        _ => panic!("Server Insights isn't open"),
    };
    assert_eq!(insights(&app).tab, InsightsTab::Overview);
    let asked = app.dispatch(Action::Insights(InsightsInput::Tab(InsightsTab::Growth)));
    assert!(matches!(
        asked.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Insights {
            server,
            tab: InsightsTab::Growth
        }))] if server == SERVER
    ));
    app.apply(Event::InsightsLoaded {
        server: SERVER.into(),
        tab: InsightsTab::Growth,
        result: Ok(Box::new(Insights {
            tab: InsightsTab::Growth,
            ..Insights::default()
        })),
    });
    assert!(insights(&app).shown().is_some());
    // Overview is kept: going back asks for nothing.
    assert!(
        app.dispatch(Action::Insights(InsightsInput::Tab(InsightsTab::Overview)))
            .is_empty()
    );
    assert!(
        app.state.server_settings.as_ref().unwrap().ready(),
        "no bar to save"
    );
}

#[test]
fn members_shows_for_moderators_and_invites_for_manage_server() {
    // Alice's Mods kick and manage roles; kicking reviews applications.
    let app = discord_server();
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::Members,
            SettingsSection::Applications,
            SettingsSection::Roles,
            SettingsSection::ModBoard
        ]
    );
    let app = granting(permission::MANAGE_NICKNAMES);
    assert_eq!(
        app.settings_sections(SERVER),
        [SettingsSection::Members, SettingsSection::ModBoard]
    );
    let app = granting(permission::MANAGE_GUILD);
    let sections = app.settings_sections(SERVER);
    let at = |section| sections.iter().position(|&known| known == section).unwrap();
    assert!(at(SettingsSection::BoostPerks) < at(SettingsSection::Members));
    assert!(at(SettingsSection::Members) < at(SettingsSection::Invites));
    assert!(at(SettingsSection::Invites) < at(SettingsSection::Safety));
    let mut app = app;
    open(&mut app, SettingsSection::Invites);
    assert!(app.state.server_settings.as_ref().unwrap().immediate());
}

#[test]
fn members_pages_through_discords_chunks_and_drops_late_answers() {
    let mut app = discord_server();
    // A full chunk, oldest last, of more.
    let chunk: Vec<_> = (0..MEMBERS_CHUNK as u64)
        .map(|n| member(1000 + n, 10_000 - n))
        .collect();
    listing(&mut app, chunk, Some(300));
    let page = members(&app);
    assert_eq!(
        (page.count(), page.pages(), page.on_page().len()),
        (300, 25, 12)
    );
    assert!(page.more && !page.searched());

    // Pages within the chunk ask for nothing; past it, for what follows
    // its last member.
    // Each answer also loads the page's avatars.
    assert_eq!(
        searched(&app.dispatch(Action::Members(MemberInput::Page(3)))),
        None
    );
    let next = app.dispatch(Action::Members(MemberInput::Page(20)));
    let query = searched(&next).cloned().unwrap();
    assert_eq!(
        query.after,
        Some((10_000 - (MEMBERS_CHUNK as u64 - 1), "1249".into()))
    );
    assert_eq!(
        searched(&app.dispatch(Action::Members(MemberInput::Page(21)))),
        None,
        "one chunk at a time"
    );
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok(((0..50).map(|n| member(2000 + n, 5_000 - n)).collect(), None)),
    });
    let page = members(&app);
    assert_eq!((page.members.len(), page.page, page.more), (300, 21, false));

    // After a member's change, the search starts over on the same page and
    // fetches past the first chunk again to fill it.
    let again = app.members_again();
    let query = searched(&again).cloned().unwrap();
    assert_eq!(query.after, None);
    let first = (0..MEMBERS_CHUNK as u64).map(|n| member(1000 + n, 10_000 - n));
    let next = app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok((first.collect(), Some(300))),
    });
    assert_eq!(members(&app).page, 21);
    let query = searched(&next).cloned().expect("the next chunk");
    assert!(query.after.is_some());
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok(((0..50).map(|n| member(2000 + n, 5_000 - n)).collect(), None)),
    });
    assert_eq!(members(&app).on_page().len(), 12);

    // A hundred a page fetch 500 at a time, as Discord's client does.
    app.dispatch(Action::Members(MemberInput::PageSize(100)));
    let search = app.dispatch(Action::Members(MemberInput::Search("member".into())));
    assert_eq!(searched(&search).map(MembersQuery::chunk), Some(500));
    app.dispatch(Action::Members(MemberInput::Search(String::new())));
    app.dispatch(Action::Members(MemberInput::PageSize(12)));

    // A search starts over; an answer to what was asked before is dropped.
    let search = app.dispatch(Action::Members(MemberInput::Search(" bob ".into())));
    let query = searched(&search).cloned().unwrap();
    assert_eq!((query.text.as_str(), &query.after), ("bob", &None));
    assert!(members(&app).members.is_empty() && members(&app).searched());
    app.apply(Event::MembersIndexing {
        server: SERVER.into(),
        query: query.clone(),
    });
    assert!(members(&app).indexing);
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query: MembersQuery::default(),
        result: Ok((vec![member(7, 1)], None)),
    });
    assert!(members(&app).fetching());
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok((vec![member(7, 1), member(8, 2)], Some(2))),
    });
    let page = members(&app);
    assert!(!page.fetching() && !page.indexing);
    // Newest first, as Discord's sort 0.
    assert_eq!(page.members[0].person.id, "8");

    // Joined Discord, oldest first: by id. Both that match are here, so
    // Discord isn't asked again.
    let sorted = app.dispatch(Action::Members(MemberInput::Sort(4)));
    assert_eq!(searched(&sorted), None);
    assert_eq!(members(&app).members[0].person.id, "7");

    // A bigger page keeps the first member shown in view.
    assert_eq!(
        searched(&app.dispatch(Action::Members(MemberInput::PageSize(7)))),
        None
    );
    app.dispatch(Action::Members(MemberInput::PageSize(25)));
    assert_eq!(members(&app).page_size, 25);
}

/// Another order of a list that's whole is what Discord would answer; one
/// with more to fetch is asked for, as its first chunk is another.
#[test]
fn a_whole_list_is_put_in_order_here_and_a_part_is_asked_for() {
    let mut app = discord_server();
    let mut few: Vec<ListedMember> = (0..40)
        .map(|n| member(1000 + n * 7 % 40, 500 + n * 11 % 40))
        .collect();
    listing(&mut app, few.clone(), Some(40));
    let ids = |list: &[ListedMember]| -> Vec<String> {
        list.iter().map(|member| member.person.id.clone()).collect()
    };
    let number = |member: &ListedMember| member.person.id.parse::<u64>().expect("an id");
    app.dispatch(Action::Members(MemberInput::Page(2)));
    for sort in [2, 3, 4, 1, 0] {
        let asked = app.dispatch(Action::Members(MemberInput::Sort(sort)));
        assert_eq!(searched(&asked), None, "{sort}");
        match sort {
            2 => few.sort_by_key(|member| member.joined),
            3 => few.sort_by_key(|member| std::cmp::Reverse(number(member))),
            4 => few.sort_by_key(number),
            _ => few.sort_by_key(|member| std::cmp::Reverse(member.joined)),
        }
        let page = members(&app);
        assert_eq!(ids(&page.members), ids(&few), "{sort}");
        assert_eq!((page.sort, page.page), (sort, 0), "from its first page");
        assert!(!page.fetching());
    }

    // Discord counts more than it sent.
    listing(&mut app, few.clone(), Some(41));
    let asked = app.dispatch(Action::Members(MemberInput::Sort(2)));
    assert_eq!(searched(&asked).map(|query| query.sort), Some(2));
    // While that's on its way the list is no whole one.
    let asked = app.dispatch(Action::Members(MemberInput::Sort(3)));
    assert_eq!(searched(&asked).map(|query| query.sort), Some(3));

    // A full chunk may have more after it.
    let chunk = (0..MEMBERS_CHUNK as u64).map(|n| member(1000 + n, 10_000 - n));
    listing(&mut app, chunk.collect(), None);
    let asked = app.dispatch(Action::Members(MemberInput::Sort(2)));
    assert_eq!(searched(&asked).map(|query| query.sort), Some(2));
}

#[test]
fn someone_who_leaves_goes_from_members_at_once() {
    let mut app = discord_server();
    listing(&mut app, vec![member(1002, 20), member(1001, 10)], Some(2));
    app.dispatch(Action::Members(MemberInput::Select("1001".into())));
    // Another server's leaving changes nothing here.
    app.apply(Event::MemberLeft {
        server: "discord:99".into(),
        user: "1001".into(),
    });
    assert_eq!(members(&app).members.len(), 2);
    // GUILD_MEMBER_REMOVE, with nothing asked of Discord again.
    app.apply(Event::MemberLeft {
        server: SERVER.into(),
        user: "1001".into(),
    });
    let page = members(&app);
    let listed: Vec<&str> = page
        .members
        .iter()
        .map(|member| member.person.id.as_str())
        .collect();
    assert_eq!(listed, ["1002"]);
    assert!(page.selected.is_empty());
    assert_eq!(page.total, Some(1));
}

#[test]
fn a_listed_members_menu_acts_in_the_settings_server() {
    let mut app = discord_server();
    let mut boss = member(600, 2);
    // Above Alice's Mods.
    boss.roles = vec!["40".into()];
    listing(&mut app, vec![member(500, 1), boss], None);
    assert_eq!(app.member_place("500"), Some(SERVER));
    let choices = app.person_choices("500");
    assert!(choices.contains(&MenuChoice::Kick));
    assert!(!choices.contains(&MenuChoice::Mention));
    // Their listed roles outrank Alice's.
    assert!(!app.person_choices("600").contains(&MenuChoice::Kick));

    app.dispatch(Action::AskMember {
        place: SERVER.into(),
        user: "500".into(),
        ask: PersonAsk::Kick,
    });
    let kick = app.dispatch(Action::AnswerPerson("spam".into()));
    assert!(matches!(
        kick.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Member { server, user, .. }))]
            if server == SERVER && user == "500"
    ));
    // Once it's done, Members shows it.
    let again = app.apply(Event::PersonSaved(Ok(())));
    let query = searched(&again).unwrap();
    assert_eq!(
        (query.text.as_str(), query.after.as_ref(), query.chunk()),
        ("", None, 250)
    );
}

fn invite(code: &str, inviter: &str, expires: Option<u64>) -> ServerInvite {
    ServerInvite {
        code: code.into(),
        inviter: Some(person(inviter, inviter)),
        channel: "#general".into(),
        uses: 1,
        max_uses: 0,
        expires,
        roles: vec![],
        bypass: false,
    }
}

/// Invites open, for Alice holding Manage Server and Create Invite.
fn invites_open(settings: GuildSettings) -> Application {
    let mut app = granting(permission::MANAGE_GUILD | permission::CREATE_INSTANT_INVITE);
    open(&mut app, SettingsSection::Invites);
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Invites,
        result: Ok(ServerSettingsPage::Invites {
            invites: vec![invite("zzz", "Carol", None), invite("aaa", "bob", Some(1))],
            settings,
        }),
    });
    app
}

/// Invites seen before show at once, and change nothing until Discord sent
/// them anew, which takes their place.
#[test]
fn a_page_seen_before_shows_at_once_and_waits_to_be_changed() {
    let answer = |result| Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Invites,
        result,
    };
    let anew = |code: &str| {
        Ok(ServerSettingsPage::Invites {
            invites: vec![invite(code, "Carol", None)],
            settings: GuildSettings::default(),
        })
    };
    let settings = |app: &Application| app.state.server_settings.clone().unwrap();
    let away_and_back = |app: &mut Application| {
        app.dispatch(Action::ServerSettingsSection(SettingsSection::Safety));
        assert!(settings(app).loading(), "Safety Setup is asked for first");
        let effects = app.dispatch(Action::ServerSettingsSection(SettingsSection::Invites));
        // Among the pictures it shows.
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::ServerSettings {
                section: SettingsSection::Invites,
                ..
            }))
        )));
    };
    let mut app = invites_open(GuildSettings::default());
    app.dispatch(Action::Invites(InviteInput::Security));
    away_and_back(&mut app);
    assert_eq!(invites(&app).invites.len(), 2, "shown at once");
    assert!(invites(&app).security.is_none(), "with nothing open");
    let revoke = || Action::Invites(InviteInput::Revoke("zzz".into()));
    let effects = app.dispatch(revoke());
    assert_eq!(asked(&effects), None, "not over older data");
    app.apply(answer(anew("zzz")));
    assert_eq!(invites(&app).invites.len(), 1);
    let effects = app.dispatch(revoke());
    assert_eq!(asked(&effects), Some(&InvitesAction::Revoke("zzz".into())));

    // Discord refuses: today's words, and nothing old left to change.
    away_and_back(&mut app);
    app.apply(answer(Err("Discord didn't send the invites.".into())));
    let now = settings(&app);
    assert!(now.page.is_none());
    assert_eq!(
        now.error.as_deref(),
        Some("Discord didn't send the invites.")
    );

    // As App Lock shuts, what's kept goes.
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Invites));
    app.apply(answer(anew("zzz")));
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Safety));
    app.forget_put_aside();
    app.dispatch(Action::ServerSettingsSection(SettingsSection::Invites));
    assert!(settings(&app).loading());

    // No answer can come any more.
    app.apply(answer(anew("zzz")));
    away_and_back(&mut app);
    app.stopped();
    let now = settings(&app);
    assert!(now.page.is_none() && now.error.is_some());
}

#[test]
fn invites_list_by_inviter_and_revoke_at_once() {
    let mut app = invites_open(GuildSettings::default());
    let codes = |app: &Application| {
        invites(app)
            .invites
            .iter()
            .map(|invite| invite.code.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(codes(&app), ["aaa", "zzz"]);
    assert!(
        app.dispatch(Action::Invites(InviteInput::Revoke("nope".into())))
            .is_empty()
    );
    let revoke = app.dispatch(Action::Invites(InviteInput::Revoke("zzz".into())));
    assert_eq!(asked(&revoke), Some(&InvitesAction::Revoke("zzz".into())));
    app.apply(Event::InviteRevoked {
        server: SERVER.into(),
        code: "zzz".into(),
        result: Ok(()),
    });
    assert_eq!(codes(&app), ["aaa"]);

    // One revoked doesn't hide that another wasn't.
    for (code, result) in [("aaa", Err("no".to_owned())), ("bbb", Ok(()))] {
        app.apply(Event::InviteRevoked {
            server: SERVER.into(),
            code: code.into(),
            result,
        });
    }
    let error = app.state.server_settings.as_ref().unwrap().error.clone();
    assert_eq!(error.as_deref(), Some("no"));
    assert_eq!(codes(&app), ["aaa"]);

    // Create Invite Link opens the invite dialog; the invite it makes is
    // listed.
    app.dispatch(Action::Invites(InviteInput::Create));
    let room = app.state.invite.as_ref().unwrap().room.clone();
    let made = app.apply(Event::InviteMade {
        room,
        ask: 1,
        result: Ok("new".into()),
    });
    assert_eq!(asked(&made), Some(&InvitesAction::Reload));
    app.apply(Event::InvitesLoaded {
        server: SERVER.into(),
        result: Ok(vec![invite("new", "Alice", None)]),
    });
    assert_eq!(codes(&app), ["new"]);
}

#[test]
fn security_actions_pause_invites_and_dms_for_some_hours() {
    let now = crate::clock::now_ms() / 1000;
    let mut app = invites_open(GuildSettings {
        dms_paused_until: Some(now + 600),
        ..GuildSettings::default()
    });
    assert!(!invites(&app).paused(now) && invites(&app).dms_paused(now));
    app.dispatch(Action::Invites(InviteInput::Security));
    let draft = invites(&app).security.clone().unwrap();
    assert_eq!((draft.hours, draft.invites, draft.dms), (2, false, true));
    // Save waits for a change.
    assert!(
        app.dispatch(Action::Invites(InviteInput::SaveSecurity))
            .is_empty()
    );
    app.dispatch(Action::Invites(InviteInput::Hours(5)));
    app.dispatch(Action::Invites(InviteInput::Hours(6)));
    app.dispatch(Action::Invites(InviteInput::PauseInvites));
    let save = app.dispatch(Action::Invites(InviteInput::SaveSecurity));
    assert_eq!(
        asked(&save),
        Some(&InvitesAction::Pause {
            invites: true,
            dms: true,
            hours: 6,
            // A time was picked: both take it.
            kept: (None, None),
        })
    );
    // A refusal keeps the dialog to try again.
    app.apply(Event::ServerPaused {
        server: SERVER.into(),
        result: Err("no".into()),
    });
    let draft = invites(&app).security.clone().unwrap();
    assert_eq!((draft.saving, draft.error.as_deref()), (false, Some("no")));
    app.dispatch(Action::Invites(InviteInput::SaveSecurity));
    app.apply(Event::ServerPaused {
        server: SERVER.into(),
        result: Ok((Some(now + 6 * 3600), Some(now + 6 * 3600))),
    });
    assert!(invites(&app).security.is_none() && invites(&app).paused(now));
}

/// A pause with no end opens as Forever, so saving another choice keeps it.
#[test]
fn security_actions_keep_an_endless_pause() {
    crate::extras::set_pause_forever(true);
    let mut app = invites_open(GuildSettings {
        features: vec!["INVITES_DISABLED".into()],
        ..GuildSettings::default()
    });
    app.dispatch(Action::Invites(InviteInput::Security));
    crate::extras::set_pause_forever(false);
    app.dispatch(Action::Invites(InviteInput::PauseDms));
    let save = app.dispatch(Action::Invites(InviteInput::SaveSecurity));
    assert_eq!(
        asked(&save),
        Some(&InvitesAction::Pause {
            invites: true,
            dms: true,
            hours: 0,
            kept: (Some(u64::MAX), None),
        })
    );
}

/// Invites enabled again show so at once, without waiting for GUILD_UPDATE.
#[test]
fn an_endless_pause_ends_with_discords_answer() {
    let now = crate::clock::now_ms() / 1000;
    let mut app = invites_open(GuildSettings {
        features: vec!["COMMUNITY".into(), "INVITES_DISABLED".into()],
        ..GuildSettings::default()
    });
    assert!(invites(&app).paused(now));
    let mut answer = |result| {
        app.dispatch(Action::Invites(InviteInput::Security));
        app.apply(Event::ServerPaused {
            server: SERVER.into(),
            result: Ok(result),
        });
        invites(&app).clone()
    };
    let page = answer((None, None));
    assert!(!page.paused(now) && page.settings.features == ["COMMUNITY"]);
    let page = answer((Some(u64::MAX), None));
    assert!(page.paused(now) && page.settings.has("INVITES_DISABLED"));
    assert_eq!(page.settings.invites_paused_until, None);
}

/// An older answer to the same search, asked again after a change, isn't
/// taken for the newer one's.
#[test]
fn members_asked_the_same_twice_take_the_last_answer() {
    let mut app = discord_server();
    listing(&mut app, vec![member(1002, 20), member(1001, 10)], Some(2));
    let first = searched(&app.members_again()).cloned().unwrap();
    let second = searched(&app.members_again()).cloned().unwrap();
    assert_eq!(first, second);
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query: first,
        result: Ok((vec![member(1002, 20), member(1001, 10)], Some(2))),
    });
    assert!(members(&app).fetching(), "the newer is still to come");
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query: second,
        result: Ok((vec![member(1002, 20)], Some(1))),
    });
    assert!(!members(&app).fetching());
    assert_eq!(members(&app).members.len(), 1);
}

/// Pausing DMs too leaves a pause on invites its own end, until a time is
/// picked.
#[test]
fn security_actions_keep_the_end_of_a_pause_left_on() {
    let now = crate::clock::now_ms() / 1000;
    let end = now + 20 * 3600;
    let mut app = invites_open(GuildSettings {
        invites_paused_until: Some(end),
        ..GuildSettings::default()
    });
    app.dispatch(Action::Invites(InviteInput::Security));
    app.dispatch(Action::Invites(InviteInput::PauseDms));
    let draft = invites(&app).security.clone().unwrap();
    assert_eq!(draft.kept(), (Some(end), None));
    // Picking the time shown restarts both.
    app.dispatch(Action::Invites(InviteInput::Hours(2)));
    let draft = invites(&app).security.clone().unwrap();
    assert!(draft.changed());
    assert_eq!(draft.kept(), (None, None));
    let save = app.dispatch(Action::Invites(InviteInput::SaveSecurity));
    assert_eq!(
        asked(&save),
        Some(&InvitesAction::Pause {
            invites: true,
            dms: true,
            hours: 2,
            kept: (None, None),
        })
    );
}

/// Members' filters search again from the start, and the members selected
/// are kicked at once, those this account may kick, after which the page
/// says how it went and searches again; Select by List looks entries up.
#[test]
fn members_filters_and_acts_on_those_selected() {
    let mut app = discord_server();
    listing(&mut app, vec![member(1002, 20), member(1001, 10)], Some(2));
    let filtered = app.dispatch(Action::Members(MemberInput::FilterRole("20".into())));
    let query = searched(&filtered).expect("a search");
    assert_eq!(query.filter.roles, ["20"]);
    assert!(members(&app).searched() && members(&app).members.is_empty());
    let query = query.clone();
    app.apply(Event::MembersFound {
        server: SERVER.into(),
        query,
        result: Ok((vec![member(1002, 20), member(1001, 10)], Some(2))),
    });
    app.dispatch(Action::Members(MemberInput::Select("1001".into())));
    app.dispatch(Action::Members(MemberInput::SelectPage));
    assert_eq!(members(&app).selected.len(), 2);
    assert!(members(&app).page_selected());
    app.dispatch(Action::Members(MemberInput::Bulk(BulkKind::Kick)));
    app.dispatch(Action::Members(MemberInput::BulkReason("raid".into())));
    let sent = app.dispatch(Action::Members(MemberInput::BulkConfirm));
    let [Effect::Backend(Command::Discord(DiscordCommand::MembersBulk { users, action, .. }))] =
        sent.as_slice()
    else {
        panic!("{} effects", sent.len());
    };
    assert_eq!(users, &["1001", "1002"]);
    assert_eq!(
        action,
        &crate::chat::BulkAction::Kick {
            reason: "raid".into()
        }
    );
    let action = action.clone();
    let again = app.apply(Event::MembersBulkDone {
        server: SERVER.into(),
        action,
        succeeded: 1,
        failed: vec!["1002".into()],
        why: Some("Missing Permissions".into()),
    });
    let page = members(&app);
    // The one Discord refused stays selected, to try again.
    assert!(page.bulk.is_none() && page.selected.len() == 1 && page.is_selected("1002"));
    assert_eq!(page.notice.as_deref(), Some("Kicked 1 member, 1 failed"));
    assert_eq!(page.notice_why.as_deref(), Some("Missing Permissions"));
    assert!(searched(&again).is_some());

    // A ban asks for a reason first.
    app.dispatch(Action::Members(MemberInput::SelectPage));
    app.dispatch(Action::Members(MemberInput::Bulk(BulkKind::Ban)));
    assert!(
        app.dispatch(Action::Members(MemberInput::BulkConfirm))
            .is_empty()
    );
    assert_eq!(
        members(&app).bulk.as_ref().unwrap().error.as_deref(),
        Some("Ban reason must be provided")
    );
    app.dispatch(Action::Members(MemberInput::BulkCancel));

    app.dispatch(Action::Members(MemberInput::ListOpen));
    assert!(
        app.dispatch(Action::Members(MemberInput::ListFind))
            .is_empty()
    );
    app.dispatch(Action::Members(MemberInput::ListText(
        "bob\n1400000000000000901".into(),
    )));
    let find = app.dispatch(Action::Members(MemberInput::ListFind));
    assert!(matches!(
        find.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::MembersByList { entries, .. }))]
            if entries == &["bob", "1400000000000000901"]
    ));
    // Cancel stops waiting, and what that search finds isn't another's.
    app.dispatch(Action::Members(MemberInput::ListCancel));
    assert!(members(&app).list.is_none());
    app.dispatch(Action::Members(MemberInput::ListOpen));
    app.dispatch(Action::Members(MemberInput::ListText("carol".into())));
    app.dispatch(Action::Members(MemberInput::ListFind));
    let listed = |entries: &[&str]| Event::MembersListed {
        server: SERVER.into(),
        entries: entries.iter().map(|&entry| entry.into()).collect(),
        result: Ok(crate::chat::MemberLookup {
            found: vec![member(1400000000000000901, 5)],
            unmatched: vec![],
        }),
    };
    app.apply(listed(&["bob", "1400000000000000901"]));
    assert!(members(&app).list.as_ref().unwrap().finding);
    app.apply(listed(&["carol"]));
    app.dispatch(Action::Members(MemberInput::ListSelect));
    let page = members(&app);
    assert!(page.list.is_none() && page.is_selected("1400000000000000901"));
}

/// Prune Members counts with Discord as its choices change, and only the
/// count for what it shows is taken; pruning closes it and searches again.
#[test]
fn prune_counts_then_prunes() {
    let mut app = discord_server();
    listing(&mut app, vec![member(1001, 10)], Some(1));
    let asked = app.dispatch(Action::Members(MemberInput::PruneOpen));
    assert!(matches!(
        asked.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Prune {
            days: 7,
            prune: false,
            ..
        }))]
    ));
    app.dispatch(Action::Members(MemberInput::PruneDays(30)));
    let counted = |days, prune, result| Event::Pruned {
        server: SERVER.into(),
        days,
        roles: vec![],
        prune,
        result,
    };
    app.apply(counted(7, false, Ok(Some(9))));
    assert_eq!(
        members(&app).prune.as_ref().unwrap().count,
        None,
        "an old count"
    );
    app.apply(counted(30, false, Ok(Some(2))));
    assert_eq!(members(&app).prune.as_ref().unwrap().count, Some(2));
    let sent = app.dispatch(Action::Members(MemberInput::PruneConfirm));
    assert!(matches!(
        sent.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Prune {
            days: 30,
            prune: true,
            ..
        }))]
    ));
    let again = app.apply(counted(30, true, Ok(Some(2))));
    assert!(searched(&again).is_some());
    let page = members(&app);
    assert!(page.prune.is_none());
    assert_eq!(page.notice.as_deref(), Some("Pruned 2 members"));
}

/// A role ticked in Prune that this account may no longer give isn't in
/// its list any more: it's never sent, and Prune waits for a new count.
#[test]
fn prune_never_sends_a_role_it_no_longer_shows() {
    let mut app = discord_server();
    listing(&mut app, vec![member(1001, 10)], Some(1));
    app.dispatch(Action::Members(MemberInput::PruneOpen));
    app.dispatch(Action::Members(MemberInput::PruneRole("30".into())));
    let counted = |roles: &[&str], count| Event::Pruned {
        server: SERVER.into(),
        days: 7,
        roles: roles.iter().map(|&role| role.into()).collect(),
        prune: false,
        result: Ok(Some(count)),
    };
    app.apply(counted(&["30"], 9));
    let dialog = members(&app).prune.as_ref().unwrap();
    assert_eq!((dialog.roles.len(), dialog.count), (1, Some(9)));

    // Helpers goes above Mods, this account's highest role.
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "30", "name": "Helpers", "position": 5,
                                "permissions": "0"}),
        );
    });
    let dialog = members(&app).prune.as_ref().unwrap();
    assert!(dialog.roles.is_empty() && dialog.count.is_none());
    let confirm = || Action::Members(MemberInput::PruneConfirm);
    assert!(app.dispatch(confirm()).is_empty(), "not before the count");
    app.apply(counted(&["30"], 9));
    assert!(app.dispatch(confirm()).is_empty(), "nor on the old one");
    app.apply(counted(&[], 2));
    assert!(matches!(
        app.dispatch(confirm()).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Prune { roles, prune: true, .. }))]
            if roles.is_empty()
    ));
}

/// The backend stopping, or starting anew, answers nothing it was asked.
/// Waiting on it, Select Members by List took nothing but Cancel, and Prune,
/// while it kicked, not even that.
#[test]
fn select_by_list_and_prune_can_be_tried_again_once_the_backend_goes() {
    for restarts in [false, true] {
        let end = |app: &mut Application| {
            if restarts {
                app.apply(Event::Restarting("Tries again in 2 s.".into()));
            } else {
                app.stopped();
            }
        };
        let mut app = discord_server();
        listing(&mut app, vec![member(1001, 10)], Some(1));
        app.dispatch(Action::Members(MemberInput::ListOpen));
        app.dispatch(Action::Members(MemberInput::ListText("bob".into())));
        app.dispatch(Action::Members(MemberInput::ListFind));
        assert!(members(&app).list.as_ref().unwrap().finding);
        end(&mut app);
        let dialog = members(&app).list.as_ref().expect("still open");
        assert!(!dialog.finding && dialog.text == "bob");
        assert_eq!(dialog.error.as_deref(), Some(STOPPED));
        let again = app.dispatch(Action::Members(MemberInput::ListFind));
        assert_eq!(again.len(), 1, "it's asked again");

        // Prune, as it counts whom it would kick.
        let mut app = discord_server();
        listing(&mut app, vec![member(1001, 10)], Some(1));
        app.dispatch(Action::Members(MemberInput::PruneOpen));
        end(&mut app);
        let dialog = members(&app).prune.as_ref().expect("still open");
        assert_eq!(dialog.error.as_deref(), Some(STOPPED));
        // Another choice counts again; then as it kicks them.
        app.dispatch(Action::Members(MemberInput::PruneDays(30)));
        app.apply(Event::Pruned {
            server: SERVER.into(),
            days: 30,
            roles: vec![],
            prune: false,
            result: Ok(Some(2)),
        });
        app.dispatch(Action::Members(MemberInput::PruneConfirm));
        assert!(members(&app).prune.as_ref().unwrap().pruning);
        end(&mut app);
        let dialog = members(&app).prune.as_ref().expect("still open");
        assert!(!dialog.pruning);
        assert_eq!(dialog.error.as_deref(), Some(STOPPED));
        let again = app.dispatch(Action::Members(MemberInput::PruneConfirm));
        assert_eq!(again.len(), 1, "it's asked again");
    }
}

#[test]
fn a_timeout_only_the_search_found_goes_once_its_removed() {
    use crate::chat::MemberChange;
    let mut timed_out = member(500, 1);
    timed_out.timed_out_until = crate::clock::now_ms() + 60_000;
    let remove = || Action::ChangeMember {
        place: SERVER.into(),
        user: "500".into(),
        change: MemberChange::Timeout {
            until_ms: None,
            reason: String::new(),
        },
    };

    let mut app = granting(permission::MODERATE_MEMBERS);
    app.dispatch(Action::OpenModView {
        place: SERVER.into(),
        user: "500".into(),
    });
    app.apply(Event::ModViewLoaded {
        server: SERVER.into(),
        user: "500".into(),
        member: Ok(Some(timed_out.clone())),
        messages: Err("no".into()),
    });
    assert!(app.timed_out_until(SERVER, "500").is_some());
    assert_eq!(app.dispatch(remove()).len(), 1);
    assert_eq!(app.timed_out_until(SERVER, "500"), None);

    // Members' list, which only a new search changes. Time Out Members alone
    // doesn't open a server's settings.
    let mut app = granting(permission::MODERATE_MEMBERS | permission::MANAGE_NICKNAMES);
    listing(&mut app, vec![timed_out], Some(1));
    assert!(app.timed_out_until(SERVER, "500").is_some());
    assert_eq!(app.dispatch(remove()).len(), 1);
    assert_eq!(app.timed_out_until(SERVER, "500"), None);
}

#[test]
fn mod_view_opens_for_moderators_and_shows_what_discord_found() {
    use crate::chat::{ModViewMessage, ModViewMessages};
    let mut app = discord_server();
    // Alice's Mods kick and manage roles; her own, or without either, none.
    assert!(app.offers_mod_view(SERVER, "500"));
    assert!(!app.offers_mod_view(SERVER, "1"));
    assert!(!granting(permission::SEND_MESSAGES).offers_mod_view(SERVER, "500"));

    let open = app.dispatch(Action::OpenModView {
        place: SERVER.into(),
        user: "500".into(),
    });
    assert!(matches!(
        &open[..],
        [Effect::Backend(Command::Discord(DiscordCommand::ModView { server, user }))]
            if server == SERVER && user == "500"
    ));
    let shown = app.state.mod_view.as_ref().unwrap();
    assert_eq!(
        (&shown.member, &shown.messages),
        (&Fetched::Loading, &Fetched::Loading)
    );
    // What she may do to them, as their menu offers it.
    assert_eq!(
        app.mod_view_actions(),
        [MenuChoice::Message, MenuChoice::Kick, MenuChoice::CopyId]
    );
    let held = app.mod_permissions(SERVER, "1");
    assert_eq!(held.elevated.len(), 2);
    assert!(held.elevated.contains(&"Manage Roles"));
    assert!(held.all > 2);
    assert_eq!(
        app.mod_permissions(SERVER, "500").elevated,
        Vec::<&str>::new()
    );

    // An answer about someone else is dropped.
    let messages = ModViewMessages {
        total: 3,
        recent: vec![ModViewMessage {
            room: "discord:10:11".into(),
            item: "e:7".into(),
            body: "hi".into(),
            ..ModViewMessage::default()
        }],
    };
    app.apply(Event::ModViewLoaded {
        server: SERVER.into(),
        user: "600".into(),
        member: Ok(Some(member(600, 1))),
        messages: Ok(messages),
    });
    assert_eq!(
        app.state.mod_view.as_ref().unwrap().member,
        Fetched::Loading
    );
    let mut timed_out = member(500, 1);
    timed_out.timed_out_until = crate::clock::now_ms() + 60_000;
    app.apply(Event::ModViewLoaded {
        server: SERVER.into(),
        user: "500".into(),
        member: Ok(Some(timed_out)),
        messages: Err("no".into()),
    });
    let shown = app.state.mod_view.as_ref().unwrap();
    assert_eq!(
        shown.member.found().unwrap().as_ref().unwrap().person.id,
        "500"
    );
    assert_eq!(shown.messages, Fetched::Failed("no".into()));
    // Their timeout, which only the search told of, counts.
    assert!(app.timed_out_until(SERVER, "500").is_some());

    // Try Again asks anew; with the connection gone, nothing waits on.
    assert!(shown.failed());
    assert_eq!(app.dispatch(Action::RetryModView).len(), 1);
    assert!(app.dispatch(Action::RetryModView).is_empty(), "on its way");
    let shown = app.state.mod_view.as_mut().unwrap();
    shown.stopped();
    assert_eq!(shown.member, Fetched::Failed(STOPPED.into()));
    assert_eq!(shown.messages, Fetched::Failed(STOPPED.into()));

    app.dispatch(Action::CloseModView);
    assert!(app.state.mod_view.is_none());
}
