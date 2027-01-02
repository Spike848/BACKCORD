//! The account in Settings: Account Info, Password & Security's devices and
//! its password dialog, Account Status, Activities & Authorizations, what was
//! bought, privacy and the notifications kept on Discord.

use iced::keyboard::{Key, key};

use super::{
    change, interact, present, preview,
    settings::{open, stored},
    shows, start,
};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
};

/// Notifications offer which reactions to the account's messages notify
/// it, Discord's own setting, once Discord is linked.
#[test]
fn reaction_notifications_show_for_the_discord_account() {
    let (mut app, _folder) = preview();
    app.client.app.state.discord_linked = false;
    app.client.app.state.servers.clear();
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "Show desktop notifications"));
    assert!(!shows(&app, "Someone reacts to my messages"));
    let _ = app.update(Message::Settings(Event::Close));
    app.client.app.state.discord_linked = true;
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "Someone reacts to my messages"));
    assert!(shows(&app, "Only Direct Messages"));
}

/// New Server Settings, once Discord is linked: each switch chosen is kept
/// across a restart, and Mobile Push Notifications shows on until turned off.
#[test]
fn new_server_settings_are_chosen_and_kept() {
    let (mut app, folder) = preview();
    app.client.app.state.discord_linked = true;
    open(&mut app, Section::Notifications);
    assert!(shows(&app, "NEW SERVERS"));
    assert_eq!(app.layout.prefs.new_servers, Default::default());
    interact(&mut app, |ui| {
        ui.click("Suppress @everyone and @here")
            .expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Mobile Push Notifications").expect("the switch");
    });
    let chosen = app.layout.prefs.new_servers;
    assert!(chosen.suppress_everyone && chosen.no_mobile_push);
    assert!(!chosen.mute && !chosen.suppress_roles && !chosen.mute_events);
    assert_eq!(stored(&folder)["new_servers"]["suppress_everyone"], true);
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.new_servers, chosen);
}

/// Devices, in the preview: listed as the page shows, this one apart, and
/// every other one signed out once it's confirmed.
#[test]
fn devices_show_this_one_apart_and_sign_out_once_confirmed() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Devices);
    assert!(shows(&app, "CURRENT DEVICE"));
    assert!(shows(&app, "LINUX · BACKCORD"));
    assert!(shows(&app, "ANDROID · DISCORD ANDROID"));
    interact(&mut app, |ui| {
        ui.click("Log out all known devices").expect("the button");
    });
    assert!(shows(&app, "Log out of all known devices?"));
    assert!(present(&app, "ANDROID · DISCORD ANDROID"), "nothing yet");
    interact(&mut app, |ui| {
        ui.click("Log Out").expect("the confirmation");
    });
    assert!(!present(&app, "Log out of all known devices?"));
    assert!(!present(&app, "ANDROID · DISCORD ANDROID"));
    assert!(!present(&app, "OTHER DEVICES"));
    assert!(shows(&app, "LINUX · BACKCORD"), "this one stays");
}

/// A list of devices that couldn't be read says why with Try again, not
/// that it's still loading.
#[test]
fn devices_that_couldnt_be_read_arent_loading() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Devices);
    change(&mut app, |state| {
        state.security.devices.list = None;
        state.security.devices.error = Some("No network".into());
    });
    assert!(shows(&app, "Try again"));
    assert!(!present(&app, "Loading..."));
}

/// Data & Privacy's consents that couldn't be read are asked for again
/// from there.
#[test]
fn consents_that_couldnt_be_read_have_a_retry() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::DataPrivacy);
    assert!(!present(&app, "Retry"));
    change(&mut app, |state| {
        state.data_privacy.consents.error = Some("No network".into());
    });
    assert!(shows(&app, "Retry"));
}

