//! An account left, switched or signed out: what its backend still says of
//! it isn't taken in for the next one.

use backcord_core::chat::{Event, ShopAnswer, ShopCatalog};

use super::preview;

/// The old account's Shop, with its Orbs, as it answers late.
fn late() -> Event {
    Event::Shop(ShopAnswer::Loaded(Ok(ShopCatalog {
        orbs: Some(4321),
        ..ShopCatalog::default()
    })))
}

fn orbs(app: &crate::app::App) -> Option<u64> {
    let shop = &app.client.state().shop;
    shop.catalog.value.as_ref().and_then(|found| found.orbs)
}

#[test]
fn an_answer_for_the_account_left_never_reaches_the_next() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.take_in(generation, vec![late()]);
    assert_eq!(orbs(&app), Some(4321), "while it's in use");
    // In the batch the switch came in, and in one after it.
    let switched = Event::AccountSwitched {
        restart: false,
        failed: None,
    };
    app.take_in(generation, vec![switched, late()]);
    assert_eq!(orbs(&app), None);
    app.take_in(generation, vec![late()]);
    assert_eq!(orbs(&app), None);
    // Why it ended is still said.
    app.take_in(generation, vec![Event::Error("Gone.".into())]);
    assert_eq!(app.client.state().notice.as_deref(), Some("Gone."));
}

#[test]
#[cfg(not(feature = "matrix"))]
fn nor_does_one_for_a_login_discord_ended() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.take_in(generation, vec![Event::DiscordUnlinked, late()]);
    assert!(app.backend_left);
    assert_ne!(orbs(&app), Some(4321));
}

#[test]
fn a_backend_replaced_is_no_longer_heard() {
    let (mut app, _folder) = preview();
    app.backend_generation += 1;
    let before = app.backend_generation - 1;
    app.take_in(before, vec![late()]);
    assert_ne!(orbs(&app), Some(4321));
}

/// The files of the GIFs searched for, which are the program's, go as the
/// account is switched, unlinked or signed out, and as App Lock shuts.
#[test]
fn no_gif_searched_for_stays_after_the_account_or_the_lock() {
    use backcord_core::gif_files;
    let searched = || {
        let url = "https://static.klipy.com/a.gif";
        gif_files::keep(url, vec![7; 100].into(), gif_files::forgotten());
    };
    for event in [
        Event::AccountSwitched {
            restart: false,
            failed: None,
        },
        Event::DiscordUnlinked,
        Event::LoggedOut,
    ] {
        let (mut app, _folder) = preview();
        searched();
        let generation = app.backend_generation;
        app.take_in(generation, vec![event]);
        assert_eq!(gif_files::held(), (0, 0));
    }

    let (mut app, _folder) = preview();
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    searched();
    let _ = crate::app_lock::shut(&mut app);
    assert_eq!(gif_files::held(), (0, 0));
}

/// A dialog left open with a password or a message's words doesn't show
/// over the next account's window.
#[test]
fn the_dialogs_of_the_account_left_close() {
    use crate::app::Message;
    let (mut app, _folder) = super::writing::in_general(0);
    let room = app.client.state().selected.clone().expect("a channel");
    let _ = app.update(Message::SecretChat(crate::secret_chat::Event::Open(room)));
    let _ = app.update(Message::SecretChat(crate::secret_chat::Event::Password(
        "PLACEHOLDER".into(),
    )));
    app.text_tool = Some(crate::text_tools::Shown {
        title: "View Raw",
        lines: vec![("Text".into(), "for the account left".into())],
        copied: "for the account left".into(),
    });
    app.leaving = Some("https://example.com/".into());
    let left = || "for the account left".to_owned();
    app.look.more.hide = Some(crate::look_more::Hide {
        secret: left(),
        password: "PLACEHOLDER".into(),
        no_cover: true,
        ..Default::default()
    });
    app.look.more.reveal = Some(crate::look_more::Reveal {
        body: left(),
        ..Default::default()
    });
    app.channel_extras.panel = Some(crate::channel_extras::Panel::Stats {
        title: left(),
        lines: Vec::new(),
    });
    app.reply_extras.game = Some(crate::game_mentions::Dialog::Search(left()));
    app.reply_extras.group = Some((left(), left()));
    app.inspect_tools.compare.split = 1;
    app.friends.group = Some(crate::friends::groups::Draft {
        id: None,
        name: left(),
        users: Default::default(),
    });
    app.friends.add_name = left();
    app.composer.too_long = Some((3, 2));
    app.stamp = Some(crate::quick_tools::Stamp {
        date: left(),
        time: left(),
        style: 0,
    });
    app.identity.password = "PLACEHOLDER".into();
    app.larpcord.account = left();
    app.sidebar.filter = left();
    app.searching.text = left();
    app.profiles.field = left();
    app.file_host_uploading = Some(left());
    app.text_extras.editing = true;
    let generation = app.backend_generation;
    app.take_in(
        generation,
        vec![Event::AccountSwitched {
            restart: false,
            failed: None,
        }],
    );
    assert!(app.secret_chat.is_none());
    assert!(app.text_tool.is_none());
    assert!(app.leaving.is_none());
    assert!(app.look.more.hide.is_none() && app.look.more.reveal.is_none());
    assert!(app.channel_extras.panel.is_none());
    assert!(app.reply_extras.game.is_none() && app.reply_extras.group.is_none());
    assert_ne!(app.inspect_tools.compare.split, 1);
    assert!(app.friends.group.is_none() && app.friends.add_name.is_empty());
    assert!(app.composer.too_long.is_none() && app.stamp.is_none());
    assert!(app.identity.password.is_empty() && app.larpcord.account.is_empty());
    assert!(app.sidebar.filter.is_empty() && app.searching.text.is_empty());
    assert!(app.profiles.field.is_empty());
    // The upload still goes, for no conversation of the next one's.
    assert_eq!(app.file_host_uploading.as_deref(), Some(""));
}

