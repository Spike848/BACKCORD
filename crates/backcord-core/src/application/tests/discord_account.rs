//! The Discord account: linking it, its status, and the game it shares.

use super::*;

/// Conversation Summaries' and Server Hub's answers read with one account
/// used to stay for the next, and one still on its way came to it.
#[test]
#[cfg(feature = "discord")]
fn an_unlinked_accounts_summaries_go_with_it() {
    let mut app = connected();
    let came = |key: &str| Event::ChannelExtrasRead {
        key: key.into(),
        body: Ok(serde_json::json!({"summaries": []})),
    };
    for key in ["summaries:11", "summaries:12"] {
        app.state.channel_extras_reads.insert(key.into(), None);
    }
    app.apply(came("summaries:11"));
    assert!(app.state.channel_extras_reads["summaries:11"].is_some());
    app.forget_discord();
    app.apply(came("summaries:12"));
    assert!(app.state.channel_extras_reads.is_empty());
}

/// The account's avatar, asked for while no Discord was there to fetch it,
/// is asked for again once the account is in.
#[test]
#[cfg(feature = "discord")]
fn an_avatar_lost_in_a_switch_is_asked_for_again() {
    use backcord_discord::service::{Snapshot, Status};
    const FACE: &str = "https://cdn.discordapp.com/avatars/2/face.png?size=80";
    let asks = |effects: Vec<Effect>| {
        effects.iter().any(|effect| {
            matches!(effect, Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls)))
                if urls.iter().any(|url| url == FACE))
        })
    };
    let mut app = connected();
    app.apply(Event::AccountSwitched {
        restart: false,
        failed: None,
    });
    let saved = crate::chat::SavedAccount {
        id: "2".into(),
        name: "bob".into(),
        avatar: Some(FACE.into()),
    };
    assert!(asks(app.apply(Event::SavedAccounts(vec![saved]))));
    let linked = || {
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("2".into()),
            ..Default::default()
        })
    };
    assert!(asks(app.apply(linked())), "the one before was lost");
    assert!(!asks(app.apply(linked())), "once an account");
    // Nor does one the backend couldn't take stay asked for.
    let lost = Command::Discord(DiscordCommand::Pictures(vec![FACE.into()]));
    app.backend_failed(&lost);
    assert!(asks(app.apply(linked())));
}

/// A chat window shares the main window's login: it neither switches it nor
/// keeps it, doesn't sign it out, and signs nothing out when Discord
/// refuses it.
#[test]
#[cfg(feature = "discord")]
fn a_chat_window_leaves_the_login_to_the_main_window() {
    use backcord_discord::service::{REFUSED_LOGIN, Snapshot, Status};
    let mut app = connected();
    app.state.busy = false;
    app.state.account_name = Some("alice".into());
    scheduled::AS_CHAT_WINDOW.set(true);
    let snapshot = |status| {
        discord_event(Snapshot {
            status,
            user_id: Some("1".into()),
            ..Default::default()
        })
    };
    let online = app.apply(snapshot(Status::Online));
    assert!(!online.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Remember(_)))
    )));
    for to in [Some("2".to_owned()), None] {
        app.state.notice = None;
        assert!(app.dispatch(Action::SwitchAccount(to)).is_empty());
        assert!(!app.state.busy);
        assert_eq!(
            app.state.notice.as_deref(),
            Some("Switch accounts in BACKCORD's main window.")
        );
    }
    // Log Out here signed out every window and deleted what's kept.
    for out in [Action::Logout, Action::LogoutKeeping, Action::UnlinkDiscord] {
        app.state.notice = None;
        app.state.account_name = Some("alice".into());
        assert!(app.dispatch(out).is_empty());
        assert!(!app.state.busy);
        assert_eq!(
            app.state.notice.as_deref(),
            Some("Sign out in BACKCORD's main window.")
        );
    }
    let refused = app.apply(snapshot(Status::Offline(REFUSED_LOGIN.into())));
    assert!(refused.is_empty(), "the main window signs it out");
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Failed(note)) if note == REFUSED_LOGIN
    ));
    scheduled::AS_CHAT_WINDOW.set(false);
}

/// The first DM, "30", muted with something to read, and the server
/// "10" with two channels and a forum, "23".
#[cfg(feature = "discord")]
fn dms_and_a_server(
    status: backcord_discord::service::Status,
    dms: &[&str],
) -> backcord_discord::service::Snapshot {
    use backcord_discord::{
        ready::{Channel, Server},
        service::{Conversation, Snapshot},
    };
    let channel = |id: &str, forum: bool| Channel {
        id: id.into(),
        name: format!("channel-{id}"),
        forum: forum.then(Default::default),
        ..Default::default()
    };
    let marks = |behind| ChannelMarks {
        behind,
        muted: behind,
        ..Default::default()
    };
    Snapshot {
        status,
        user_id: Some("1".into()),
        servers: vec![marked(
            Server {
                id: "10".into(),
                name: "Test".into(),
                text_channels: vec![
                    channel("21", false),
                    channel("22", false),
                    channel("23", true),
                ],
                ..Default::default()
            },
            &[("21", marks(true)), ("23", marks(true))],
        )],
        conversations: dms
            .iter()
            .map(|id| {
                Arc::new(Conversation {
                    id: (*id).into(),
                    name: "DM".into(),
                    person: Some(format!("person-{id}")),
                    people: 2,
                    muted: true,
                    behind: true,
                    ..Default::default()
                })
            })
            .collect(),
        ..Default::default()
    }
}

/// The conversations `effects` open, and those they mark read.
#[cfg(feature = "discord")]
fn opened_and_read(effects: &[Effect]) -> (Vec<String>, Vec<String>) {
    let opened = effects.iter().filter_map(|effect| match effect {
        Effect::Backend(Command::Open(room)) => Some(room.clone()),
        _ => None,
    });
    let read = effects.iter().filter_map(|effect| match effect {
        Effect::Backend(Command::MarkRead { room, .. }) => Some(room.clone()),
        _ => None,
    });
    (opened.collect(), read.collect())
}

/// The list kept on this computer, its messages shown in front, then the
/// one Discord sends: what each of the two opened and marked read.
#[cfg(feature = "discord")]
fn starts(app: &mut Application) -> [(Vec<String>, Vec<String>); 2] {
    use backcord_discord::service::Status;
    app.window_focused(true);
    let kept = app.apply(discord_event(dms_and_a_server(
        Status::Connecting,
        &["30", "31"],
    )));
    if app.state.selected.is_some() {
        app.state.room_ready = true;
        app.dispatch(Action::Reading(true));
    }
    let online = app.apply(discord_event(dms_and_a_server(
        Status::Online,
        &["30", "31"],
    )));
    [opened_and_read(&kept), opened_and_read(&online)]
}