/// Password & Security's password dialog: it opens from Change Password,
/// says what doesn't fit as it's typed, and Escape closes it, forgetting
/// what was typed.
#[test]
fn the_password_dialog_checks_what_is_typed_and_escape_forgets_it() {
    use crate::settings::SecurityEvent;
    use backcord_core::application::AccountField;
    let (mut app, _folder) = preview();
    open(&mut app, Section::PasswordSecurity);
    assert!(shows(&app, "MULTI-FACTOR AUTHENTICATION"));
    assert!(shows(&app, "Enable Authenticator App"));
    interact(&mut app, |ui| {
        ui.click("Change Password").expect("the button");
    });
    assert!(shows(&app, "Update your password"));
    let write = |app: &mut App, field, words: &str| {
        let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Write(
            field,
            words.into(),
        ))));
    };
    write(&mut app, AccountField::Password, "old password");
    write(&mut app, AccountField::NewPassword, "short");
    assert!(shows(&app, "Must be between 8 and 72 in length."));
    write(&mut app, AccountField::NewPassword, "long enough");
    write(&mut app, AccountField::Confirm, "long enougH");
    assert!(shows(&app, "Passwords do not match!"));
    // While Discord answers, Escape leaves the dialog and Settings open.
    let busy = |app: &mut App, busy| {
        let editor = app.client.app.state.security.editor.as_mut();
        editor.expect("the dialog").busy = busy;
    };
    busy(&mut app, true);
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(app.client.app.state.security.editor.is_some());
    assert!(app.win.settings.is_open(), "still open");
    busy(&mut app, false);
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Update your password"));
    assert!(app.win.settings.is_open(), "Escape closed the dialog first");
    assert!(app.client.app.state.security.editor.is_none(), "forgotten");
}

/// Family Center with a teen linked and a request sent: a list opens
/// further, and unlinking is asked about, Escape answering no; leaving the
/// page drops what it showed.
#[test]
fn family_center_shows_links_and_the_week_and_asks_before_unlinking() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::FamilyCenter);
    assert!(present(&app, "Robin") && present(&app, "Connected"));
    assert!(present(&app, "Sam") && present(&app, "Cancel request"));
    assert!(present(&app, "People messaged"));
    assert!(!present(&app, "Heidi"), "past the first five");
    assert!(!present(&app, "Show code"), "a parent's account has none");
    let family = |event| Message::Settings(Event::Family(event));
    let _ = app.update(family(crate::settings::FamilyEvent::More(
        backcord_core::chat::FamilyKind::PeopleMessaged,
    )));
    assert!(present(&app, "Heidi"));
    interact(&mut app, |ui| {
        ui.click("Unlink").expect("Robin's");
    });
    assert!(shows(&app, "Unlink Robin"));
    let settings = |input| family(crate::settings::FamilyEvent::Core(input));
    let _ = app.update(settings(backcord_core::application::FamilyInput::Confirm));
    assert!(shows(&app, "The preview can't change a Discord account."));
    let _ = app.update(settings(backcord_core::application::FamilyInput::Ask(None)));
    assert!(!present(&app, "Unlink Robin"));
    open(&mut app, Section::Nitro);
    assert!(app.client.state().family.overview.value.is_none());
}

/// Account Info masks the email until it's revealed, shows the age group
/// Discord assigned, and asks for the password before deleting the account.
#[test]
fn account_info_masks_the_email_and_asks_before_deleting() {
    use crate::settings::SecurityEvent;
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    assert!(shows(&app, "*******@example.org"));
    assert!(shows(&app, "Assigned by Discord."));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Reveal {
        email: true,
    })));
    assert!(shows(&app, "preview@example.org"));
    interact(&mut app, |ui| {
        ui.click("Delete Account").expect("the button");
    });
    assert!(shows(&app, "Delete account"));
    assert!(shows(&app, "Current Password"));
}

/// Signing out asks what goes with the account, and Escape closes the
/// question alone. The preview, which keeps nothing, isn't offered to keep it.
#[test]
fn signing_out_asks_and_escape_stays() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    app.win.settings.get_mut().expect("open").signing_out = true;
    assert!(shows(&app, "Sign out?"));
    assert!(shows(&app, "Sign out and delete"));
    assert!(!present(&app, "Sign out and keep"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Sign out?"));
    assert!(app.win.settings.is_open());
}

/// Its three buttons, for an account that can be kept, are on one row.
#[test]
fn signing_outs_three_buttons_are_on_one_row() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    app.client.app.state.preview = false;
    app.client.app.state.account = Some("1".into());
    app.client.app.state.discord_user = Some("1".into());
    app.client.app.state.account_name = Some("alice".into());
    app.win.settings.get_mut().expect("open").signing_out = true;
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let [cancel, delete, keep] = ["Cancel", "Sign out and delete", "Sign out and keep"]
        .map(|words| super::last(&mut ui, words));
    assert!((delete.y - keep.y).abs() < 1.0, "{delete:?} {keep:?}");
    assert!((cancel.y - keep.y).abs() < 1.0, "{cancel:?} {keep:?}");
}

