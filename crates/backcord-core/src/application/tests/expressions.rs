//! Emoji and Stickers in a Discord server's settings.

use super::*;
use crate::chat::{
    EmojiAction, GuildSettings, PickedPicture, RoleMember, ServerEmoji, ServerPicture,
    ServerSettingsPage, ServerSticker, SettingsSection, StickerAction, StickerForm,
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

fn person(id: &str) -> RoleMember {
    RoleMember {
        id: id.into(),
        name: format!("user{id}"),
        username: None,
        avatar: format!("https://cdn/{id}.png"),
    }
}

/// An emoji uploaded by `by`.
fn emoji(id: &str, animated: bool, by: &str) -> ServerEmoji {
    ServerEmoji {
        id: id.into(),
        name: format!("emoji{id}"),
        animated,
        available: true,
        user: Some(person(by)),
        picture: format!("https://cdn/emojis/{id}.png"),
    }
}

fn sticker(id: &str, by: &str) -> ServerSticker {
    ServerSticker {
        id: id.into(),
        form: StickerForm {
            name: format!("sticker{id}"),
            tags: "smile".into(),
            description: String::new(),
        },
        format: 1,
        available: true,
        user_id: Some(by.into()),
        user: Some(person(by)),
        picture: Some(format!("https://cdn/stickers/{id}.png")),
    }
}

fn picked(mime: &'static str) -> PickedPicture {
    PickedPicture {
        mime,
        data: Arc::from(&b"picture"[..]),
        preview: Arc::new(chat::Picture::default()),
        studio: None,
    }
}

fn settings(tier: u8, features: &[&str]) -> GuildSettings {
    GuildSettings {
        premium_tier: tier,
        features: features.iter().map(|&feature| feature.into()).collect(),
        ..GuildSettings::default()
    }
}

fn open(app: &mut Application, section: SettingsSection, page: ServerSettingsPage) {
    app.dispatch(Action::OpenServerSettings(SERVER.into()));
    app.dispatch(Action::ServerSettingsSection(section));
    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section,
        result: Ok(page),
    });
}

fn emojis(app: &Application) -> &EmojiPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Emoji(page)) => page,
        _ => panic!("Emoji isn't open"),
    }
}

fn stickers(app: &Application) -> &StickersPage {
    match &app.state.server_settings.as_ref().unwrap().page {
        Some(SettingsPage::Stickers(page)) => page,
        _ => panic!("Stickers isn't open"),
    }
}

fn emoji_asked(effects: Vec<Effect>) -> Option<EmojiAction> {
    match <[_; 1]>::try_from(effects).ok()? {
        [Effect::Backend(Command::Discord(DiscordCommand::Emoji { server, action }))]
            if server == SERVER =>
        {
            Some(action)
        }
        _ => None,
    }
}

fn sticker_asked(effects: Vec<Effect>) -> Option<StickerAction> {
    match <[_; 1]>::try_from(effects).ok()? {
        [Effect::Backend(Command::Discord(DiscordCommand::Stickers { server, action }))]
            if server == SERVER =>
        {
            Some(*action)
        }
        _ => None,
    }
}

/// Discord's answer to Emoji, with the list as it now stands.
fn emojis_now(app: &mut Application, upload: bool, list: Vec<ServerEmoji>) {
    app.apply(Event::EmojisChanged {
        server: SERVER.into(),
        upload,
        result: Ok(()),
        emojis: Some(list),
    });
}

#[test]
fn expression_pages_follow_the_servers_pages_for_expression_managers() {
    let app = discord_server();
    assert!(
        !app.settings_sections(SERVER)
            .contains(&SettingsSection::Emoji)
    );
    let app = granting(permission::CREATE_GUILD_EXPRESSIONS);
    assert_eq!(
        app.settings_sections(SERVER),
        [
            SettingsSection::Emoji,
            SettingsSection::Stickers,
            SettingsSection::Soundboard
        ]
    );
    let app = granting(permission::MANAGE_GUILD | permission::MANAGE_GUILD_EXPRESSIONS);
    let sections = app.settings_sections(SERVER);
    let at = |section| sections.iter().position(|&known| known == section).unwrap();
    assert!(at(SettingsSection::BoostPerks) < at(SettingsSection::Emoji));
    assert!(at(SettingsSection::Stickers) < at(SettingsSection::Members));
    let mut app = app;
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![],
            settings: settings(0, &[]),
        },
    );
    assert!(app.state.server_settings.as_ref().unwrap().immediate());
}