/// A chat window opened on the first DM, as the main one does, loaded it
/// and could mark it read, before its own conversation opened.
#[test]
#[cfg(feature = "discord")]
fn a_chat_window_never_opens_or_reads_the_first_dm() {
    let first = "discord:@me:30".to_owned();
    // The main window does.
    let mut app = Application::default();
    let [kept, online] = starts(&mut app);
    assert_eq!(kept, (vec![first.clone()], vec![]));
    assert_eq!(online, (vec![], vec![first.clone()]));

    for own in ["discord:@me:31", "discord:10:22", "discord:10:21"] {
        scheduled::AS_WINDOW_OF.set(Some(own.to_owned()));
        let mut app = Application::default();
        let [kept, online] = starts(&mut app);
        assert_eq!(kept.0, [own], "its own alone, at once");
        assert!(online.0.is_empty(), "and once");
        assert_eq!(app.state.selected.as_deref(), Some(own));
        assert!(!app.state.can_go_back(), "nothing showed before it");
        for read in kept.1.iter().chain(&online.1) {
            assert_eq!(read, own, "nothing else is read");
        }
        // From here on it goes where it's asked to.
        app.dispatch(Action::Open(first.clone()));
        assert_eq!(app.state.selected.as_ref(), Some(&first));
        app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
        assert!(app.state.selected.is_some());
    }
    scheduled::AS_WINDOW_OF.set(None);
}

/// Its conversation isn't listed yet, such as a thread nobody joined: no
/// other opens meanwhile, and no channel of its server on the way.
#[test]
#[cfg(feature = "discord")]
fn a_chat_window_waits_for_a_conversation_not_listed_yet() {
    use backcord_discord::service::Status;
    let own = "discord:@me:32";
    scheduled::AS_WINDOW_OF.set(Some(own.to_owned()));
    let mut app = Application::default();
    for (opened, read) in starts(&mut app) {
        assert!(opened.is_empty() && read.is_empty());
    }
    assert_eq!(app.state.selected, None);
    // A DM that isn't there: it says so, with nothing in its place.
    app.dispatch(Action::OpenChat(own.into()));
    assert!(app.state.notice.is_some());
    assert_eq!(app.state.selected, None);
    let listed = app.apply(discord_event(dms_and_a_server(
        Status::Online,
        &["32", "30", "31"],
    )));
    assert_eq!(opened_and_read(&listed).0, [own]);

    // A thread is asked for, and opens once as it lists.
    let thread = "discord:10:40";
    scheduled::AS_WINDOW_OF.set(Some(thread.to_owned()));
    let mut app = Application::default();
    starts(&mut app);
    let asked = app.dispatch(Action::OpenChat(thread.into()));
    assert!(asked.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::OpenThread { room, .. })) if room == thread
    )));
    assert!(opened_and_read(&asked).0.is_empty());
    assert_eq!(app.state.notice, None);
    // Listed as a channel here: only its room matters.
    let mut snapshot = dms_and_a_server(Status::Online, &["30"]);
    snapshot.servers = vec![marked(
        backcord_discord::ready::Server {
            id: "10".into(),
            name: "Test".into(),
            text_channels: ["21", "40"]
                .map(|id| backcord_discord::ready::Channel {
                    id: id.into(),
                    name: id.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        },
        &[],
    )];
    let listed = app.apply(discord_event(snapshot));
    assert_eq!(opened_and_read(&listed).0, [thread]);
    assert_eq!(app.pending_open, None);
    scheduled::AS_WINDOW_OF.set(None);
}

/// A server left on a forum opened it on the way to the chat window's
/// channel, which marks a forum read.
#[test]
#[cfg(feature = "discord")]
fn a_chat_window_passes_no_forum_on_the_way_to_its_channel() {
    let own = "discord:10:22";
    scheduled::AS_WINDOW_OF.set(Some(own.to_owned()));
    let mut app = Application::default();
    app.last_selected.insert(
        Navigation::Server("discord:10".into()),
        "discord:10:23".into(),
    );
    let [kept, online] = starts(&mut app);
    scheduled::AS_WINDOW_OF.set(None);
    assert_eq!(kept, (vec![own.to_owned()], vec![]));
    assert_eq!(online, (vec![], vec![]));
}

/// What a chat window asks for ahead of its pickers and the Shop, which it
/// seldom opens: not what the main window already keeps on disk for both.
#[test]
#[cfg(feature = "discord")]
fn a_chat_window_reads_ahead_only_what_it_alone_needs() {
    use backcord_discord::service::Status;
    let ahead = |app: &mut Application| {
        let mut snapshot = dms_and_a_server(Status::Online, &["30"]);
        let mut server = backcord_discord::ready::Server::clone(&snapshot.servers[0]);
        server.icon = Some("https://cdn.discordapp.com/icons/10/a.png".into());
        snapshot.servers = vec![marked(server, &[])];
        app.state.shop.precached = false;
        let effects = app.apply(discord_event(snapshot));
        let asks = |wanted: fn(&DiscordCommand) -> bool| {
            effects.iter().any(
                |effect| matches!(effect, Effect::Backend(Command::Discord(ask)) if wanted(ask)),
            )
        };
        [
            asks(|ask| matches!(ask, DiscordCommand::GifCategories)),
            asks(|ask| {
                matches!(ask, DiscordCommand::PrefetchPictures(urls)
                if urls.iter().any(|url| url.contains("/icons/10/")))
            }),
            asks(|ask| matches!(ask, DiscordCommand::Shop(crate::chat::ShopAsk::Precache))),
            // The composer suggests from these, and stars show on GIFs.
            asks(|ask| matches!(ask, DiscordCommand::FavoriteGifs)),
            asks(|ask| matches!(ask, DiscordCommand::StickerPacks)),
        ]
    };
    assert_eq!(ahead(&mut Application::default()), [true; 5]);

    scheduled::AS_CHAT_WINDOW.set(true);
    let mut app = Application::default();
    assert_eq!(ahead(&mut app), [false, false, false, true, true]);
    // The picker's home is asked for as it opens.
    app.state.room_ready = true;
    app.state.busy = false;
    assert!(app.open_gifs().iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::GifCategories))
    )));
    // A provider's home isn't kept on disk, so it's still read ahead.
    #[cfg(feature = "test-fixtures")]
    {
        use crate::image_extras::{GifProvider, set_gif_provider};
        set_gif_provider(Some((GifProvider::Tenor, "key".into())));
        let provided = ahead(&mut Application::default());
        set_gif_provider(None);
        assert_eq!(provided, [true, false, false, true, true]);
    }
    scheduled::AS_CHAT_WINDOW.set(false);
}

#[test]
#[cfg(feature = "discord")]
fn switching_accounts_keeps_the_login_and_connects_the_other() {
    use crate::chat::SavedAccount;
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.state.busy = false;
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.state.account_name = Some("alice".into());
    assert!(matches!(
        app.dispatch(Action::LoadAccounts).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Accounts))]
    ));
    let bob = SavedAccount {
        id: "2".into(),
        name: "bob".into(),
        avatar: None,
    };
    app.apply(Event::SavedAccounts(vec![bob.clone()]));
    assert_eq!(app.state.saved_accounts, vec![bob]);
    // Switching to the account it is does nothing.
    assert!(
        app.dispatch(Action::SwitchAccount(Some("1".into())))
            .is_empty()
    );
    // The account it leaves is kept, by its id and name.
    let switched = app.dispatch(Action::SwitchAccount(Some("2".into())));
    assert!(matches!(
        switched.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Switch {
            current: Some(current),
            to: Some(to),
        }))] if current.id == "1" && current.name == "alice" && to == "2"
    ));
    // The other connects afresh.
    assert!(matches!(
        app.apply(Event::AccountSwitched {
            restart: true,
            failed: None
        })
        .as_slice(),
        [Effect::Start(crate::chat::Start::Restore)]
    ));
    assert!(!app.state.discord_linked);
    // Adding one ends at the sign-in.
    let mut app = connected();
    app.state.busy = false;
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    assert!(matches!(
        app.dispatch(Action::SwitchAccount(None)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Switch {
            to: None,
            ..
        }))]
    ));
    assert!(
        app.apply(Event::AccountSwitched {
            restart: false,
            failed: None
        })
        .is_empty()
    );
    assert!(app.state.account.is_none());
}