/// Account Status shows the standing and the violations, active apart from
/// expired, and a review asked for one says the preview can't send it.
#[test]
fn account_status_lists_violations_and_asks_for_a_review() {
    use crate::settings::SecurityEvent;
    let (mut app, _folder) = preview();
    open(&mut app, Section::AccountStatus);
    assert!(shows(&app, "Your account is limited"));
    assert!(shows(&app, "ACTIVE VIOLATIONS — 1"));
    assert!(shows(&app, "EXPIRED VIOLATIONS — 1"));
    assert!(shows(&app, "You broke Discord's rules for Spam"));
    interact(&mut app, |ui| {
        ui.click("Let us know").expect("the review's button");
    });
    assert!(shows(&app, "Request a review"));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Signal(0))));
    let _ = app.update(Message::Settings(Event::Security(SecurityEvent::Submit)));
    assert!(shows(&app, "The preview can't change a Discord account."));
}

/// Connections and Authorized Apps: a search finds both by the name
/// Activities & Authorizations; Connections lists the preview's accounts with their
/// choices, a revoked one offering Reconnect, and asks before unlinking;
/// Authorized Apps shows what an app may do and asks before deauthorizing.
#[test]
fn activities_and_authorizations_list_connections_and_apps() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Search("authoriz".into())));
    assert!(shows(&app, "Connections"));
    assert!(!present(&app, "Themes"));
    let _ = app.update(Message::Settings(Event::Search(String::new())));
    open(&mut app, Section::Connections);
    assert!(shows(&app, "alice"));
    assert!(shows(&app, "Display Steam as your status"));
    assert!(shows(&app, "Display details on profile"));
    assert!(shows(&app, "This account has been revoked."));
    assert!(shows(&app, "Reconnect"));
    assert!(shows(&app, "ADD NEW CONNECTION"));
    assert!(shows(&app, "2 connections"));
    // A server its connection opens, not joined yet.
    assert!(shows(&app, "Steam Players"));
    assert!(shows(&app, "Join"));
    interact(&mut app, |ui| {
        ui.click("Display on profile")
            .expect("Steam's first choice");
    });
    let steam = |app: &App| {
        app.client
            .app
            .state
            .linked
            .connections
            .value
            .clone()
            .unwrap()[0]
            .clone()
    };
    assert!(!steam(&app).visible, "off at once");
    let _ = app.update(Message::Settings(Event::Linked(
        backcord_core::application::LinkedInput::Ask(Some(
            backcord_core::application::Unlink::Connection {
                kind: "steam".into(),
                id: steam(&app).id,
                name: "alice".into(),
            },
        )),
    )));
    assert!(shows(&app, "Unlink alice"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!present(&app, "Unlink alice"), "Escape closed the question");
    assert!(app.win.settings.is_open());
    // The apps are on the same page, under them.
    assert!(shows(&app, "AUTHORIZED APPS"));
    assert!(shows(&app, "Statbot"));
    assert!(shows(&app, "Access your username, avatar, and banner"));
    assert!(shows(&app, "Know what servers you're in"));
    interact(&mut app, |ui| {
        ui.click("Deauthorize").expect("the app's button");
    });
    assert!(shows(&app, "Deauthorize Application"));
    assert!(shows(
        &app,
        "This action will remove the link between your Discord account and Statbot"
    ));
}