#[test]
fn a_stickers_form_is_held_back_once_when_changed() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("7", "1")],
            settings: settings(0, &[]),
        },
    );
    let held = |app: &Application| app.state.server_settings.as_ref().unwrap().holds_form();
    app.dispatch(Action::Stickers(StickerInput::Edit("7".into())));
    assert!(!held(&app), "nothing changed");
    app.dispatch(Action::Stickers(StickerInput::Name("wave".into())));
    assert!(held(&app));
    app.dispatch(Action::CloseServerSettings);
    assert!(stickers(&app).draft.as_ref().unwrap().error.is_some());
    assert!(!held(&app), "the next try drops it");
    app.dispatch(Action::Stickers(StickerInput::Cancel));
    app.dispatch(Action::CloseServerSettings);
    assert!(app.state.server_settings.is_none());
}

#[test]
fn emoji_slots_and_names_are_counted_as_discords_client_counts_them() {
    let page = |tier, features: &[&str], extra| {
        let mut settings = settings(tier, features);
        settings.extra_emoji_slots = extra;
        EmojiPage::new(vec![emoji("1", true, "1")], settings).slots()
    };
    assert_eq!(page(0, &[], Some(0)), 50);
    assert_eq!(page(2, &[], Some(100)), 150);
    assert_eq!(page(0, &["MORE_EMOJI"], Some(0)), 200);
    assert_eq!(page(3, &["MORE_EMOJI"], Some(200)), 250);
    // No premium_features: by level.
    assert_eq!(page(1, &[], None), 100);
    assert_eq!(page(3, &[], None), 250);
    let page = EmojiPage::new(vec![emoji("1", true, "1")], settings(0, &[]));
    assert_eq!((page.free(true), page.free(false)), (49, 50));

    assert_eq!(emoji_name("party parrot!"), "partyparrot");
    assert_eq!(emoji_name("é"), "__");
    assert_eq!(emoji_name(&"a".repeat(40)).len(), 32);
}

#[test]
fn an_emoji_is_uploaded_from_a_file_and_named_after_it() {
    let mut app = granting(permission::CREATE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("1", false, "2")],
            settings: settings(0, &[]),
        },
    );
    let effects = app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Emoji,
        path: "/tmp/party parrot!.gif".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(
            DiscordCommand::ServerPicture { .. }
        ))]
    ));
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Emoji,
        path: "/tmp/party parrot!.gif".into(),
        result: Ok(picked("image/gif")),
    });
    let upload = emojis(&app).upload.as_ref().unwrap();
    assert_eq!(upload.name, "partyparrot");
    assert!(upload.animated());

    // Spaces become `_` as they're typed; the rest goes on Finish.
    app.dispatch(Action::Emoji(EmojiInput::Name("party parrot!".into())));
    assert_eq!(emojis(&app).upload.as_ref().unwrap().name, "party_parrot!");
    let Some(EmojiAction::Upload { name, picture, .. }) =
        emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Finish)))
    else {
        panic!("no upload");
    };
    assert_eq!((name.as_str(), picture.mime), ("party_parrot", "image/gif"));
    assert!(emojis(&app).upload.as_ref().unwrap().saving);
    assert!(emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Finish))).is_none());

    // Refused: the dialog stays, saying why.
    app.apply(Event::EmojisChanged {
        server: SERVER.into(),
        upload: true,
        result: Err("This server does not have any open emoji slots!".into()),
        emojis: Some(vec![emoji("1", false, "2")]),
    });
    let upload = emojis(&app).upload.as_ref().unwrap();
    assert!(!upload.saving && upload.error.as_deref().unwrap().contains("slots"));

    emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Finish))).unwrap();
    emojis_now(
        &mut app,
        true,
        vec![emoji("1", false, "2"), emoji("3", true, "1")],
    );
    let page = emojis(&app);
    assert!(page.upload.is_none());
    assert_eq!(page.count(true), 1);
}