/// Switching back to an account shows the conversation it was left on, with
/// the messages that showed, as it lists its conversations again.
#[test]
#[cfg(feature = "discord")]
fn an_account_switched_back_to_shows_where_it_was_left() {
    use backcord_discord::service::{Conversation, Snapshot, Status};
    let snapshot = |user: &str, dms: &[&str]| Snapshot {
        status: Status::Online,
        user_id: Some(user.into()),
        conversations: dms
            .iter()
            .map(|id| {
                Arc::new(Conversation {
                    id: (*id).into(),
                    name: format!("DM {id}"),
                    people: 2,
                    ..Default::default()
                })
            })
            .collect(),
        ..Default::default()
    };
    let switch = |app: &mut Application, to: &str| {
        app.state.busy = false;
        assert!(
            !app.dispatch(Action::SwitchAccount(Some(to.into())))
                .is_empty()
        );
        app.apply(Event::AccountSwitched {
            restart: true,
            failed: None,
        });
        assert!(app.state.selected.is_none());
    };
    let mut app = Application::default();
    app.apply(discord_event(snapshot("1", &["30", "31"])));
    app.dispatch(Action::Open("discord:@me:31".into()));
    app.apply(Event::Timeline {
        room: "discord:@me:31".into(),
        messages: timeline(vec![message("a", false)]),
    });
    // The other has its own conversations, and none of the first's.
    switch(&mut app, "2");
    app.apply(discord_event(snapshot("2", &["40"])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:40"));
    assert!(app.state.messages.is_empty());
    // Nothing shows until the account lists its conversations.
    switch(&mut app, "1");
    app.apply(discord_event(snapshot("1", &[])));
    assert!(app.state.selected.is_none());
    app.apply(discord_event(snapshot("1", &["30", "31"])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:31"));
    assert_eq!(app.state.messages.len(), 1);
    // A screen of the DM list comes back too.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    switch(&mut app, "2");
    app.apply(discord_event(snapshot("2", &["40"])));
    switch(&mut app, "1");
    app.apply(discord_event(snapshot("1", &["30", "31"])));
    assert_eq!(app.state.dm_screen, Some(DmScreen::Friends));
    // One forgotten meanwhile begins afresh.
    app.dispatch(Action::Open("discord:@me:31".into()));
    switch(&mut app, "2");
    app.dispatch(Action::ForgetAccount("1".into()));
    app.apply(discord_event(snapshot("2", &["40"])));
    switch(&mut app, "1");
    app.apply(discord_event(snapshot("1", &["30", "31"])));
    assert_eq!(app.state.selected.as_deref(), Some("discord:@me:30"));
}

#[test]
#[cfg(feature = "discord")]
fn links_discord_by_qr_code_and_unlinks_it() {
    use crate::discord_link::Progress;
    use backcord_discord::service::{Snapshot, Status};
    // Signed in to Matrix, BACKCORD links Discord from settings and connects it.
    let mut app = connected();
    assert!(matches!(
        app.dispatch(Action::LinkDiscord).as_slice(),
        [Effect::LinkDiscord]
    ));
    assert_eq!(app.state.discord_qr, Some(QrLink::Starting));
    assert!(
        app.dispatch(Action::LinkDiscord).is_empty(),
        "one code at once"
    );
    app.linking_qr(Progress::Code("https://discord.com/ra/one".into()));
    assert_eq!(
        app.state.discord_qr,
        Some(QrLink::Code("https://discord.com/ra/one".into()))
    );
    // The code is beside the form's linking: what the form says doesn't
    // touch it.
    assert_eq!(app.state.discord_link, None);
    // An expired code makes way for a new one.
    assert!(matches!(
        app.linking_qr(Progress::Expired).as_slice(),
        [Effect::LinkDiscord]
    ));
    assert_eq!(app.state.discord_qr, Some(QrLink::Starting));
    // Without a code first, it's a failure, not a loop.
    assert!(app.linking_qr(Progress::Expired).is_empty());
    assert!(matches!(app.state.discord_qr, Some(QrLink::Failed(_))));
    // A failed code stays failed, not connecting again in a loop.
    assert!(app.linking_qr(Progress::Expired).is_empty());
    assert!(app.linking_qr(Progress::Cancelled).is_empty());
    assert!(matches!(app.state.discord_qr, Some(QrLink::Failed(_))));
    app.dispatch(Action::LinkDiscord);
    app.linking_qr(Progress::Code("https://discord.com/ra/two".into()));
    app.linking_qr(Progress::Scanned {
        name: "alice".into(),
        avatar: "https://cdn.discordapp.com/embed/avatars/0.png".into(),
    });
    assert!(matches!(
        &app.state.discord_qr,
        Some(QrLink::Scanned { name, .. }) if name == "alice"
    ));
    // Cancelled on the phone: a new code, as Discord's card shows.
    assert!(matches!(
        app.linking_qr(Progress::Cancelled).as_slice(),
        [Effect::LinkDiscord]
    ));
    assert_eq!(app.state.discord_qr, Some(QrLink::Starting));
    // "Not you? Start over": the code's linking starts again.
    app.linking_qr(Progress::Code("https://discord.com/ra/three".into()));
    app.linking_qr(Progress::Scanned {
        name: "alice".into(),
        avatar: String::new(),
    });
    assert!(matches!(
        app.dispatch(Action::RestartDiscordQr).as_slice(),
        [Effect::StopDiscordQr, Effect::LinkDiscord]
    ));
    app.linking_qr(Progress::Code("https://discord.com/ra/four".into()));
    // Discord wants a captcha: the browser opens its page, and the dialog
    // can open it again.
    let page = "http://127.0.0.1:9/captcha/1".to_owned();
    assert!(matches!(
        app.linking_qr(Progress::Captcha(page.clone())).as_slice(),
        [Effect::OpenPage(opened)] if *opened == page
    ));
    assert_eq!(app.state.discord_qr, Some(QrLink::Captcha(page.clone())));
    assert!(matches!(
        app.dispatch(Action::OpenDiscordCaptcha).as_slice(),
        [Effect::OpenPage(opened)] if *opened == page
    ));
    assert!(matches!(
        app.linking_qr(Progress::Linked).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Start))]
    ));
    assert_eq!(app.state.discord_qr, None);
    assert_eq!(app.state.discord_link, None);
    assert!(app.state.discord_linked);
    assert!(
        app.dispatch(Action::LinkDiscord).is_empty(),
        "already linked"
    );

    // Unlinking forgets everything Discord showed.
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friends: vec!["2".into()].into(),
        ..Default::default()
    }));
    assert!(matches!(
        app.dispatch(Action::UnlinkDiscord).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Unlink))]
    ));
    app.state.security.notice = Some("Email changed.".into());
    app.state.update_password = true;
    app.state.accepting_agreements = true;
    app.state.account_profile = Some(Default::default());
    app.apply(Event::DiscordUnlinked);
    assert!(app.state.account_profile.is_none());
    assert!(!app.state.discord_linked);
    assert_eq!(app.state.discord_user, None);
    assert!(app.state.discord_friends.is_empty());
    // Nor does My Account keep the old account's pages or asks.
    assert_eq!(app.state.security.notice, None);
    assert!(!app.state.update_password && !app.state.accepting_agreements);

    // A code's task that ended without a word leaves Try again, and a
    // form's that ended waiting does too; one that said its end doesn't.
    app.dispatch(Action::LinkDiscord);
    app.dispatch(Action::DiscordLinkEnded { qr: true });
    assert_eq!(
        app.state.discord_qr,
        Some(QrLink::Failed(crate::application::LINK_BROKE.into()))
    );
    app.dispatch(Action::StopDiscordQr);
    app.state.discord_link = Some(DiscordLink::Checking);
    app.dispatch(Action::DiscordLinkEnded { qr: false });
    assert_eq!(
        app.state.discord_link,
        Some(DiscordLink::Failed(crate::application::LINK_BROKE.into()))
    );
    app.dispatch(Action::DiscordLinkEnded { qr: false });
    app.state.discord_link = None;

    // Stopping the code ignores what its stopped linking says next.
    app.dispatch(Action::LinkDiscord);
    assert!(matches!(
        app.dispatch(Action::StopDiscordQr).as_slice(),
        [Effect::StopDiscordQr]
    ));
    assert!(app.linking_qr(Progress::Linked).is_empty());
    assert!(!app.state.discord_linked);

    // Without a session, as in a build without Matrix, linking signs in.
    let mut app = Application::default();
    app.dispatch(Action::LinkDiscord);
    assert!(matches!(
        app.linking_qr(Progress::Linked).as_slice(),
        [Effect::Start(chat::Start::Restore)]
    ));
    assert!(app.state.busy);
}