/// Connections' View more lists every service by name; Bluesky asks for a
/// handle, and a domain shows what to put on it, each in a dialog Escape
/// closes.
#[test]
fn a_connection_is_added_through_its_dialog() {
    use backcord_core::application::{Adding, LinkedInput};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Connections);
    let linked = |app: &mut App, input| {
        let _ = app.update(Message::Settings(Event::Linked(input)));
    };
    linked(&mut app, LinkedInput::Add(Some(Adding::Services)));
    assert!(shows(&app, "Add New Connection"));
    assert!(shows(&app, "League of Legends"));
    interact(&mut app, |ui| {
        ui.click("Bluesky").expect("the service's button");
    });
    assert!(shows(&app, "Connect your Bluesky Account"));
    assert!(!present(&app, "League of Legends"), "one dialog at a time");
    linked(&mut app, LinkedInput::Type("alice.bsky.social".into()));
    interact(&mut app, |ui| {
        ui.click("Next").expect("the dialog's button");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    let escape = |app: &mut App| {
        let _ = app.update(Message::Key(
            Key::Named(key::Named::Escape),
            Default::default(),
        ));
    };
    escape(&mut app);
    assert!(!present(&app, "Connect your Bluesky Account"));
    assert!(app.win.settings.is_open());
    linked(
        &mut app,
        LinkedInput::Add(Some(Adding::Domain {
            typed: "example.org".into(),
            proof: Some("dh=1".into()),
            by_file: false,
        })),
    );
    for words in ["Connect your Domain", "_discord.example.org", "TXT", "dh=1"] {
        assert!(shows(&app, words), "{words}");
    }
    interact(&mut app, |ui| {
        ui.click("Verify using HTTPS").expect("the other way");
    });
    assert!(shows(&app, "https://example.org/.well-known/discord"));
    assert!(!present(&app, "TXT"));
    escape(&mut app);
    assert!(!present(&app, "Connect your Domain"));
}

/// Billing Settings: Server Boost lists the preview's boosts, one unused
/// with Select a Server, which asks for a server and then before boosting
/// it, one on cooldown with its words, one pending cancellation with
/// Uncancel, which asks first; Gift Inventory lists the gifts with their
/// hidden link, Copy and Generate Link, and opens a code typed by hand as
/// a gift link's dialog, or says it isn't one.
#[test]
fn server_boost_and_gift_inventory_show_what_was_bought() {
    use backcord_core::application::{BoostQuestion, InventoryInput};
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    assert!(super::present(&app, "Billing Settings"));
    open(&mut app, Section::ServerBoost);
    assert!(shows(&app, "YOUR PLAN"));
    assert!(shows(&app, "No Nitro"), "the preview's account has none");
    assert!(shows(&app, "Active Boosts"));
    assert!(shows(&app, "You have 1 unused Boost"));
    assert!(shows(&app, "Looks like this Boost could use a new home!"));
    assert!(shows(&app, "Cooldown! Boost cannot be moved for 4 days."));
    // Each says until when it lasts, and from when it can move.
    let day = |days: u64| {
        let at = backcord_core::clock::now_ms() + days * 86_400_000;
        backcord_core::clock::profile_day(at / 1000)
    };
    for words in [
        format!("Renews on {} (in 12 days)", day(12)),
        format!("Ends on {} (in 12 days)", day(12)),
        format!(
            "Paid until {} (26 days left). No payment method renews it.",
            day(26)
        ),
        format!("Free to move from {} (in 4 days)", day(4)),
        "Free to move now".to_owned(),
    ] {
        assert!(shows(&app, words.as_str()), "{words}");
    }
    assert!(present(&app, "Transfer Boost"));
    interact(&mut app, |ui| {
        ui.click("Select a Server")
            .expect("the unused boost's button");
    });
    assert!(shows(&app, "Search servers"));
    let server = app.client.state().servers[0].clone();
    assert!(shows(&app, server.name.as_str()));
    let _ = app.update(Message::Settings(Event::Inventory(InventoryInput::Ask(
        Some(BoostQuestion::Move {
            slot: "3".into(),
            server: server.id.clone(),
        }),
    ))));
    assert!(shows(&app, "Ready to Boost this server?"));
    assert!(shows(
        &app,
        "Boosting this server will prevent transferring this Boost to another server for 7 days."
    ));
    interact(&mut app, |ui| {
        ui.click("Boost").expect("the dialog's button");
    });
    assert!(shows(&app, "The preview can't change a Discord account."));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(
        !present(&app, "Ready to Boost this server?"),
        "Escape closed it"
    );
    interact(&mut app, |ui| {
        ui.click("Uncancel Boost Subscription")
            .expect("the canceled boost's button");
    });
    assert!(shows(&app, "Would you like to uncancel this Server Boost?"));
    assert!(shows(&app, "Yes, Uncancel Now"));
    let _ = app.update(Message::Settings(Event::Inventory(InventoryInput::Ask(
        None,
    ))));

    open(&mut app, Section::GiftInventory);
    assert!(shows(&app, "Nitro (1 month)"));
    assert!(shows(&app, "2 copies"));
    assert!(shows(&app, "Gift code hidden. Use copy button."));
    assert!(shows(&app, "You have more gifts! Make another link?"));
    assert!(shows(&app, "Generate Link"));
    let _ = app.update(Message::Settings(Event::RedeemTyped("not a code".into())));
    let _ = app.update(Message::Settings(Event::Redeem));
    assert!(shows(&app, "Invalid code entered"));
    let _ = app.update(Message::Settings(Event::RedeemTyped(
        "https://discord.gift/2CG6SV9QtRxerJTgCYNDnU7M".into(),
    )));
    let _ = app.update(Message::Settings(Event::Redeem));
    let gift = app.client.state().gift.clone().expect("the gift's dialog");
    assert_eq!(gift.code, "2CG6SV9QtRxerJTgCYNDnU7M");
    assert_eq!(gift.room, None, "a typed code names no room");
}

/// Media Discord marked goes by the account's content filters: blurred
/// until clicked, blocked whatever is clicked, one's own never.
#[test]
fn sensitive_media_is_covered_as_the_accounts_filters_say() {
    use crate::media::Cover;
    use backcord_core::chat::{
        Attachment, ChatMessage, Sensitive,
        privacy::{MediaFrom, Privacy, Redaction},
    };
    let (mut app, _folder) = preview();
    let mut message = ChatMessage {
        item: "s".into(),
        sender: "discord:7".into(),
        attachments: vec![Attachment {
            name: "a.png".into(),
            image: true,
            sensitive: Sensitive {
                sexual: true,
                ..Default::default()
            },
            ..Default::default()
        }],
        ..Default::default()
    };
    let choose = |app: &mut App, redaction| {
        let mut privacy = Privacy::default();
        for from in [
            MediaFrom::FriendDms,
            MediaFrom::OtherDms,
            MediaFrom::Servers,
        ] {
            privacy.media[from as usize] = redaction;
        }
        change(app, |state| {
            state.discord_privacy = std::sync::Arc::new(privacy);
        });
    };
    let cover = |app: &App, message: &ChatMessage| {
        crate::message::attachments::cover(app.ctx(), message, 0)
    };
    choose(&mut app, Redaction::Show);
    assert_eq!(cover(&app, &message), None);
    choose(&mut app, Redaction::Blur);
    assert_eq!(cover(&app, &message), Some(Cover::Sensitive));
    let _ = crate::timeline::reveal(&mut app, "s", 0);
    assert_eq!(cover(&app, &message), None, "clicked");
    choose(&mut app, Redaction::Block);
    assert_eq!(cover(&app, &message), Some(Cover::Blocked));
    // In a list or a link's card there's no click: covered it stays, by
    // the filters of the room it's from.
    let in_list = |app: &App, message: &ChatMessage, room: Option<&str>| {
        crate::message::attachments::cover_in_list(
            app.ctx(),
            room,
            message,
            &message.attachments[0],
        )
    };
    choose(&mut app, Redaction::Blur);
    assert!(in_list(&app, &message, Some("discord:10:11")).is_some());
    let mut privacy = Privacy::default();
    privacy.media[MediaFrom::Servers as usize] = Redaction::Show;
    privacy.media[MediaFrom::OtherDms as usize] = Redaction::Block;
    change(&mut app, |state| {
        state.discord_privacy = std::sync::Arc::new(privacy);
    });
    assert!(in_list(&app, &message, Some("discord:10:11")).is_none());
    assert!(
        in_list(&app, &message, Some("discord:@me:5")).is_some(),
        "a stranger's DM, whatever room is open"
    );
    choose(&mut app, Redaction::Block);
    message.own = true;
    assert_eq!(cover(&app, &message), None, "one's own");
}

#[test]
fn messages_hide_reactions_and_show_spoilers_as_chosen() {
    use backcord_core::chat::{Attachment, ChatMessage, Reaction};
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Show emoji reactions"));
    assert!(shows(&app, "On servers I moderate"));
    let message = ChatMessage {
        item: "r".into(),
        author: "Sam".into(),
        body: "Look".into(),
        reactions: vec![Reaction {
            key: "👍".into(),
            count: 42,
            mine: false,
            ..Default::default()
        }],
        attachments: vec![Attachment {
            name: "plot.png".into(),
            size: None,
            image: true,
            dimensions: Some((64, 64)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: backcord_core::chat::Placement::Message,
            gif: None,
            spoiler: true,
            video: false,
            url: None,
            description: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(message.clone())]);
    });
    let pref = |pref| Message::Settings(Event::Pref(pref));
    let covered = |app: &App| crate::message::attachments::covered(app.ctx(), &message, 0);
    assert!(covered(&app), "on click, by default");
    let _ = app.update(pref(crate::settings::Pref::Spoilers(2)));
    assert!(!covered(&app), "always");
    assert_eq!(stored(&folder)["spoilers"], 2);
    // The preview's room isn't a server this account moderates.
    let _ = app.update(pref(crate::settings::Pref::Spoilers(1)));
    assert!(covered(&app));
    let _ = app.update(pref(crate::settings::Pref::Reactions(false)));
    assert_eq!(app.layout.prefs.reactions, Some(false));
    assert_eq!(stored(&folder)["show_reactions"], false);
}

#[test]
fn content_and_social_asks_whether_dms_go_for_the_servers_joined_already() {
    use crate::settings::PrivacyEvent;
    use backcord_core::chat::{Command, DiscordCommand, PrivacyChange};
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    open(&mut app, Section::Privacy);
    for shown in [
        "Allow DMs from other server members",
        "Friends of friends",
        "Filter messages from non-friends (Recommended)",
        "Direct messages from others",
        "Friends & All Servers",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    let _ = app.update(Message::Settings(Event::Privacy(PrivacyEvent::AskDms(
        false,
    ))));
    assert!(super::shows(&app, "Server Privacy"));
    let _ = app.update(Message::Settings(Event::Privacy(PrivacyEvent::AnswerDms(
        Some(true),
    ))));
    assert!(!super::shows(&app, "Server Privacy"));
    let sent: Vec<_> = std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Privacy(change)) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent,
        [PrivacyChange::DmsInNewServers {
            allowed: false,
            existing: Some(vec!["10".into()]),
        }]
    );
    assert!(
        !app.client.state().discord_privacy.dms_allowed_in("10"),
        "the server's own goes with it"
    );
    open(&mut app, Section::ActivityPrivacy);
    for shown in [
        "Share in all servers",
        "Allow friends to join my game",
        "Allow voice channel participants to join my game",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
}

/// Data & Privacy's "How Discord Uses My Data": the consents as Discord
/// says them, switching improvement off asking first, and the data request
/// with its choice of kinds, then holding off the next one.
#[test]
fn data_and_privacy_asks_for_the_data_and_changes_the_consents() {
    use crate::settings::DataEvent;
    use backcord_core::application::DataInput;
    use backcord_core::chat::{
        Command, Consent, Consents, DataAnswer, DataAsk, DiscordCommand, Event as Core, Harvest,
    };
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    let data = |input| Message::Settings(Event::Data(DataEvent::Do(input)));
    let sent = |app: &mut App| -> Vec<DataAsk> {
        std::mem::take(&mut app.client.sent)
            .into_iter()
            .filter_map(|command| match command {
                Command::Discord(DiscordCommand::Data(ask)) => Some(ask),
                _ => None,
            })
            .collect()
    };
    // The page is long: the window is made tall enough to show it whole.
    app.shell.frame.height = 6000.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::DataPrivacy)));
    assert_eq!(sent(&mut app), [DataAsk::Harvest, DataAsk::Consents]);
    app.client.apply(Core::Data(DataAnswer::Harvest(Ok(None))));
    app.client
        .apply(Core::Data(DataAnswer::Consents(Ok(Consents {
            personalization: false,
            usage_statistics: true,
        }))));
    for shown in [
        "HOW DISCORD USES MY DATA",
        "Use data to improve Discord",
        "Use data to personalize my Discord experience",
        "Request all of my data",
        "Request My Data",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    let _ = app.update(data(DataInput::Consent(Consent::Personalization, true)));
    assert_eq!(
        sent(&mut app),
        [DataAsk::SetConsent(Consent::Personalization, true)]
    );
    let _ = app.update(data(DataInput::Consent(Consent::UsageStatistics, false)));
    assert!(super::shows(&app, "Are you sure?"));
    assert!(super::shows(&app, "Yes, I'm sure"));
    assert!(sent(&mut app).is_empty(), "asked first");
    let _ = app.update(data(DataInput::AnswerStatistics(true)));
    assert_eq!(
        sent(&mut app),
        [DataAsk::SetConsent(Consent::UsageStatistics, false)]
    );

    let _ = app.update(data(DataInput::Request(true)));
    assert!(super::shows(&app, "Submit Data Request"));
    assert!(super::shows(&app, "Support Tickets"));
    assert!(super::shows(&app, "I've changed my mind"));
    let _ = app.update(data(DataInput::Kind(4)));
    let _ = app.update(data(DataInput::SubmitRequest));
    assert_eq!(
        sent(&mut app),
        [DataAsk::RequestHarvest(vec![
            "messages".into(),
            "guilds".into(),
            "activities".into(),
            "analytics".into()
        ])]
    );
    let again = backcord_core::clock::now_ms() + 20 * 24 * 3600 * 1000;
    app.client
        .apply(Core::Data(DataAnswer::Requested(Ok(Harvest {
            pending: true,
            delivered: false,
            email: "alice@example.org".into(),
            again_at: Some(again),
            staff: false,
        }))));
    assert!(super::shows(&app, "Request received"));
    let _ = app.update(data(DataInput::Request(false)));
    assert!(!super::present(&app, "Submit Data Request"));
    assert!(super::shows(
        &app,
        "We're preparing your data. We'll email it to alice@example.org when it's ready."
    ));
    assert!(super::shows(
        &app,
        &format!(
            "You recently requested a copy of your data. You can request again on {}.",
            backcord_core::clock::profile_day(again / 1000)
        )
    ));
}

