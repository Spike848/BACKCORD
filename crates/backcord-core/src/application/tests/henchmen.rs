//! Summon Henchmen: the accounts ticked come, at most twenty, each captcha
//! opens in the browser as its turn comes, and they're dismissed.

use super::*;
use crate::application::HenchInput;
use crate::application::ProfileField;
use crate::badge_farm::AltNote;
use crate::chat::{DiscordCommand, SavedAccount};
use crate::henchmen::{HenchAnswer, HenchAsk, HenchProfile};

fn in_call(saved: usize) -> Application {
    let mut app = connected();
    app.state.discord_user = Some("0".into());
    app.state.saved_accounts = (0..saved)
        .map(|n| SavedAccount {
            id: n.to_string(),
            name: format!("alt {n}"),
            avatar: None,
        })
        .collect();
    app.state.voice.phase = voice::Phase::Connected;
    app.state.voice.room = Some(crate::discord::room_id("10", "20"));
    app
}

fn summoned(effects: &[Effect]) -> Option<Vec<String>> {
    effects.iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::Henchmen(HenchAsk::Summon {
            accounts,
            guild,
            channel,
            ..
        }))) => {
            assert_eq!((guild.as_str(), channel.as_str()), ("10", "20"));
            Some(accounts.clone())
        }
        _ => None,
    })
}

#[test]
fn the_ticked_come_at_most_twenty_and_a_captcha_opens() {
    let mut app = in_call(24);
    let effects = app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec!["2".into()],
        stay: false,
        camera: false,
        live: false,
        voice_status: false,
    }));
    let accounts = summoned(&effects).expect("summoned");
    assert_eq!(accounts.len(), 20);
    assert!(!accounts.contains(&"0".to_owned()) && !accounts.contains(&"2".to_owned()));
    assert!(app.state.henchmen.on);

    let page = "http://127.0.0.1:1/captcha/x".to_owned();
    let effects = app.apply(Event::Henchmen(HenchAnswer::Status {
        summons: app.state.henchmen.summons,
        account: "1".into(),
        note: AltNote::Captcha("alt 1".into(), page.clone()),
    }));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::OpenPage(opened) if *opened == page))
    );
    assert_eq!(app.state.henchmen.captcha(), Some(page.as_str()));

    let effects = app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec![],
        stay: false,
        camera: false,
        live: false,
        voice_status: false,
    }));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Henchmen(
            HenchAsk::Dismiss
        )))
    )));
    assert!(!app.state.henchmen.on);
}

#[test]
fn all_gone_ends_the_summons() {
    let mut app = in_call(3);
    app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec![],
        stay: false,
        camera: false,
        live: false,
        voice_status: false,
    }));
    for account in ["1", "2"] {
        app.apply(Event::Henchmen(HenchAnswer::Status {
            summons: app.state.henchmen.summons,
            account: account.into(),
            note: AltNote::Ended(None),
        }));
    }
    assert!(!app.state.henchmen.on);
}

/// Once each is in the call or refused, a notice counts those that came and
/// says why the others didn't; one refused that gets in later updates it.
#[test]
fn a_notice_says_who_came_and_why_the_others_didnt() {
    use crate::badge_farm::JoinRefusal;
    let mut app = in_call(4);
    app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec![],
        stay: false,
        camera: false,
        live: false,
        voice_status: false,
    }));
    app.state.notice = None;
    let say = |app: &mut Application, account: &str, note: AltNote| {
        app.apply(Event::Henchmen(HenchAnswer::Status {
            summons: app.state.henchmen.summons,
            account: account.into(),
            note,
        }));
    };
    say(&mut app, "1", AltNote::InCall("alt 1".into()));
    say(
        &mut app,
        "2",
        AltNote::Refused("alt 2".into(), JoinRefusal::Full),
    );
    // One still on its way: nothing yet.
    assert_eq!(app.state.notice, None);
    say(
        &mut app,
        "3",
        AltNote::Refused("alt 3".into(), JoinRefusal::NoPermission),
    );
    assert_eq!(
        app.state.notice.as_deref(),
        Some("1 of 3 henchmen joined; alt 2: channel full; alt 3: no permission")
    );
    say(&mut app, "2", AltNote::InCall("alt 2".into()));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("2 of 3 henchmen joined; alt 3: no permission")
    );
}