#[test]
fn emoji_studio_zooms_drags_and_turns_before_the_upload_sends_the_square() {
    use crate::emoji_studio::EmojiSource;
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![],
            settings: settings(0, &[]),
        },
    );
    app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Emoji,
        path: "/tmp/banner.png".into(),
    });
    // A wide picture, red on its left half and blue on its right.
    let work = image::RgbaImage::from_fn(200, 100, |x, _| {
        if x < 100 {
            image::Rgba([255, 0, 0, 255])
        } else {
            image::Rgba([0, 0, 255, 255])
        }
    });
    let mut first = picked("image/png");
    first.studio = Some(Arc::new(EmojiSource::new(work, None)));
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Emoji,
        path: "/tmp/banner.png".into(),
        result: Ok(first),
    });
    let upload = |app: &Application| emojis(app).upload.as_ref().unwrap().clone();
    assert_eq!(upload(&app).framing.zoom, 1.0);
    // Zooming in, dragging the picture and turning it change the framing.
    app.dispatch(Action::Emoji(EmojiInput::Zoom(2000)));
    assert_eq!(upload(&app).framing.zoom, 2.0);
    app.dispatch(Action::Emoji(EmojiInput::Pan(500, 0)));
    assert!(upload(&app).framing.x < 0.5, "{:?}", upload(&app).framing);
    app.dispatch(Action::Emoji(EmojiInput::Rotate));
    assert_eq!(upload(&app).framing.turns, 1);
    app.dispatch(Action::Emoji(EmojiInput::Flip));
    assert!(upload(&app).framing.flip);
    // Past the ends, the zoom stays within them.
    app.dispatch(Action::Emoji(EmojiInput::ZoomBy(9000)));
    assert_eq!(upload(&app).framing.zoom, crate::emoji_studio::MAX_ZOOM);
    app.dispatch(Action::Emoji(EmojiInput::Zoom(1)));
    assert_eq!(upload(&app).framing.zoom, 0.5);
    assert_eq!(upload(&app).zoom_percent(), 0);
    // What's sent is the square as shown, a PNG of 128 by 128.
    let Some(EmojiAction::Upload {
        picture, framing, ..
    }) = emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Finish)))
    else {
        panic!("no upload");
    };
    assert_eq!(picture.mime, "image/png");
    let sent = image::load_from_memory(&picture.data).unwrap();
    assert_eq!((sent.width(), sent.height()), (128, 128));
    assert_eq!(framing.turns, 1);
    // Once sent, the dialog keeps its picture as it was.
    app.dispatch(Action::Emoji(EmojiInput::Rotate));
    assert_eq!(upload(&app).framing.turns, 1);
}

#[test]
fn emoji_without_slots_isnt_sent() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    let full = (0..50).map(|n| emoji(&n.to_string(), false, "2")).collect();
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: full,
            settings: settings(0, &[]),
        },
    );
    app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Emoji,
        path: "smile.png".into(),
    });
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Emoji,
        path: "smile.png".into(),
        result: Ok(picked("image/png")),
    });
    assert!(emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Finish))).is_none());
    let upload = emojis(&app).upload.as_ref().unwrap();
    assert_eq!(
        upload.error.as_deref(),
        Some("This server does not have any open emoji slots!")
    );
    app.dispatch(Action::Emoji(EmojiInput::Cancel));
    assert!(emojis(&app).upload.is_none());
}