#[test]
#[cfg(feature = "discord")]
fn links_discord_by_token() {
    use crate::discord_link::Progress;
    let mut app = Application::default();
    assert!(
        app.dispatch(Action::LinkDiscordToken("  ".into()))
            .is_empty(),
        "nothing pasted"
    );
    assert!(matches!(
        app.dispatch(Action::LinkDiscordToken("abc.def".into())).as_slice(),
        [Effect::LinkDiscordToken(token)] if token == "abc.def"
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    app.linking(Progress::Failed("Discord didn't accept that token.".into()));
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Failed(_))
    ));
    // Pasted again, it signs in as linking by QR code does.
    app.dispatch(Action::LinkDiscordToken("abc.def".into()));
    assert!(matches!(
        app.linking(Progress::Linked).as_slice(),
        [Effect::Start(chat::Start::Restore)]
    ));
    assert!(app.state.discord_linked);
}

/// It stayed among those to go on with, refused at each click.
#[test]
#[cfg(feature = "discord")]
fn a_saved_account_discord_refuses_is_listed_again_as_signed_out() {
    use crate::discord_link::{Progress, SAVED_LOGGED_OUT};
    let mut app = Application::default();
    app.dispatch(Action::UseSavedAccount("1".into()));
    assert!(matches!(
        app.linking(Progress::Failed(SAVED_LOGGED_OUT.into()))
            .as_slice(),
        [Effect::ListSavedAccounts]
    ));
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Failed(_))
    ));
    // Any other failure says nothing of its login.
    app.dispatch(Action::UseSavedAccount("1".into()));
    assert!(
        app.linking(Progress::Failed("No connection.".into()))
            .is_empty()
    );
}

#[test]
#[cfg(feature = "discord")]
fn the_add_friend_page_goes_when_the_friends_screen_does() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::DirectMessages));
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    app.dispatch(Action::OpenAddFriend);
    assert!(app.state.add_friend.is_some());
    // The friends screen again leaves it, friend requests are another screen.
    app.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    assert!(app.state.add_friend.is_some());
    app.dispatch(Action::OpenDmScreen(DmScreen::Requests));
    assert!(app.state.add_friend.is_none());
}

#[test]
#[cfg(feature = "discord")]
fn adds_friends_by_username_and_sets_the_custom_status() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));

    app.dispatch(Action::OpenAddFriend);
    assert!(matches!(
        app.dispatch(Action::AddFriend(" @Erin ".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::AddFriend { username }))] if username == "erin"
    ));
    assert!(
        app.dispatch(Action::AddFriend("erin".into())).is_empty(),
        "one request at a time"
    );
    app.apply(Event::FriendAdded(Err(
        "Discord has nobody by that username.".into(),
    )));
    let dialog = app.state.add_friend.as_ref().expect("still open");
    assert!(!dialog.sending);
    assert!(matches!(&dialog.outcome, Some(Err(_))));

    app.dispatch(Action::OpenStatusEditor);
    assert_eq!(
        app.dispatch(Action::SetCustomStatus {
            emoji: Some(":pog:".into()),
            text: "Hi".into(),
            clear_after: ClearAfter::Never,
        })
        .len(),
        0
    );
    assert_eq!(
        app.state
            .status_editor
            .as_ref()
            .and_then(|editor| editor.error.as_deref()),
        Some("A custom emoji in a status needs Discord Nitro.")
    );
    let effects = app.dispatch(Action::SetCustomStatus {
        emoji: Some("🔧".into()),
        text: " Fixing the bridge ".into(),
        clear_after: ClearAfter::Minutes(30),
    });
    let [Effect::Backend(Command::Discord(DiscordCommand::SetCustomStatus(Some(status), _)))] =
        effects.as_slice()
    else {
        panic!("the status goes to Discord");
    };
    assert_eq!(status.text, "Fixing the bridge");
    assert_eq!(status.emoji.as_deref(), Some("🔧"));
    let left = status.expires_at_ms.unwrap() as i64 - chrono::Local::now().timestamp_millis();
    assert!((29 * 60_000..=30 * 60_000).contains(&left));
    app.apply(Event::CustomStatusSet(chat::StatusFrom::Dialog, Ok(())));
    assert!(app.state.status_editor.is_none());

    // Nothing to say clears it.
    app.dispatch(Action::OpenStatusEditor);
    assert!(matches!(
        app.dispatch(Action::SetCustomStatus {
            emoji: None,
            text: " ".into(),
            clear_after: ClearAfter::Today,
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetCustomStatus(None, chat::StatusFrom::Dialog)
        ))]
    ));
}

/// Status Cycler and the lyrics change the custom status while its dialog
/// is written in: only the dialog's own save answers it.
#[test]
#[cfg(feature = "discord")]
fn another_custom_status_change_leaves_the_dialog_open() {
    use backcord_discord::service::{Snapshot, Status};
    use chat::StatusFrom::{Dialog, Itself};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.dispatch(Action::OpenStatusEditor);
    assert!(matches!(
        app.dispatch(Action::CycleStatus("Next".into())).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetCustomStatus(Some(_), Itself)
        ))]
    ));
    app.apply(Event::CustomStatusSet(Itself, Ok(())));
    assert!(app.state.status_editor.is_some(), "still written in");
    app.apply(Event::CustomStatusSet(Itself, Err("busy".into())));
    let editor = app.state.status_editor.as_ref().expect("still open");
    assert_eq!(editor.error, None, "not its own failure");

    app.dispatch(Action::SetCustomStatus {
        emoji: None,
        text: "Hi".into(),
        clear_after: ClearAfter::Never,
    });
    // Nor does theirs answer the dialog's save, still on its way.
    app.apply(Event::CustomStatusSet(Itself, Err("busy".into())));
    app.apply(Event::CustomStatusSet(Itself, Ok(())));
    let editor = app.state.status_editor.as_ref().expect("still open");
    assert!(editor.saving && editor.error.is_none());
    assert_eq!(app.state.notice, None, "nobody waits for theirs");
    app.apply(Event::CustomStatusSet(Dialog, Ok(())));
    assert!(app.state.status_editor.is_none());
}