/// What was written outside, or hidden by Invisible Chat, for the account
/// left doesn't land in the next one's composer, even in a chat both have.
#[test]
fn nothing_written_for_the_account_left_lands_in_the_next_ones_composer() {
    use crate::{app::Message, look_more, look_plugins, writing_extras};
    let (mut app, _folder) = super::writing::in_general(0);
    let room = app.client.state().selected.clone().expect("a channel");
    app.look.more.hide = Some(look_more::Hide {
        secret: "a secret".into(),
        password: "PLACEHOLDER".into(),
        no_cover: true,
        ..Default::default()
    });
    app.text_extras.editing = true;
    // The account's window as it's left, its chat one of the next's too.
    app.account_left();
    let _ = app.update(Message::Look(look_plugins::Event::More(
        look_more::Event::HideDone,
    )));
    assert_eq!(app.composer.draft.text(), "");
    let _ = app.update(Message::TextExtras(writing_extras::Event::Edited(
        room.clone(),
        String::new(),
        Ok("for the account left".into()),
    )));
    assert_eq!(app.composer.draft.text(), "");
    assert_eq!(app.client.state().draft_in(&room), "");
    assert!(!app.text_extras.editing);
}

/// #general open for "1", and a voice message waiting there in a file.
fn a_voice_message_waits() -> (crate::app::App, tempfile::TempDir, std::path::PathBuf) {
    let (mut app, folder) = super::writing::in_general(0);
    assert_eq!(app.client.state().discord_user.as_deref(), Some("1"));
    let path = folder.path().join("voice-message.ogg");
    std::fs::write(&path, b"OggS").expect("written");
    app.composer.voice = Some(recorded(&path));
    (app, folder, path)
}

fn clip() -> backcord_core::chat::VoiceClip {
    backcord_core::chat::VoiceClip {
        duration_ms: 3_000,
        waveform: vec![100; 150],
    }
}

fn recorded(path: &std::path::Path) -> crate::voice_note::VoiceNote {
    crate::voice_note::VoiceNote::Recorded {
        room: "discord:10:11".into(),
        path: path.to_owned(),
        clip: clip(),
    }
}

/// The file of the voice message the composer has.
fn waiting(app: &crate::app::App) -> Option<&std::path::Path> {
    match &app.composer.voice {
        Some(crate::voice_note::VoiceNote::Recorded { path, .. }) => Some(path),
        _ => None,
    }
}

/// The window follows `user`'s account, the chat open one of theirs too.
fn used_by(app: &mut crate::app::App, user: Option<&str>) {
    super::change(app, |state| state.discord_user = user.map(str::to_owned));
}

/// A voice message waiting to go is its account's: the next one neither
/// sees, sends nor deletes it, and it's there again as the first is back.
#[test]
fn a_voice_message_waits_for_the_account_it_was_recorded_for() {
    use crate::{app::Message, voice_note::Event as Voice};
    let (mut app, folder, first) = a_voice_message_waits();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    used_by(&mut app, None);
    assert!(app.composer.voice.is_none());
    used_by(&mut app, Some("2"));
    assert!(app.composer.voice.is_none());
    let _ = app.update(voice(Voice::Send));
    let _ = app.update(voice(Voice::Cancel));
    assert!(first.exists());
    let second = folder.path().join("second.ogg");
    std::fs::write(&second, b"OggS").expect("written");
    app.composer.voice = Some(recorded(&second));
    used_by(&mut app, Some("1"));
    assert_eq!(waiting(&app), Some(&*first));
    used_by(&mut app, Some("2"));
    assert_eq!(waiting(&app), Some(&*second));
}