#[test]
fn emoji_change_at_once_and_create_only_changes_its_own() {
    // Alice is "1": Create Expressions changes only what she uploaded.
    let mut app = granting(permission::CREATE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![
                emoji("5", false, "2"),
                emoji("6", false, "1"),
                emoji("7", false, "1"),
            ],
            settings: settings(0, &[]),
        },
    );
    let rename = |id: &str, name: &str| {
        Action::Emoji(EmojiInput::Rename {
            id: id.into(),
            name: name.into(),
        })
    };
    assert!(emoji_asked(app.dispatch(rename("5", "theirs"))).is_none());
    assert!(emoji_asked(app.dispatch(Action::Emoji(EmojiInput::Delete("5".into())))).is_none());
    assert!(matches!(
        emoji_asked(app.dispatch(rename("6", "my emoji"))),
        Some(EmojiAction::Rename { id, name }) if id == "6" && name == "myemoji"
    ));
    assert_eq!(emojis(&app).emojis[1].name, "myemoji");
    assert!(emoji_asked(app.dispatch(rename("6", "  "))).is_none());
    assert_eq!(emojis(&app).emojis[1].name, "myemoji", "an emptied name");
    let deleted = app.dispatch(Action::Emoji(EmojiInput::Delete("7".into())));
    assert!(deleted.is_empty(), "Undo can still put it back");
    assert_eq!(emojis(&app).emojis.len(), 2);
    let since = emojis(&app).held.as_ref().unwrap().since;
    assert!(matches!(
        emoji_asked(app.dispatch(Action::Emoji(EmojiInput::DeleteHeld(since)))),
        Some(EmojiAction::Delete(id)) if id == "7"
    ));
    assert!(emojis(&app).held.is_none());

    // The first answer's list predates the delete: only the last is taken.
    emojis_now(
        &mut app,
        false,
        vec![
            emoji("5", false, "2"),
            ServerEmoji {
                name: "myemoji".into(),
                ..emoji("6", false, "1")
            },
            emoji("7", false, "1"),
        ],
    );
    assert_eq!(emojis(&app).emojis.len(), 2);
    app.apply(Event::EmojisChanged {
        server: SERVER.into(),
        upload: false,
        result: Err("Oh no! Something went wrong.".into()),
        emojis: Some(vec![emoji("5", false, "2"), emoji("7", false, "1")]),
    });
    let ids: Vec<_> = emojis(&app).emojis.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["5", "7"]);
    assert!(app.state.server_settings.as_ref().unwrap().error.is_some());
}

/// The keybind switches accounts over the open settings: what was deleted
/// there went with them, never told to Discord.
#[test]
fn switching_accounts_sends_the_emoji_deletion_that_waits() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    app.state.busy = false;
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("5", false, "2"), emoji("6", false, "2")],
            settings: settings(0, &[]),
        },
    );
    let deleted = app.dispatch(Action::Emoji(EmojiInput::Delete("6".into())));
    assert!(deleted.is_empty(), "Undo can still put it back");
    let switched = app.dispatch(Action::SwitchAccount(Some("987654".into())));
    assert!(matches!(
        switched.as_slice(),
        [
            Effect::Backend(Command::Discord(DiscordCommand::Emoji {
                action: EmojiAction::Delete(id),
                ..
            })),
            ..,
            Effect::Backend(Command::Discord(DiscordCommand::Switch { .. })),
        ] if id == "6"
    ));
}