/// A Mode sets or clears the custom status with its dialog closed.
#[test]
#[cfg(feature = "discord")]
fn the_custom_status_is_set_and_cleared_with_no_dialog_open() {
    use backcord_discord::service::{Snapshot, Status};
    let set = |emoji: Option<&str>| Action::SetCustomStatus {
        emoji: emoji.map(Into::into),
        text: "Working".into(),
        clear_after: ClearAfter::Never,
    };
    let mut app = Application::default();
    assert!(app.dispatch(set(None)).is_empty(), "no account yet");
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    assert!(app.state.status_editor.is_none());
    assert!(matches!(
        app.dispatch(set(None)).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetCustomStatus(Some(status), chat::StatusFrom::Mode)
        ))] if status.text == "Working"
    ));
    assert!(matches!(
        app.dispatch(Action::ClearCustomStatus).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetCustomStatus(None, chat::StatusFrom::Mode)
        ))]
    ));
    // Refused, it says so: only the dot changed, with no reason why.
    app.apply(Event::CustomStatusSet(
        chat::StatusFrom::Mode,
        Err("Discord said no.".into()),
    ));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't change your status: Discord said no.")
    );
    // An emoji it can't use is said in the notice, with no dialog to.
    assert!(app.dispatch(set(Some(":pog:"))).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("A custom emoji in a status needs Discord Nitro.")
    );
}

#[test]
#[cfg(feature = "discord")]
fn discord_dialogs_stop_waiting_when_the_backend_cant_answer() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.dispatch(Action::OpenAddFriend);
    let effects = app.dispatch(Action::AddFriend("erin".into()));
    let [Effect::Backend(command)] = effects.as_slice() else {
        panic!("the request goes to Discord");
    };
    app.backend_failed(command);
    let dialog = app.state.add_friend.as_ref().expect("still open");
    assert!(!dialog.sending);
    assert!(matches!(&dialog.outcome, Some(Err(_))));

    // The backend stopping ends the status editor's and a profile's waits.
    app.dispatch(Action::OpenStatusEditor);
    app.dispatch(Action::SetCustomStatus {
        emoji: None,
        text: "Hi".into(),
        clear_after: ClearAfter::Never,
    });
    assert!(
        app.state
            .status_editor
            .as_ref()
            .is_some_and(|editor| editor.saving)
    );
    app.state.profile = Some(Arc::new(ProfileView {
        profile: Profile {
            id: "2".into(),
            ..Default::default()
        },
        large: false,
        loading: true,
        kept: false,
        note: None,
        ..Default::default()
    }));
    app.stopped();
    let editor = app.state.status_editor.as_ref().expect("still open");
    assert!(!editor.saving && editor.error.is_some());
    let profile = app.state.profile.as_ref().expect("still open");
    assert!(!profile.loading && profile.note.is_some());
}

#[test]
fn clears_a_status_today_at_midnight() {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let evening = Local.with_ymd_and_hms(2026, 10, 7, 21, 30, 0).unwrap();
    let at = ClearAfter::Today.at(evening).unwrap();
    let midnight = Local.timestamp_millis_opt(at as i64).unwrap();
    assert_eq!(
        (midnight.day(), midnight.hour(), midnight.minute()),
        (8, 0, 0)
    );
    assert_eq!(ClearAfter::Never.at(evening), None);
}

#[test]
#[cfg(feature = "discord")]
fn shares_the_game_as_the_account_settings_say() {
    use backcord_discord::{
        own_activity::Playing,
        service::{Snapshot, Status},
    };
    let mut app = Application::default();
    let snapshot = |show_game: bool, playing: Option<&str>| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        show_game,
        playing: playing.map(|name| {
            Arc::new(Playing {
                name: name.into(),
                started_ms: Some(5),
            })
        }),
        ..Default::default()
    };
    app.apply(discord_event(snapshot(true, Some("Game"))));
    assert!(app.state.discord_show_game);
    assert_eq!(
        app.state.discord_playing,
        Some(chat::Playing {
            name: "Game".into(),
            started_ms: Some(5)
        })
    );
    assert!(
        app.dispatch(Action::ShowGame(true)).is_empty(),
        "it's shared already"
    );
    assert!(matches!(
        app.dispatch(Action::ShowGame(false)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ShowGame(
            false
        )))]
    ));
    assert!(!app.state.discord_show_game, "the switch moves at once");
    let refused = || Event::ShowGameSet {
        shown: false,
        result: Err("Discord said no.".into()),
    };
    app.apply(refused());
    assert!(app.state.discord_show_game, "and back when Discord refuses");
    // Turned back on before the refusal came, it stays on.
    app.dispatch(Action::ShowGame(false));
    app.dispatch(Action::ShowGame(true));
    app.apply(refused());
    assert!(app.state.discord_show_game);
    assert!(app.state.notice.is_some());
    app.apply(discord_event(snapshot(false, None)));
    assert!(!app.state.discord_show_game);
    assert_eq!(app.state.discord_playing, None);
}

#[test]
#[cfg(feature = "discord")]
fn the_status_chosen_while_playing_and_the_one_from_before_after() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    let snapshot = |presence: &str, game_running: bool| {
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            presence: presence.into(),
            game_running,
            ..Default::default()
        })
    };
    let set = |effects: &[Effect]| -> Vec<String> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, None))) => {
                    Some(status.clone())
                }
                _ => None,
            })
            .collect()
    };
    // Off, a game changes nothing.
    assert!(set(&app.apply(snapshot("idle", true))).is_empty());
    app.apply(snapshot("idle", false));
    let dnd = Action::StatusWhilePlaying(Some("dnd".into()));
    assert!(set(&app.dispatch(dnd)).is_empty());
    assert_eq!(set(&app.apply(snapshot("idle", true))), ["dnd"]);
    assert!(set(&app.apply(snapshot("dnd", true))).is_empty());
    assert_eq!(set(&app.apply(snapshot("dnd", false))), ["idle"], "back");
    app.apply(snapshot("idle", false));
    // Changed by hand during the game: it stays.
    assert_eq!(set(&app.apply(snapshot("online", true))), ["dnd"]);
    assert!(set(&app.apply(snapshot("idle", true))).is_empty());
    assert!(set(&app.apply(snapshot("idle", false))).is_empty());
    // Invisible stays invisible, and the status chosen as it is.
    assert!(set(&app.apply(snapshot("invisible", true))).is_empty());
    assert!(set(&app.apply(snapshot("invisible", false))).is_empty());
    assert!(set(&app.apply(snapshot("dnd", true))).is_empty());
    assert!(set(&app.apply(snapshot("dnd", false))).is_empty());
    // Another status chosen, and turned on during a game: at once.
    app.dispatch(Action::StatusWhilePlaying(None));
    app.apply(snapshot("online", true));
    let idle = Action::StatusWhilePlaying(Some("idle".into()));
    assert_eq!(set(&app.dispatch(idle)), ["idle"]);
    assert_eq!(set(&app.apply(snapshot("idle", false))), ["online"]);
    // Turned off, or changed, during a game: the one it set still goes back.
    assert_eq!(set(&app.apply(snapshot("online", true))), ["idle"]);
    app.apply(snapshot("idle", true));
    app.dispatch(Action::StatusWhilePlaying(None));
    assert_eq!(set(&app.apply(snapshot("idle", false))), ["online"]);
    app.apply(snapshot("online", false));
    app.dispatch(Action::StatusWhilePlaying(Some("idle".into())));
    assert_eq!(set(&app.apply(snapshot("online", true))), ["idle"]);
    app.apply(snapshot("idle", true));
    app.dispatch(Action::StatusWhilePlaying(Some("dnd".into())));
    assert_eq!(set(&app.apply(snapshot("idle", false))), ["online"]);
}

