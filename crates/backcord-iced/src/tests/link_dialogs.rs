//! The dialogs a clicked event, gift or authorization link opens: what
//! each says is the core's prompt, and its buttons go to the core.

use backcord_core::{
    application::{EventDialog, GiftDialog, OAuthDialog},
    chat::{EventPreview, GiftPreview, OAuthGuild, OAuthPreview},
};
use backcord_iced_kit::i18n;
use iced::{Point, keyboard::key};

use super::{change, interact, present, server::discord_server, shows};
use crate::app::{App, Message};

fn press(app: &mut App, named: key::Named) {
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(named),
        Default::default(),
    ));
}

/// A program's question about game invites: Enter, which may be typed as it
/// comes, isn't its yes; Allow is kept for the next start.
#[test]
fn a_programs_game_invites_are_let_by_allow_alone() {
    use backcord_core::application::{Asked, MessageAsk};
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let ask = |app: &mut App| {
        change(app, |state| {
            state.asked = Some(Asked {
                item: String::new(),
                ask: MessageAsk::GameInvites {
                    id: 1,
                    application: "test-dialog-invites".into(),
                    name: "Factorio".into(),
                },
            });
        });
    };
    ask(&mut app);
    assert!(shows(&app, "Let it send game invites?") && shows(&app, "Factorio"));
    press(&mut app, key::Named::Enter);
    assert!(app.client.state().asked.is_some(), "Enter leaves it");
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().asked.is_none());
    assert!(app.layout.prefs.rpc_inviters.is_empty());
    ask(&mut app);
    interact(&mut app, |ui| {
        ui.click("Allow").expect("Allow");
    });
    assert!(app.client.state().asked.is_none());
    assert_eq!(
        app.layout
            .prefs
            .rpc_inviters
            .get("test-dialog-invites")
            .map(String::as_str),
        Some("Factorio")
    );
}

/// An Activity asks before it's authorized, saying for what: Enter isn't its
/// yes, Allow is kept for the account and those scopes, and nothing is asked
/// or let under App Lock.
#[test]
fn an_activity_uses_the_account_by_allow_alone() {
    use backcord_core::{activity_host::Asking, application::ActivityConsent};
    let (mut app, _folder) = discord_server(0, |_, _| {});
    change(&mut app, |state| state.discord_online = true);
    let ask = |app: &mut App, account: &str, scopes: &[&str]| {
        let consent = ActivityConsent {
            id: u64::MAX,
            account: account.into(),
            application: "77".into(),
            name: "Putt Party".into(),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        };
        let _ = app.update(Message::Call(crate::call::Event::Activities(
            crate::call::activities::Event::Asks(Asking::Question(consent)),
        )));
        app.client.state().asked.is_some()
    };
    assert!(ask(&mut app, "1", &["identify", "guilds"]));
    for words in [
        "Let this Activity use your account?",
        "Putt Party",
        "• Know what servers you're in",
        "Don't Allow",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    press(&mut app, key::Named::Enter);
    assert!(app.client.state().asked.is_some(), "Enter leaves it");
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().asked.is_none());
    assert!(app.layout.prefs.activity_grants.is_empty());
    assert!(ask(&mut app, "1", &["identify", "guilds"]));
    interact(&mut app, |ui| {
        ui.click("Allow").expect("Allow");
    });
    assert!(app.client.state().asked.is_none());
    assert_eq!(
        app.layout.prefs.activity_grants["1/77"].scopes,
        ["identify", "guilds"]
    );
    assert!(!ask(&mut app, "1", &["identify"]), "allowed before");
    assert!(ask(&mut app, "1", &["identify", "rpc.voice.read"]), "more");
    press(&mut app, key::Named::Escape);
    assert!(ask(&mut app, "2", &["identify"]), "another account");
    // Locked, the question goes, and no other comes.
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = app.update(Message::AppLock(crate::app_lock::Event::LockNow));
    assert!(app.client.state().asked.is_none());
    assert!(!ask(&mut app, "2", &["identify"]));
}