#[test]
fn a_deleted_emoji_can_be_put_back_until_it_goes_to_discord() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    let list = || {
        vec![
            emoji("5", false, "2"),
            emoji("6", false, "2"),
            emoji("7", false, "2"),
        ]
    };
    let show = |app: &mut Application| {
        open(
            app,
            SettingsSection::Emoji,
            ServerSettingsPage::Emoji {
                emojis: list(),
                settings: settings(0, &[]),
            },
        );
    };
    let delete = |id: &str| Action::Emoji(EmojiInput::Delete(id.into()));
    let ids = |app: &Application| {
        emojis(app)
            .emojis
            .iter()
            .map(|known| known.id.clone())
            .collect::<Vec<_>>()
    };
    show(&mut app);
    assert!(app.dispatch(delete("6")).is_empty());
    assert_eq!(ids(&app), ["5", "7"]);
    assert_eq!(emojis(&app).free(false), 47, "Discord still has it");
    // A list that comes meanwhile doesn't show it again.
    app.apply(Event::EmojisChanged {
        server: SERVER.into(),
        upload: false,
        result: Ok(()),
        emojis: Some(list()),
    });
    assert_eq!(ids(&app), ["5", "7"]);
    let since = emojis(&app).held.as_ref().unwrap().since;
    assert!(app.dispatch(Action::Emoji(EmojiInput::Undo)).is_empty());
    assert_eq!(ids(&app), ["5", "6", "7"], "back in its place");
    let late = app.dispatch(Action::Emoji(EmojiInput::DeleteHeld(since)));
    assert!(late.is_empty(), "its seconds end with nothing to delete");

    // Another deleted sends the one before.
    app.dispatch(delete("5"));
    assert!(matches!(
        emoji_asked(app.dispatch(delete("6"))),
        Some(EmojiAction::Delete(id)) if id == "5"
    ));
    // Another page, or closing the settings, sends the last.
    let left = app.dispatch(Action::ServerSettingsSection(SettingsSection::Stickers));
    assert!(matches!(
        left.first(),
        Some(Effect::Backend(Command::Discord(DiscordCommand::Emoji {
            action: EmojiAction::Delete(id),
            ..
        }))) if id == "6"
    ));
    // Refused by then, it's a notice.
    app.apply(Event::EmojisChanged {
        server: SERVER.into(),
        upload: false,
        result: Err("no".into()),
        emojis: None,
    });
    assert_eq!(app.state.notice.as_deref(), Some("no"));

    app.apply(Event::ServerSettingsLoaded {
        server: SERVER.into(),
        section: SettingsSection::Stickers,
        result: Ok(ServerSettingsPage::Stickers {
            stickers: vec![sticker("8", "2")],
            settings: settings(0, &[]),
        }),
    });
    let kept = app.dispatch(Action::Stickers(StickerInput::Delete("8".into())));
    assert!(kept.is_empty() && stickers(&app).stickers.is_empty());
    app.dispatch(Action::Stickers(StickerInput::Undo));
    assert_eq!(stickers(&app).stickers.len(), 1);
    app.dispatch(Action::Stickers(StickerInput::Delete("8".into())));
    assert!(matches!(
        sticker_asked(app.dispatch(Action::CloseServerSettings)),
        Some(StickerAction::Delete(id)) if id == "8"
    ));
    assert!(app.state.server_settings.is_none());
}

#[test]
fn a_refused_emoji_change_stays_said_and_slots_follow_the_boosts() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("5", false, "2"), emoji("6", false, "2")],
            settings: settings(0, &[]),
        },
    );
    let rename = |id: &str| {
        Action::Emoji(EmojiInput::Rename {
            id: id.into(),
            name: "renamed".into(),
        })
    };
    app.dispatch(rename("5"));
    app.dispatch(rename("6"));
    for result in [Err("no".to_owned()), Ok(())] {
        app.apply(Event::EmojisChanged {
            server: SERVER.into(),
            upload: false,
            result,
            emojis: None,
        });
    }
    let error = |app: &Application| app.state.server_settings.as_ref().unwrap().error.clone();
    assert_eq!(error(&app).as_deref(), Some("no"), "the other went through");
    app.dispatch(Action::Emoji(EmojiInput::Delete("5".into())));
    assert_eq!(error(&app), None, "a new change puts it away");

    assert_eq!(emojis(&app).slots(), 50);
    app.apply(Event::ServerSettingsChanged {
        server: SERVER.into(),
        settings: Box::new(settings(1, &[])),
    });
    assert_eq!(emojis(&app).slots(), 100);
}