/// BACKCORD closed, or the account left, during a game: the account stayed
/// on the status set for the game.
#[test]
#[cfg(feature = "discord")]
fn the_status_from_before_a_game_comes_back_at_the_next_start() {
    use backcord_discord::service::{Snapshot, Status};
    let snapshot = |user: &str, presence: &str, game_running: bool| {
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some(user.into()),
            presence: presence.into(),
            game_running,
            ..Default::default()
        })
    };
    let set = |effects: &[Effect], wanted: &str| {
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, _))) if status == wanted
        ))
    };
    let mut app = Application::default();
    app.dispatch(Action::StatusWhilePlaying(Some("dnd".into())));
    assert!(set(&app.apply(snapshot("1", "online", true)), "dnd"));
    app.apply(snapshot("1", "dnd", true));
    let kept = app.game_before().cloned();
    assert!(kept.is_some());
    // Another account isn't touched, and the first's is still kept.
    for playing in [true, false] {
        let mut next = Application::default();
        next.dispatch(Action::StatusWhilePlaying(Some("dnd".into())));
        next.dispatch(Action::GameBefore(kept.clone()));
        assert!(!set(&next.apply(snapshot("2", "dnd", false)), "online"));
        assert_eq!(next.game_before(), kept.as_ref());
        next.dispatch(Action::GameBefore(kept.clone()));
        let mut next = Application::default();
        next.dispatch(Action::GameBefore(kept.clone()));
        let first = next.apply(snapshot("1", "dnd", playing));
        assert_eq!(set(&first, "online"), !playing);
        if playing {
            assert!(set(&next.apply(snapshot("1", "dnd", false)), "online"));
        }
        assert_eq!(next.game_before(), None);
    }
    // Left for another account in the same run.
    app.reset();
    assert_eq!(app.game_before(), kept.as_ref());
}

#[test]
#[cfg(feature = "discord")]
fn a_timed_status_keeps_its_end_after_a_game() {
    use backcord_discord::service::{Snapshot, Status};
    let snapshot = |presence: &str, until: Option<u64>, game_running: bool| {
        discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            presence: presence.into(),
            status_until: until,
            game_running,
            ..Default::default()
        })
    };
    let set = |effects: Vec<Effect>| {
        effects.into_iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, until))) => {
                Some((status, until))
            }
            _ => None,
        })
    };
    let later = crate::clock::now_ms() + 3_600_000;
    // One still to last goes back with its end; one whose time ran out
    // during the game is Online, as when Discord's ends.
    for (until, after) in [
        (later, ("idle".to_owned(), Some(later))),
        (1, ("online".to_owned(), None)),
    ] {
        let mut app = Application::default();
        app.dispatch(Action::StatusWhilePlaying(Some("dnd".into())));
        app.apply(snapshot("idle", Some(until), false));
        assert_eq!(
            set(app.apply(snapshot("idle", Some(until), true))),
            Some(("dnd".to_owned(), None))
        );
        app.apply(snapshot("dnd", None, true));
        assert_eq!(set(app.apply(snapshot("dnd", None, false))), Some(after));
    }
}

#[test]
#[cfg(feature = "discord")]
fn sets_the_status_and_holds_notifications_while_busy() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    let snapshot = |presence: &str| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        presence: presence.into(),
        ..Default::default()
    };
    app.apply(discord_event(snapshot("online")));
    assert!(
        app.dispatch(Action::SetStatus("online".into())).is_empty(),
        "it's already online"
    );
    assert!(matches!(
        app.dispatch(Action::SetStatus("dnd".into())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, None)))] if status == "dnd"
    ));
    app.apply(Event::StatusSet(Ok(())));
    app.apply(discord_event(snapshot("dnd")));
    assert_eq!(app.state.discord_presence.as_deref(), Some("dnd"));
    let notify = |app: &mut Application| {
        app.apply(Event::Notify(chat::Notification {
            room: "dm".into(),
            author: "Sam".into(),
            body: "Around?".into(),
            avatar: None,
            mention: false,
            english_body: false,
            told: Default::default(),
        }))
    };
    assert!(
        notify(&mut app).is_empty(),
        "Do Not Disturb holds them back"
    );
    app.apply(discord_event(snapshot("idle")));
    assert_eq!(notify(&mut app).len(), 1);
    app.apply(Event::StatusSet(Err("Discord said no.".into())));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't change your status: Discord said no.")
    );
}

/// Bypass Do Not Disturb lets a notification through Do Not Disturb, and
/// Keyword Notify's go to the inbox's Keywords, those only for it without
/// notifying, each message once and the newest first; Clear empties them.
#[test]
#[cfg(feature = "discord")]
fn bypass_and_keywords_go_where_they_should() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        presence: "dnd".into(),
        ..Default::default()
    }));
    let notify = |app: &mut Application, told: chat::Told| {
        app.apply(Event::Notify(chat::Notification {
            room: "dm".into(),
            author: "Sam".into(),
            body: "Deploy now?".into(),
            avatar: None,
            mention: false,
            english_body: false,
            told,
        }))
    };
    assert!(notify(&mut app, chat::Told::default()).is_empty());
    let bypass = chat::Told {
        bypass: true,
        ..Default::default()
    };
    assert_eq!(notify(&mut app, bypass).len(), 1, "it bypasses");
    assert!(app.state.keyword_hits.is_empty());
    let keyword = |item: &str, quiet: bool| chat::Told {
        keyword: Some(item.into()),
        quiet,
        ..Default::default()
    };
    assert!(
        notify(&mut app, keyword("d:5", true)).is_empty(),
        "listed only"
    );
    assert!(notify(&mut app, keyword("d:5", true)).is_empty());
    assert!(
        notify(&mut app, keyword("d:6", false)).is_empty(),
        "still busy"
    );
    let hits: Vec<&str> = app
        .state
        .keyword_hits
        .iter()
        .map(|hit| hit.item.as_str())
        .collect();
    assert_eq!(hits, ["d:6", "d:5"]);
    assert_eq!(app.state.keyword_hits[0].body, "Deploy now?");
    app.dispatch(Action::ClearKeywordHits);
    assert!(app.state.keyword_hits.is_empty());
}

#[test]
fn going_idle_while_signed_out_tells_nobody() {
    let inactive = || Action::Inactive {
        since: Some(1),
        show_idle: true,
    };
    let mut app = Application::default();
    assert!(app.dispatch(inactive()).is_empty());
    let mut app = connected();
    assert!(matches!(
        app.dispatch(inactive()).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::Inactive { .. }
        ))]
    ));
}