/// One whose file is written, or made of a sound file, only after the switch
/// goes to the account it's for.
#[test]
fn a_voice_message_ready_after_the_switch_waits_for_its_account() {
    use crate::{
        app::Message,
        voice_note::{Event as Voice, VoiceNote},
    };
    let (mut app, folder, path) = a_voice_message_waits();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    app.composer.voice = Some(VoiceNote::Saving {
        room: "discord:10:11".into(),
        save: u64::MAX,
    });
    used_by(&mut app, Some("2"));
    let _ = app.update(voice(Voice::Saved(
        u64::MAX,
        Ok(Some((path.clone(), clip()))),
    )));
    assert!(app.composer.voice.is_none() && path.exists());
    let made = folder.path().join("made.ogg");
    std::fs::write(&made, b"OggS").expect("written");
    used_by(&mut app, Some("3"));
    let chosen = app.composer.voice_left.choosing();
    used_by(&mut app, Some("2"));
    let _ = app.update(voice(Voice::FromFileDone(
        chosen,
        "discord:10:11".into(),
        Some(Ok((made.clone(), clip()))),
    )));
    assert!(app.composer.voice.is_none());
    used_by(&mut app, Some("1"));
    assert_eq!(waiting(&app), Some(&*path));
    used_by(&mut app, Some("3"));
    assert_eq!(waiting(&app), Some(&*made));
}

/// Signing out deletes it with the rest only when that's asked: not when the
/// account's data is kept, nor when its login was found gone.
#[test]
fn a_voice_message_goes_only_with_its_accounts_data() {
    use backcord_core::application::Action;
    for (asked, kept) in [
        (Some(Action::Logout), false),
        (Some(Action::LogoutKeeping), true),
        (None, true),
    ] {
        let (mut app, _folder, path) = a_voice_message_waits();
        let state = &mut app.client.app.state;
        state.account = Some("alice".into());
        state.account_name = Some("Alice".into());
        state.busy = false;
        if let Some(asked) = asked {
            app.client.dispatch(asked);
            assert!(app.client.state().busy, "signing out");
        }
        let generation = app.backend_generation;
        app.take_in(generation, vec![Event::LoggedOut]);
        assert_eq!(path.exists(), kept);
        assert_eq!(app.composer.voice.is_some(), kept);
    }
}

/// Kept as it signed out and signed in to again, the account's next sign-out
/// deletes what it's asked to: the list of those signed out still had it.
#[test]
fn a_voice_message_goes_at_a_later_sign_out_that_keeps_nothing() {
    use backcord_core::{
        application::Action,
        backcord_discord::service::{Snapshot, Status},
        chat::SignedOutAccount,
    };
    let (mut app, _folder, path) = a_voice_message_waits();
    let ready = |app: &mut crate::app::App| {
        let state = &mut app.client.app.state;
        state.account = Some("alice".into());
        state.account_name = Some("Alice".into());
        state.busy = false;
    };
    ready(&mut app);
    app.client.dispatch(Action::LogoutKeeping);
    let generation = app.backend_generation;
    let alice = SignedOutAccount {
        id: "1".into(),
        name: "Alice".into(),
        ..Default::default()
    };
    app.take_in(generation, vec![Event::LoggedOut]);
    app.take_in(generation, vec![Event::SignedOutAccounts(vec![alice])]);
    let _ = crate::voice_note::follow_account(&mut app);
    assert!(app.composer.voice.is_none() && path.exists());
    // The next sign-in's backend.
    app.backend_left = false;
    let online = Event::Discord(std::sync::Arc::new(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        ..Default::default()
    }));
    app.take_in(generation, vec![online]);
    assert!(app.client.state().signed_out_accounts.is_empty());
    let _ = crate::voice_note::follow_account(&mut app);
    assert_eq!(waiting(&app), Some(&*path));
    ready(&mut app);
    app.client.dispatch(Action::Logout);
    app.take_in(generation, vec![Event::LoggedOut]);
    assert!(app.composer.voice.is_none() && !path.exists());
}

/// Forgotten in Switch Accounts, an account's voice message goes with it, and
/// so does one only made of a sound file, or written, after that.
#[test]
fn a_forgotten_accounts_voice_message_goes() {
    use crate::{
        app::Message,
        voice_note::{Event as Voice, VoiceNote},
    };
    let (mut app, folder, path) = a_voice_message_waits();
    let voice = |event| Message::Write(crate::composer::Event::Voice(event));
    let forget = || Message::Status(crate::status::Event::ForgetAccount("1".into()));
    let chosen = app.composer.voice_left.choosing();
    used_by(&mut app, Some("2"));
    let _ = app.update(forget());
    assert!(!path.exists());
    let late = folder.path().join("late.ogg");
    std::fs::write(&late, b"OggS").expect("written");
    let _ = app.update(voice(Voice::FromFileDone(
        chosen,
        "discord:10:11".into(),
        Some(Ok((late.clone(), clip()))),
    )));
    assert!(!late.exists());
    used_by(&mut app, Some("1"));
    assert!(app.composer.voice.is_none());
    app.composer.voice = Some(VoiceNote::Saving {
        room: "discord:10:11".into(),
        save: u64::MAX,
    });
    used_by(&mut app, Some("2"));
    let _ = app.update(forget());
    std::fs::write(&late, b"OggS").expect("written");
    let _ = app.update(voice(Voice::Saved(
        u64::MAX,
        Ok(Some((late.clone(), clip()))),
    )));
    assert!(!late.exists());
    used_by(&mut app, Some("1"));
    assert!(app.composer.voice.is_none());
}