#[test]
fn a_change_refused_without_a_list_goes_back() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![emoji("1", false, "2"), emoji("3", false, "2")],
            settings: settings(0, &[]),
        },
    );
    let refused = |app: &mut Application| {
        app.apply(Event::EmojisChanged {
            server: SERVER.into(),
            upload: false,
            result: Err("no connection".into()),
            emojis: None,
        });
    };
    let names = |app: &Application| -> Vec<String> {
        let listed = emojis(app).emojis.iter();
        listed.map(|emoji| emoji.name.clone()).collect()
    };
    let rename = EmojiInput::Rename {
        id: "1".into(),
        name: "wave".into(),
    };
    emoji_asked(app.dispatch(Action::Emoji(rename))).unwrap();
    app.dispatch(Action::Emoji(EmojiInput::Delete("3".into())));
    let since = emojis(&app).held.as_ref().unwrap().since;
    emoji_asked(app.dispatch(Action::Emoji(EmojiInput::DeleteHeld(since)))).unwrap();
    refused(&mut app);
    assert_eq!(names(&app), ["wave"], "one answer is still to come");
    refused(&mut app);
    assert_eq!(names(&app), ["emoji1", "emoji3"]);

    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("7", "2")],
            settings: settings(0, &[]),
        },
    );
    app.dispatch(Action::Stickers(StickerInput::Delete("7".into())));
    let since = stickers(&app).held.as_ref().unwrap().since;
    sticker_asked(app.dispatch(Action::Stickers(StickerInput::DeleteHeld(since)))).unwrap();
    assert!(stickers(&app).stickers.is_empty());
    app.apply(Event::StickersChanged {
        server: SERVER.into(),
        form: false,
        result: Err("no connection".into()),
        stickers: None,
    });
    assert_eq!(stickers(&app).stickers.len(), 1);
}

#[test]
fn a_refused_change_leaves_an_earlier_good_one() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    let named = |id: &str, name: &str| ServerEmoji {
        name: name.into(),
        ..emoji(id, false, "2")
    };
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![named("5", "five"), named("6", "six")],
            settings: settings(0, &[]),
        },
    );
    let rename = |app: &mut Application, id: &str, name: &str| {
        let rename = EmojiInput::Rename {
            id: id.into(),
            name: name.into(),
        };
        emoji_asked(app.dispatch(Action::Emoji(rename))).unwrap();
    };
    let answer = |app: &mut Application, result: Result<(), &str>, emojis| {
        app.apply(Event::EmojisChanged {
            server: SERVER.into(),
            upload: false,
            result: result.map_err(str::to_owned),
            emojis,
        })
    };
    let names = |app: &Application| -> Vec<String> {
        let listed = emojis(app).emojis.iter();
        listed.map(|emoji| emoji.name.clone()).collect()
    };
    // The first's list came while the second was on its way.
    rename(&mut app, "5", "wave");
    rename(&mut app, "6", "nope");
    let list = vec![named("5", "wave"), named("6", "six")];
    assert!(answer(&mut app, Ok(()), Some(list)).is_empty());
    assert!(answer(&mut app, Err("no"), None).is_empty());
    assert_eq!(names(&app), ["wave", "six"]);

    // The first's list didn't come: it's asked for, and nothing goes back.
    rename(&mut app, "5", "hello");
    rename(&mut app, "6", "nope");
    assert!(answer(&mut app, Ok(()), None).is_empty());
    let asked = emoji_asked(answer(&mut app, Err("no"), None));
    assert!(matches!(asked, Some(EmojiAction::Reload)));
    assert_eq!(names(&app), ["hello", "nope"]);
    // Asked once: with no list again, it stays as it is.
    assert!(answer(&mut app, Ok(()), None).is_empty());
    assert_eq!(names(&app), ["hello", "nope"]);
    // The next change asks again, and the list it brings is shown.
    rename(&mut app, "5", "again");
    let asked = emoji_asked(answer(&mut app, Err("no"), None));
    assert!(matches!(asked, Some(EmojiAction::Reload)));
    let list = vec![named("5", "hello"), named("6", "six")];
    assert!(answer(&mut app, Ok(()), Some(list)).is_empty());
    assert_eq!(names(&app), ["hello", "six"]);
}