#[test]
#[cfg(feature = "discord")]
fn a_server_dragged_on_the_rail_moves_by_discords_own_ids() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    let effects = app.dispatch(Action::MoveServer {
        moved: "discord:20".into(),
        before: Some("discord-folder:9".into()),
        into: None,
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::MoveServer { moved, before, into: None }))]
            if moved == "20" && before.as_deref() == Some("9")
    ));
}

#[test]
#[cfg(feature = "discord")]
fn a_folder_is_coloured_by_discords_own_id() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    let colour = |app: &mut Application, folder: &str| {
        app.dispatch(Action::SetServerFolder {
            folder: folder.into(),
            name: Some("Games".into()),
            color: Some(0x1abc9c),
        })
    };
    assert!(
        colour(&mut app, "discord-folder:9").is_empty(),
        "signed out"
    );
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    assert!(matches!(
        colour(&mut app, "discord-folder:9").as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetFolder { folder, name, color: Some(0x1abc9c) }))]
            if folder == "9" && name.as_deref() == Some("Games")
    ));
    assert!(
        colour(&mut app, "discord:20").is_empty(),
        "a server isn't a folder"
    );
}

#[test]
#[cfg(feature = "discord")]
fn a_status_for_a_while_says_when_it_ends() {
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    let snapshot = |presence: &str, until: Option<u64>| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        presence: presence.into(),
        status_until: until,
        ..Default::default()
    };
    app.apply(discord_event(snapshot("dnd", None)));
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap();
    let effects = app.dispatch(Action::SetStatusFor("dnd".into(), 60));
    let [Effect::Backend(Command::Discord(DiscordCommand::SetStatus(status, Some(until))))] =
        effects.as_slice()
    else {
        panic!("sets the status with its end");
    };
    assert_eq!(status, "dnd");
    assert!(
        (now + 3_590_000..now + 3_610_000).contains(until),
        "an hour on"
    );
    app.apply(discord_event(snapshot("dnd", Some(*until))));
    assert_eq!(app.state.discord_status_until, Some(*until));
    // Forever, while it's set for a while, takes the end away.
    assert!(matches!(
        app.dispatch(Action::SetStatus("dnd".into())).as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::SetStatus(_, None)
        ))]
    ));
}

#[test]
#[cfg(feature = "discord")]
fn a_privacy_change_shows_at_once_and_goes_back_if_refused() {
    use backcord_discord::privacy::Change;
    use backcord_discord::service::{Snapshot, Status};
    let mut app = Application::default();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    let server = crate::discord::server_id("42");
    assert!(matches!(
        app.dispatch(Action::Privacy(Change::DmsIn { server, allowed: false })).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Privacy(Change::DmsIn { server, allowed: false })))]
            if server == "42"
    ));
    assert!(!app.state.discord_privacy.dms_allowed_in("42"));
    app.apply(Event::PrivacySet(Err("Discord said no.".into())));
    assert!(app.state.discord_privacy.dms_allowed_in("42"));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Couldn't change your privacy settings: Discord said no.")
    );
}

/// Refused, the sound, stream and Clips settings used to stay as changed
/// here: each shows what Discord has.
#[test]
#[cfg(feature = "discord")]
fn a_refused_sound_stream_or_clips_setting_shows_as_discord_has_it() {
    use backcord_discord::service::{Snapshot, Status};
    for refused in [
        Event::SoundboardVolumeSet(Err("no".into())),
        Event::StreamPreviewsSet(Err("no".into())),
        Event::ClipsVoiceSet(Err("no".into())),
        Event::JoinSoundSet(Err("no".into())),
    ] {
        let mut app = Application::default();
        app.apply(discord_event(Snapshot {
            status: Status::Online,
            user_id: Some("1".into()),
            soundboard_volume: Some(40.0),
            stream_previews_hidden: true,
            clips_voice_allowed: false,
            ..Default::default()
        }));
        app.state.soundboard_volume = 90.0;
        app.state.stream_previews_hidden = false;
        app.state.clips_voice_allowed = true;
        app.state.join_sounds = vec![voice::JoinSound {
            server: None,
            sound: "1".into(),
            guild: None,
        }];
        app.apply(refused);
        assert!((app.state.soundboard_volume - 40.0).abs() < 0.01);
        assert!(app.state.stream_previews_hidden);
        assert!(!app.state.clips_voice_allowed);
        assert!(app.state.join_sounds.is_empty());
        assert!(app.state.notice.is_some(), "and says so");
    }
}

#[test]
#[cfg(feature = "discord")]
fn a_friend_request_that_comes_notifies_with_its_sender() {
    use backcord_discord::service::{FriendRequest, Snapshot, Status};
    let mut app = Application::default();
    let snapshot = |requests: Vec<FriendRequest>| Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        friend_requests: requests.into(),
        ..Default::default()
    };
    let request = |id: &str, spam: bool| FriendRequest {
        user_id: id.into(),
        name: format!("User {id}"),
        username: None,
        avatar: String::new(),
        incoming: true,
        spam,
        since: None,
    };
    let alerts = |effects: Vec<Effect>| -> Vec<chat::Alert> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Notify(alert) => Some(alert),
                _ => None,
            })
            .collect()
    };
    // Those READY lists don't.
    assert!(alerts(app.apply(discord_event(snapshot(vec![request("2", false)])))).is_empty());
    let shown = alerts(app.apply(discord_event(snapshot(vec![
        request("2", false),
        request("3", false),
        request("4", true),
    ]))));
    assert_eq!(shown.len(), 1, "the new one, not spam");
    assert_eq!(shown[0].friend.as_deref(), Some("3"));
    assert_eq!(shown[0].title, "User 3");
}

/// A sound of the call's soundboard can be made the entrance sound from
/// its menu.
#[test]
#[cfg(feature = "discord")]
fn a_calls_sound_becomes_the_entrance_sound() {
    use crate::voice::{SoundChoice, SoundGroup};
    use backcord_discord::service::{Snapshot, Status};
    let mut app = connected();
    app.state.busy = false;
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.state.discord_user = Some("1".into());
    app.state.voice.soundboard = Some(std::sync::Arc::from([SoundGroup {
        through_mic: Vec::new(),
        name: "Lounge".into(),
        server: Some("10".into()),
        sounds: vec![SoundChoice {
            id: "9".into(),
            name: "Airhorn".into(),
            emoji: String::new(),
            picture: None,
            favorite: false,
            guild: Some("10".into()),
            volume: 100,
            added_by: None,
        }],
    }]));
    assert!(matches!(
        app.dispatch(Action::SetJoinSound {
            server: None,
            sound: Some("9".into()),
        })
        .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::SetJoinSound {
            server: None,
            sound: Some((id, Some(guild))),
        }))] if id == "9" && guild == "10"
    ));
}

/// Join on a Rich Presence invite asks the backend; its card then says
/// Joined, or a notice says why it couldn't, in Discord's words.
#[test]
fn joining_a_game_invite_says_how_it_went() {
    use crate::chat::{GameInvite, GameJoin};
    let mut app = connected();
    let invite = Arc::new(GameInvite {
        request: false,
        user: "2".into(),
        channel: "3".into(),
        message: "4".into(),
        application: "9".into(),
        name: "Factorio".into(),
        own: false,
        listen: false,
    });
    assert!(matches!(
        app.dispatch(Action::JoinGame(invite.clone())).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::JoinGame(asked)))] if *asked == invite
    ));
    let mut went = |result| {
        app.apply(Event::GameJoined {
            invite: invite.clone(),
            result,
        });
        (app.state.notice.take(), app.state.joined_games.clone())
    };
    assert_eq!(
        went(Ok(GameJoin::NotRunning)),
        (Some("Factorio is not detected".into()), Vec::new())
    );
    assert_eq!(
        went(Ok(GameJoin::Ended)),
        (Some("Game has ended.".into()), Vec::new())
    );
    assert_eq!(went(Ok(GameJoin::Joined)), (None, vec!["4".to_owned()]));
}