/// A henchman of a dismissed summons may say it ended after the next
/// summons began: that's the old one's word, and the new one stays on.
#[test]
fn a_late_end_from_the_last_summons_leaves_the_new_one_on() {
    let mut app = in_call(2);
    let toggle = || {
        Action::Henchmen(HenchInput::Toggle {
            skip: vec![],
            stay: false,
            camera: false,
            live: false,
            voice_status: false,
        })
    };
    app.dispatch(toggle());
    let first = app.state.henchmen.summons;
    app.dispatch(toggle());
    assert!(!app.state.henchmen.on);
    let effects = app.dispatch(toggle());
    assert!(summoned(&effects).is_some());
    assert!(app.state.henchmen.on);
    assert_ne!(app.state.henchmen.summons, first);

    app.apply(Event::Henchmen(HenchAnswer::Status {
        summons: first,
        account: "1".into(),
        note: AltNote::Ended(Some("dismissed".into())),
    }));
    assert!(app.state.henchmen.on);
    assert_eq!(app.state.henchmen.members[0].note, AltNote::Connecting);
    assert_eq!(app.state.notice, None);

    app.apply(Event::Henchmen(HenchAnswer::Status {
        summons: app.state.henchmen.summons,
        account: "1".into(),
        note: AltNote::Ended(None),
    }));
    assert!(!app.state.henchmen.on);
}

/// In a DM or group call there's no server: the profile is read without
/// one, rather than with "@me", which Discord refuses as a guild id.
#[test]
fn a_henchmans_profile_in_a_dm_call_has_no_server() {
    let mut app = in_call(3);
    app.state.voice.room = Some(crate::discord::room_id("@me", "20"));
    let effects = app.dispatch(Action::Henchmen(HenchInput::EditProfile("1".into())));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Henchmen(
            HenchAsk::ReadProfile { guild: None, .. }
        )))
    )));
    assert_eq!(
        app.state
            .henchmen
            .editing
            .as_ref()
            .and_then(|editing| editing.guild.clone()),
        None
    );
}

#[test]
fn a_henchmans_profile_is_read_changed_and_saved_by_its_own_login() {
    let mut app = in_call(3);
    let effects = app.dispatch(Action::Henchmen(HenchInput::EditProfile("1".into())));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Henchmen(HenchAsk::ReadProfile { account, guild })))
            if account == "1" && guild.as_deref() == Some("10")
    )));
    // Nothing saves before the profile is read.
    assert!(
        app.dispatch(Action::Henchmen(HenchInput::SaveProfile))
            .is_empty()
    );
    app.apply(Event::Henchmen(HenchAnswer::Profile {
        account: "1".into(),
        result: Ok(HenchProfile {
            display_name: "Old".into(),
            nick: Some(String::new()),
            tags: vec![("77".into(), "GG".into())],
            ..HenchProfile::default()
        }),
    }));
    app.dispatch(Action::Henchmen(HenchInput::ProfileField(
        ProfileField::Nick,
        "boss".into(),
    )));
    app.dispatch(Action::Henchmen(HenchInput::ProfileTag(Some("77".into()))));
    let effects = app.dispatch(Action::Henchmen(HenchInput::SaveProfile));
    let saved =
        effects.iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Henchmen(
                HenchAsk::SaveProfile { account, edit, .. },
            ))) => Some((account.clone(), edit.clone())),
            _ => None,
        });
    let (account, edit) = saved.expect("saved");
    assert_eq!(account, "1");
    assert_eq!(edit.profile.nick.as_deref(), Some("boss"));
    assert_eq!(edit.profile.tag.as_deref(), Some("77"));
    // Nothing changes while it saves.
    app.dispatch(Action::Henchmen(HenchInput::ProfileTag(None)));
    let editing = app.state.henchmen.editing.as_ref().unwrap();
    assert_eq!(editing.draft.profile.tag.as_deref(), Some("77"));

    // All random: a name, an avatar, and a tag it may wear or none.
    app.apply(Event::Henchmen(HenchAnswer::Saved {
        account: "1".into(),
        result: Ok(()),
    }));
    app.dispatch(Action::Henchmen(HenchInput::ProfileRandom));
    let editing = app.state.henchmen.editing.as_ref().unwrap();
    assert!(!editing.draft.profile.display_name.is_empty());
    assert!(editing.draft.avatar.is_some());
    assert!(matches!(
        editing.draft.profile.tag.as_deref(),
        None | Some("77")
    ));
}