/// Notifications lists the kinds of email Discord sends, each switched on
/// or off at once and sent to Discord.
#[test]
fn notifications_lists_the_email_settings_of_the_discord_account() {
    use crate::settings::DataEvent;
    use backcord_core::application::DataInput;
    use backcord_core::chat::{
        Command, DataAnswer, DataAsk, DiscordCommand, EmailSettings, Event as Core,
    };
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    open(&mut app, Section::Notifications);
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Data(DataAsk::EmailSettings))
    )));
    assert!(super::shows(&app, "Loading..."));
    app.client
        .apply(Core::Data(DataAnswer::EmailSettings(Ok(EmailSettings {
            categories: vec![
                ("communication".into(), true),
                ("tips".into(), true),
                ("recommendations_and_events".into(), false),
            ],
        }))));
    for shown in [
        "EMAIL NOTIFICATIONS",
        "Communication Emails",
        "Tip Emails",
        "Recommendations Emails",
        "Receive emails with helpful advice on how to use Discord and information on lesser known features.",
    ] {
        assert!(super::shows(&app, shown), "{shown}");
    }
    assert!(
        !super::present(&app, "Social Emails"),
        "Discord didn't list it"
    );
    app.client.sent.clear();
    let _ = app.update(Message::Settings(Event::Data(DataEvent::Do(
        DataInput::Email("tips".into(), false),
    ))));
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Data(DataAsk::SetEmail(category, false)))
            if category == "tips"
    )));
    let on = |app: &App| {
        app.client
            .state()
            .data_privacy
            .email
            .value
            .as_ref()
            .unwrap()
            .on("tips")
    };
    assert!(!on(&app), "off at once");
}