/// Listen Along asks the backend; an invite's card then says Joined, and
/// each way it can fail says so in Discord's words.
#[test]
fn listening_along_says_how_it_went() {
    use crate::chat::ListenAlong;
    let mut app = connected();
    assert!(matches!(
        app.dispatch(Action::ListenAlong { user: "2".into(), message: Some("4".into()) })
            .as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::ListenAlong { user, message }))]
            if user == "2" && message.as_deref() == Some("4")
    ));
    let mut went = |result| {
        app.apply(Event::ListenedAlong {
            message: Some("4".into()),
            result,
        });
        (app.state.notice.take(), app.state.joined_games.clone())
    };
    let (notice, joined) = went(Ok(ListenAlong::Premium));
    assert!(
        notice
            .unwrap()
            .starts_with("Sorry pal, looks like you aren't a Spotify Premium")
    );
    assert!(joined.is_empty());
    assert_eq!(
        went(Ok(ListenAlong::Yourself)).0.as_deref(),
        Some("Listen along with someone else, not yourself.")
    );
    assert_eq!(
        went(Ok(ListenAlong::Already)).0.as_deref(),
        Some("You're already along for this ride.")
    );
    assert_eq!(went(Ok(ListenAlong::Playing)), (None, vec!["4".to_owned()]));
}

/// Switch Accounts, against the fake Discord, back and forth twice: the
/// account switched to shows its avatar (the account card's and the
/// popover's), the account left keeps its own in Switch Accounts' list, and
/// others' avatars show too. None goes with the switch: the pictures kept on
/// disk, every login's, stay, where a switch used to delete them all, with
/// the account the next start shows at once.
#[test]
#[cfg(feature = "discord")]
#[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
fn switching_accounts_back_and_forth_keeps_every_avatar() {
    use crate::{backend::Backend, chat::Start, runtime::BackgroundRuntime};
    use backcord_discord::cache::picture_is_kept;
    use std::time::{Duration, Instant};
    type Events = tokio::sync::mpsc::UnboundedReceiver<Event>;
    let runtime = Arc::new(BackgroundRuntime::new().unwrap());
    let root = tempfile::tempdir().unwrap();
    // As the window keeps them at its start.
    backcord_discord::cache::keep_in(root.path().join("discord-account.json"));
    // A second account kept to switch to; the fake answers its login as
    // Alice's.
    backcord_discord::token::keep_saved(
        &backcord_discord::token::Saved {
            id: "2".into(),
            name: "Alt".into(),
            avatar: None,
        },
        backcord_discord::client::TEST_TOKEN,
    )
    .unwrap();
    let (mut backend, mut events) =
        Backend::start(runtime.clone(), root.path().into(), Start::Restore);
    let mut app = Application::default();
    // What the window does with each effect: a start is a new backend, whose
    // events follow.
    let run = |app: &mut Application, backend: &mut Backend, events: &mut Events, effects| {
        for effect in effects {
            match effect {
                Effect::Backend(command) => {
                    if let Err(command) = backend.send(command) {
                        app.backend_failed(&command);
                    }
                }
                Effect::Start(start) => {
                    (*backend, *events) =
                        Backend::start(runtime.clone(), root.path().into(), start);
                }
                _ => {}
            }
        }
    };
    let until = |app: &mut Application,
                 backend: &mut Backend,
                 events: &mut Events,
                 what: &str,
                 done: &dyn Fn(&Application) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done(app) {
            let Ok(event) = events.try_recv() else {
                assert!(
                    Instant::now() < deadline,
                    "{what}: online {}, avatar {:?}, saved {:?}, pictures {:?}",
                    app.state.discord_online,
                    app.state.account_avatar,
                    app.state.saved_accounts,
                    app.state.pictures.keys().collect::<Vec<_>>()
                );
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            let effects = app.apply(event);
            run(app, backend, events, effects);
        }
    };
    // Bob's avatar, as the DM list's row asks for it.
    let bob = backcord_discord::ready::avatar("1400000000000000002", Some("bob1"));
    let shown = |app: &Application| {
        app.state.discord_online
            && app
                .state
                .account_avatar
                .as_ref()
                .is_some_and(|avatar| app.state.pictures.contains_key(avatar))
            && app.state.pictures.contains_key(&bob)
    };
    let effects = app.dispatch(Action::LoadPictures(vec![bob.clone()]));
    run(&mut app, &mut backend, &mut events, effects);
    until(
        &mut app,
        &mut backend,
        &mut events,
        "the first start",
        &|app| app.state.discord_online,
    );
    let effects = app.dispatch(Action::LoadPictures(vec![bob.clone()]));
    run(&mut app, &mut backend, &mut events, effects);
    until(
        &mut app,
        &mut backend,
        &mut events,
        "the first start's avatars",
        &shown,
    );
    let me = app.state.discord_user.clone().unwrap();
    let avatar = app.state.account_avatar.clone().unwrap();
    for round in 0..2 {
        // Switch Accounts' list, as the popover asks for it.
        let effects = app.dispatch(Action::LoadAccounts);
        run(&mut app, &mut backend, &mut events, effects);
        until(&mut app, &mut backend, &mut events, "the list", &|app| {
            app.state.saved_accounts.iter().any(|saved| saved.id == "2")
        });
        let effects = app.dispatch(Action::SwitchAccount(Some("2".into())));
        assert!(!effects.is_empty(), "round {round}: switching");
        run(&mut app, &mut backend, &mut events, effects);
        let reset = app.state.reset_version;
        until(
            &mut app,
            &mut backend,
            &mut events,
            &format!("round {round}: the switch"),
            &|app| app.state.reset_version != reset,
        );
        // Switched, before the account switched to asks for anything: its
        // avatar and Bob's are still on disk.
        assert!(
            picture_is_kept(&avatar) && picture_is_kept(&bob),
            "round {round}: the switch deleted the avatars kept"
        );
        until(
            &mut app,
            &mut backend,
            &mut events,
            &format!("round {round}: the account switched to"),
            &|app| app.state.discord_online,
        );
        let effects = app.dispatch(Action::LoadPictures(vec![bob.clone()]));
        run(&mut app, &mut backend, &mut events, effects);
        until(
            &mut app,
            &mut backend,
            &mut events,
            &format!("round {round}: the avatars after the switch"),
            &shown,
        );
        // The account left is kept with its avatar, which shows in the list.
        let effects = app.dispatch(Action::LoadAccounts);
        run(&mut app, &mut backend, &mut events, effects);
        until(
            &mut app,
            &mut backend,
            &mut events,
            &format!("round {round}: the account left in the list"),
            &|app| {
                app.state.saved_accounts.iter().any(|saved| {
                    saved.id == me
                        && saved
                            .avatar
                            .as_ref()
                            .is_some_and(|avatar| app.state.pictures.contains_key(avatar))
                })
            },
        );
    }
}