#[test]
fn a_refused_sticker_change_leaves_an_earlier_good_one() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("7", "2"), sticker("8", "2"), sticker("9", "2")],
            settings: settings(0, &[]),
        },
    );
    let delete = |app: &mut Application, id: &str| {
        app.dispatch(Action::Stickers(StickerInput::Delete(id.into())));
        let since = stickers(app).held.as_ref().unwrap().since;
        sticker_asked(app.dispatch(Action::Stickers(StickerInput::DeleteHeld(since)))).unwrap();
    };
    let answer = |app: &mut Application, result: Result<(), &str>, stickers| {
        app.apply(Event::StickersChanged {
            server: SERVER.into(),
            form: false,
            result: result.map_err(str::to_owned),
            stickers,
        })
    };
    let ids = |app: &Application| -> Vec<String> {
        let listed = stickers(app).stickers.iter();
        listed.map(|sticker| sticker.id.clone()).collect()
    };
    delete(&mut app, "7");
    delete(&mut app, "8");
    let list = vec![sticker("8", "2"), sticker("9", "2")];
    assert!(answer(&mut app, Ok(()), Some(list)).is_empty());
    assert!(answer(&mut app, Err("no"), None).is_empty());
    assert_eq!(ids(&app), ["8", "9"]);

    delete(&mut app, "8");
    let asked = sticker_asked(answer(&mut app, Ok(()), None));
    assert!(matches!(asked, Some(StickerAction::Reload)));
    assert_eq!(ids(&app), ["9"]);
    assert!(answer(&mut app, Ok(()), Some(vec![sticker("9", "2")])).is_empty());
    assert_eq!(ids(&app), ["9"]);
}

#[test]
fn emoji_changed_elsewhere_are_fetched_again() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Emoji,
        ServerSettingsPage::Emoji {
            emojis: vec![],
            settings: settings(0, &[]),
        },
    );
    // A snapshot with the same emoji asks for nothing.
    change_server(&mut app, |_| {});
    assert!(emojis(&app).emojis.is_empty());
    // GUILD_EMOJIS_UPDATE's new list does.
    let snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let mut server = backcord_discord::ready::Server::clone(&snapshot.servers[0]);
    server.emojis = Arc::new(backcord_discord::ready::emojis(
        &serde_json::json!([{"id": "8", "name": "new"}]),
    ));
    let mut snapshot = snapshot;
    snapshot.servers[0].server = Arc::new(server);
    let effects = app.apply(discord_event(snapshot));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::Emoji {
            action: EmojiAction::Reload,
            ..
        }))
    )));
}

#[test]
fn sticker_cards_fill_by_boost_level() {
    let page = |count, tier, features: &[&str]| {
        let list = (0..count)
            .map(|n: usize| sticker(&n.to_string(), "1"))
            .collect();
        StickersPage::new(list, settings(tier, features))
    };
    let shape = |page: &StickersPage| {
        page.cards()
            .iter()
            .map(|card| (card.stickers.len(), card.slots, card.unlocked, card.next))
            .collect::<Vec<_>>()
    };
    let free = page(3, 0, &[]);
    assert_eq!(
        shape(&free),
        [
            (3, 5, true, true),
            (0, 10, false, false),
            (0, 15, false, false),
            (0, 30, false, false)
        ]
    );
    assert!(!free.full());
    let one = page(7, 1, &[]);
    assert_eq!(shape(&one)[..2], [(5, 5, true, false), (2, 10, true, true)]);
    assert!(page(5, 0, &[]).full());
    let more = page(0, 0, &["MORE_STICKERS"]);
    assert_eq!((more.level(), more.slots()), (3, 120));
    assert_eq!(shape(&more)[3], (0, 90, true, false));
}

#[test]
fn a_sticker_file_still_being_read_goes_with_its_form() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("5", "2")],
            settings: settings(0, &[]),
        },
    );
    app.dispatch(Action::Stickers(StickerInput::Upload));
    let pick = app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Sticker,
        path: "wave.png".into(),
    });
    assert_eq!(pick.len(), 1);
    app.dispatch(Action::Stickers(StickerInput::Cancel));
    app.dispatch(Action::Stickers(StickerInput::Upload));
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Sticker,
        path: "wave.png".into(),
        result: Ok(picked("image/png")),
    });
    let draft = stickers(&app).draft.as_ref().unwrap();
    assert!(draft.file.is_none() && draft.file_name.is_empty());
}