#[test]
fn the_summoned_are_told_their_camera_stream_and_place_while_there() {
    let mut app = in_call(3);
    let told = |effects: &[Effect]| -> Vec<HenchAsk> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Henchmen(ask))) => {
                    Some(ask.clone())
                }
                _ => None,
            })
            .collect()
    };
    // Not summoned: only remembered for the next summons.
    assert!(
        told(&app.dispatch(Action::Henchmen(HenchInput::Media {
            camera: true,
            live: false,
        })))
        .is_empty()
    );
    assert!(app.state.henchmen.camera);
    app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec![],
        stay: false,
        camera: true,
        live: false,
        voice_status: false,
    }));
    assert!(app.state.henchmen.on);
    assert_eq!(
        told(&app.dispatch(Action::Henchmen(HenchInput::Media {
            camera: false,
            live: true,
        }))),
        [HenchAsk::Media {
            camera: false,
            live: true
        }]
    );
    assert_eq!(
        told(&app.dispatch(Action::Henchmen(HenchInput::Move {
            account: "1".into(),
            room: crate::discord::room_id("10", "21"),
        }))),
        [HenchAsk::Move {
            account: "1".into(),
            guild: "10".into(),
            channel: "21".into(),
        }]
    );
    // Someone not summoned isn't moved.
    assert!(
        told(&app.dispatch(Action::Henchmen(HenchInput::Move {
            account: "nobody".into(),
            room: crate::discord::room_id("10", "21"),
        })))
        .is_empty()
    );
    assert_eq!(
        told(&app.dispatch(Action::Henchmen(HenchInput::Recall))),
        [HenchAsk::Recall]
    );
}

#[test]
fn colonies_share_them_out_evenly() {
    let accounts: Vec<String> = (0..7).map(|n| n.to_string()).collect();
    let channels: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
    let shared = crate::henchmen::colonies(&accounts, &channels);
    assert_eq!(shared.len(), 7);
    let count = |channel: &str| shared.iter().filter(|(_, to)| to == channel).count();
    assert_eq!((count("a"), count("b"), count("c")), (3, 2, 2));
    assert!(crate::henchmen::colonies(&accounts, &[]).is_empty());
}

#[test]
fn henchmen_keep_the_auto_voice_status_when_told() {
    let mut app = in_call(3);
    app.dispatch(Action::AutoVoiceStatus(Some(
        crate::application::AutoVoiceStatus {
            status: "<:wave:1> ciao".into(),
            plain: "ciao".into(),
            learn: false,
            excluded: vec![],
        },
    )));
    app.dispatch(Action::Henchmen(HenchInput::Toggle {
        skip: vec![],
        stay: false,
        camera: false,
        live: false,
        voice_status: false,
    }));
    let told = |effects: &[Effect]| -> Vec<HenchAsk> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Henchmen(ask))) => {
                    Some(ask.clone())
                }
                _ => None,
            })
            .collect()
    };
    let wanted = crate::henchmen::HenchStatus {
        status: "<:wave:1> ciao".into(),
        plain: "ciao".into(),
        excluded: vec![],
    };
    assert_eq!(
        told(&app.dispatch(Action::Henchmen(HenchInput::VoiceStatus(true)))),
        [HenchAsk::VoiceStatus(Some(wanted))]
    );
    assert_eq!(
        told(&app.dispatch(Action::AutoVoiceStatus(None))),
        [HenchAsk::VoiceStatus(None)]
    );
}