#[test]
fn authorizing_an_app_says_what_it_asks_for_and_where_it_goes() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    // A plain bot link is the dialog's, not the browser's.
    let _ = crate::links::follow_link(
        &mut app,
        "https://discord.com/oauth2/authorize?client_id=157730590492196864&scope=bot",
        Point::new(400.0, 300.0),
    );
    assert!(app.client.state().oauth.is_some());
    assert!(shows(&app, "Looking up the application..."));
    let guild = |id: &str, name: &str, can_add| OAuthGuild {
        id: id.into(),
        name: name.into(),
        icon: None,
        can_add,
    };
    let preview = OAuthPreview {
        query: "q".into(),
        name: "Alien App".into(),
        about: None,
        icon: None,
        bot: Some("Alien App".into()),
        wants: vec![
            "Add a bot to a server",
            "Interface with your Discord client",
        ],
        // Administrator, View Channels, and bit 60, which no switch shows.
        permissions: Some((1 << 3) | (1 << 10) | (1 << 60)),
        controls_client: true,
        authorized: false,
        redirect: None,
        guild_install: true,
        guild_locked: true,
        wanted_guild: Some("20".into()),
        guilds: vec![guild("10", "Server", true), guild("20", "Builders", true)],
    };
    change(&mut app, |state| {
        state.oauth = Some(OAuthDialog {
            query: Some("q".into()),
            preview: Some(preview.clone()),
            guild: Some("20".into()),
            ..Default::default()
        });
    });
    let prompt = app.client.state().oauth_prompt().expect("open");
    assert!(prompt.warning[0].contains("control your Discord client"));
    assert!(prompt.warning[1].contains("Administrator"));
    let asked = &prompt.permissions;
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(asked[2], "1 more permission");
    let wants = format!(
        "- Add a bot to a server\n- Interface with your Discord client\n\
         - Bot permissions: {}, {} and {}",
        asked[0], asked[1], asked[2]
    );
    assert!(present(&app, &wants), "{wants}");
    {
        // Each line and each permission has its own Italian.
        let _italian = i18n::italian_here();
        let wants = format!(
            "- Aggiungere un bot a un server\n- Interagire con il tuo client Discord\n\
             - Permessi del bot: {}, {} e 1 altro permesso",
            i18n::t(&asked[0]),
            i18n::t(&asked[1])
        );
        assert!(wants.contains("Amministratore"), "{wants}");
        assert!(present(&app, &wants), "{wants}");
        let warning = prompt.warning.iter().map(|line| i18n::tr(line));
        let warning = warning.collect::<Vec<_>>().join("\n");
        assert_ne!(warning, prompt.warning.join("\n"));
        assert!(present(&app, &warning), "{warning}");
        assert!(present(&app, "Autorizza Alien App"));
    }
    for words in [
        "Authorize Alien App",
        "ADD TO SERVER",
        // The one server the link names shows, and no picker.
        "Builders",
        "Authorize",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(shows(&app, &prompt.warning.join("\n")));
    assert!(!prompt.guild_picker);
    // In a short window it stays inside it, its foot a scroll away.
    let frame = app.shell.frame;
    app.shell.frame = iced::Size::new(800.0, 200.0);
    app.window = app.shell.frame;
    interact(&mut app, |ui| {
        let head = ui.find("Authorize Alien App").expect("the head");
        let head = head.visible_bounds().expect("in view");
        assert!(head.y >= 0.0, "{head:?}");
        ui.point_at(head.center());
        ui.simulate(crate::widgets::swipe(-2000.0));
        let foot = ui.find("Authorize").expect("the foot");
        let foot = foot.visible_bounds().expect("scrolled into view");
        assert!(foot.y + foot.height <= 200.0, "{foot:?}");
    });
    app.shell.frame = frame;
    app.window = frame;
    // One that may go to any of them offers them.
    change(&mut app, |state| {
        let dialog = state.oauth.as_mut().expect("open");
        dialog.preview.as_mut().expect("found").guild_locked = false;
        dialog.guild = Some("10".into());
    });
    assert!(shows(&app, "Server"));
    // A click on the dim closes the open list, and only the list.
    let _ = app.update(Message::LinkDialog(crate::link_dialogs::Event::GuildMenu));
    assert!(app.link_dialogs.guild_menu);
    interact(&mut app, |ui| {
        ui.point_at(Point::new(10.0, 10.0));
        ui.simulate(iced_test::simulator::click());
    });
    assert!(!app.link_dialogs.guild_menu, "the list closed");
    assert!(app.client.state().oauth.is_some(), "the dialog stays");
    let _ = app.update(Message::LinkDialog(crate::link_dialogs::Event::Guild(1)));
    assert_eq!(
        app.client
            .state()
            .oauth
            .as_ref()
            .and_then(|dialog| dialog.guild.clone()),
        Some("20".into()),
        "the second server is chosen"
    );
    // An address that isn't a web page waits to be copied.
    change(&mut app, |state| {
        state.oauth = Some(OAuthDialog {
            query: Some("q".into()),
            done: true,
            next: Some("myapp://cb?code=x".into()),
            ..Default::default()
        });
    });
    assert!(shows(&app, "myapp://cb?code=x") && shows(&app, "Copy"));
    assert!(!shows(&app, "Cancel"), "Close alone, once authorized");
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().oauth.is_none());
}