#[test]
fn a_sticker_is_uploaded_and_edited_with_discords_form() {
    let mut app = granting(permission::CREATE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("5", "2"), sticker("6", "1")],
            settings: settings(0, &[]),
        },
    );
    app.dispatch(Action::Stickers(StickerInput::Upload));
    let draft = || stickers(&app).draft.clone().unwrap();
    assert!(draft().editing.is_none() && !draft().ready());
    let pick = app.dispatch(Action::PickServerPicture {
        kind: ServerPicture::Sticker,
        path: "wave.png".into(),
    });
    assert_eq!(pick.len(), 1);
    app.apply(Event::ServerPicture {
        kind: ServerPicture::Sticker,
        path: "wave.png".into(),
        result: Ok(picked("image/png")),
    });
    app.dispatch(Action::Stickers(StickerInput::Name(" wave ".into())));
    app.dispatch(Action::Stickers(StickerInput::Tags("👋".into())));
    app.dispatch(Action::Stickers(StickerInput::Description("x".into())));
    assert!(
        !stickers(&app).draft.as_ref().unwrap().ready(),
        "a description of one"
    );
    app.dispatch(Action::Stickers(StickerInput::Description("a".repeat(120))));
    assert_eq!(
        stickers(&app)
            .draft
            .as_ref()
            .unwrap()
            .form
            .description
            .len(),
        STICKER_DESCRIPTION_LIMIT
    );
    app.dispatch(Action::Stickers(StickerInput::Description(String::new())));
    let Some(StickerAction::Upload { form, file }) =
        sticker_asked(app.dispatch(Action::Stickers(StickerInput::Save)))
    else {
        panic!("no upload");
    };
    assert_eq!((form.name.as_str(), file.mime), ("wave", "image/png"));
    app.apply(Event::StickersChanged {
        server: SERVER.into(),
        form: true,
        result: Ok(()),
        stickers: Some(vec![
            sticker("5", "2"),
            sticker("6", "1"),
            sticker("9", "1"),
        ]),
    });
    assert!(stickers(&app).draft.is_none());
    assert_eq!(stickers(&app).stickers.len(), 3);

    // Another's sticker isn't hers to edit or delete; her own is.
    app.dispatch(Action::Stickers(StickerInput::Edit("5".into())));
    assert!(stickers(&app).draft.is_none());
    assert!(
        sticker_asked(app.dispatch(Action::Stickers(StickerInput::Delete("5".into())))).is_none()
    );
    app.dispatch(Action::Stickers(StickerInput::Edit("6".into())));
    assert_eq!(stickers(&app).draft.as_ref().unwrap().form.name, "sticker6");
    app.dispatch(Action::Stickers(StickerInput::Name("renamed".into())));
    let renamed = StickerForm {
        name: "renamed".into(),
        tags: "smile".into(),
        description: String::new(),
    };
    assert!(matches!(
        sticker_asked(app.dispatch(Action::Stickers(StickerInput::Save))),
        Some(StickerAction::Edit { id, form }) if id == "6" && form == renamed
    ));
    app.apply(Event::StickersChanged {
        server: SERVER.into(),
        form: true,
        result: Err("Invalid Asset".into()),
        stickers: None,
    });
    let draft = stickers(&app).draft.clone().unwrap();
    assert_eq!(draft.error.as_deref(), Some("Invalid Asset"));
    assert!(!draft.saving);
}

#[test]
fn stickers_changed_elsewhere_keep_who_uploaded_them() {
    let mut app = granting(permission::MANAGE_GUILD_EXPRESSIONS);
    open(
        &mut app,
        SettingsSection::Stickers,
        ServerSettingsPage::Stickers {
            stickers: vec![sticker("5", "2")],
            settings: settings(0, &[]),
        },
    );
    // GUILD_STICKERS_UPDATE doesn't say who uploaded them.
    let bare = |id| ServerSticker {
        user: None,
        user_id: None,
        ..sticker(id, "2")
    };
    app.apply(Event::ServerStickers {
        server: SERVER.into(),
        stickers: vec![bare("5"), bare("6")],
    });
    let page = stickers(&app);
    assert_eq!(page.stickers.len(), 2);
    assert_eq!(page.stickers[0].user_id.as_deref(), Some("2"));
    assert!(page.stickers[0].user.is_some() && page.stickers[1].user.is_none());
}