/// Language lists English and Italian in their own words; one chosen is
/// kept in `layout.json` by Discord's locale code, and a search for it
/// finds the page.
#[test]
fn a_language_chosen_is_kept_by_its_locale_code() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Language);
    assert!(shows(&app, "SELECT A LANGUAGE"));
    assert!(shows(&app, "English, US"));
    for partial in backcord_iced_kit::i18n::Language::PARTIAL {
        assert!(!shows(&app, partial.native()), "{partial:?} isn't whole");
    }
    assert_eq!(app.layout.prefs.language, None, "the system's until chosen");
    interact(&mut app, |ui| {
        ui.click("Italiano").expect("Italian");
    });
    assert_eq!(app.layout.prefs.language.as_deref(), Some("it"));
    assert_eq!(stored(&folder)["language"], "it");
    interact(&mut app, |ui| {
        ui.click("English, US").expect("English");
    });
    assert_eq!(stored(&folder)["language"], "en-US");
    let _ = app.update(Message::Settings(Event::Search("langu".into())));
    assert!(present(&app, "Language"));
}

/// A security key renames from its own name; Approve a Login takes the
/// link of another device's QR code, which the preview can't approve.
#[test]
fn a_key_renames_and_a_login_is_approved_from_its_link() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::PasswordSecurity);
    assert!(shows(&app, "YubiKey"));
    interact(&mut app, |ui| {
        ui.click("Rename").expect("the key's Rename");
    });
    assert!(shows(&app, "Rename your security key"));
    assert!(shows(&app, "New Key Name"));
    let editor = app.client.state().security.editor.as_ref().expect("open");
    assert_eq!(editor.name, "YubiKey");
    let _ = app.update(Message::Settings(Event::Security(
        crate::settings::SecurityEvent::Edit(None),
    )));
    open(&mut app, Section::Devices);
    interact(&mut app, |ui| {
        ui.click("Approve a Login").expect("Devices' button");
    });
    assert!(shows(
        &app,
        "Paste the link from the QR code shown on the device you're logging in to."
    ));
    assert!(shows(&app, "QR code link"));
    assert!(shows(&app, "Continue"));
}