#[test]
fn a_gift_shows_what_it_grants_and_redeems_on_the_click() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    let _ = crate::links::follow_link(
        &mut app,
        "https://discord.gift/2CG6SV9QtRxerJTgCYNDnU7M",
        Point::new(400.0, 300.0),
    );
    assert!(
        app.client.state().gift.is_some(),
        "the dialog, not the browser"
    );
    assert!(shows(&app, "You've been sent a gift"));
    change(&mut app, |state| {
        state.gift = Some(GiftDialog {
            code: "2CG6SV9QtRxerJTgCYNDnU7M".into(),
            preview: Some(GiftPreview {
                name: "Nitro".into(),
                plan: Some("Nitro Monthly".into()),
                gifter: Some("Gift Giver".into()),
                redeemed: false,
                spent: false,
                in_discord: false,
            }),
            ..Default::default()
        });
    });
    for words in ["Nitro", "Nitro Monthly · from Gift Giver", "Redeem Gift"] {
        assert!(shows(&app, words), "{words}");
    }
    {
        let _italian = i18n::italian_here();
        assert!(shows(&app, "Nitro Monthly · da Gift Giver"));
    }
    interact(&mut app, |ui| {
        ui.click("Redeem Gift").expect("Redeem Gift");
    });
    assert!(!app.client.state().redeeming_gifts.is_empty(), "redeeming");
    assert!(shows(&app, "Redeeming..."));
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().gift.is_none());
}

#[test]
fn an_event_shows_when_and_where_and_marks_interest() {
    let (mut app, _folder) = discord_server(0, |_, _| {});
    change(&mut app, |state| {
        state.scheduled_event = Some(EventDialog {
            event: Some("5".into()),
            preview: Some(EventPreview {
                event: "5".into(),
                guild: "10".into(),
                name: "Game night".into(),
                description: Some("Bring snacks and drinks.".into()),
                starts_at: 0,
                ends_at: None,
                room: None,
                location: Some("The lounge".into()),
                creator: Some("Riley".into()),
                interested_count: Some(3),
                active: false,
                over: false,
                interested: false,
            }),
            ..Default::default()
        });
    });
    for words in [
        "Event",
        "Game night",
        "The lounge · by Riley · 3 interested",
        "Bring snacks and drinks.",
        "Interested",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    {
        // The maker's own words stay as they wrote them.
        let _italian = i18n::italian_here();
        for words in [
            "The lounge · di Riley · 3 interessati",
            "Bring snacks and drinks.",
        ] {
            assert!(shows(&app, words), "{words}");
        }
    }
    interact(&mut app, |ui| {
        ui.click("Interested").expect("Interested");
    });
    let dialog = app.client.state().scheduled_event.clone().expect("open");
    assert!(dialog.marking || dialog.error.is_some(), "{dialog:?}");
    press(&mut app, key::Named::Escape);
    assert!(app.client.state().scheduled_event.is_none());
}