/// Password & Security's passkeys, in a narrow window: a key named with
/// no spaces, the button or note that adds one and its dialog keep their
/// words inside, wrapped.
#[test]
fn passkeys_and_their_dialog_stay_inside_a_narrow_window() {
    use backcord_core::application::{AccountDialog, SecurityInput};
    let long = "SuperLongSecurityKeyNameWithoutSpaces_DellaRovereDiSanGiovanni";
    let (mut app, _folder) = preview();
    app.shell.frame = iced::Size::new(520.0, 760.0);
    crate::window_bar::fit_window(&mut app);
    open(&mut app, Section::PasswordSecurity);
    change(&mut app, |state| {
        if let Some(info) = state.security.info.value.as_mut() {
            for key in &mut info.keys {
                key.name = long.into();
            }
        }
    });
    let ours = |found: &String| {
        [
            long,
            "Register a passkey",
            "BACKCORD adds passkeys",
            "Name it so you can tell it apart",
            "Key Name",
        ]
        .iter()
        .any(|words| found.contains(words))
    };
    let check = |app: &App| {
        let window = app.ctx().look.window;
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), window, app.view());
        let area = iced::Rectangle::with_size(window);
        let spilt: Vec<String> = super::shop::spilling(&mut ui, area)
            .into_iter()
            .filter(ours)
            .collect();
        assert!(spilt.is_empty(), "{spilt:#?}");
    };
    assert!(present(&app, long), "the preview's key, renamed");
    check(&app);
    app.client
        .dispatch(backcord_core::application::Action::Security(
            SecurityInput::Edit(Some(AccountDialog::AddKey)),
        ));
    let _ = app.sync();
    assert!(shows(&app, "Register a passkey or security key"));
    check(&app);
}
