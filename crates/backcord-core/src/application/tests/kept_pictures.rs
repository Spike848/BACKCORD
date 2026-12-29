//! Which pictures stay in memory and which are let go.

use super::*;

#[test]
fn custom_emoji_are_requested_only_for_nearby_messages_and_stale_views_are_ignored() {
    let asked = |effects: Vec<Effect>| -> Vec<String> {
        effects
            .into_iter()
            .flat_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Pictures(urls))) => urls,
                _ => vec![],
            })
            .collect()
    };
    let mut app = connected();
    let messages: Vec<_> = (0..100)
        .map(|index| ChatMessage {
            emoji: vec![chat::CustomEmoji {
                picture: format!("emoji/{index}"),
                text: ":test:".into(),
                id: index.to_string(),
                animated: false,
                usable: true,
            }],
            ..message(&format!("e:${index}"), false)
        })
        .collect();
    assert!(
        asked(app.apply(Event::Timeline {
            room: "dm".into(),
            messages: timeline(messages)
        }))
        .is_empty()
    );
    let view = |room: &str, from, until| Action::VisibleMessages {
        room: room.into(),
        items: (from..until).map(|index| format!("e:${index}")).collect(),
        at_end: false,
    };
    assert_eq!(asked(app.dispatch(view("dm", 90, 100))).len(), 10);
    assert!(asked(app.dispatch(view("dm", 90, 100))).is_empty());
    assert!(app.dispatch(view("old-room", 0, 10)).is_empty());
    assert_eq!(asked(app.dispatch(view("dm", 0, 10))).len(), 10);
    assert!(asked(app.dispatch(Action::SetDraft("Hi".into()))).is_empty());
}

/// Stepping through an album goes round, so at its first picture the last is
/// as near as the second; and an album no longer fills 96 MB.
#[test]
fn the_viewer_keeps_the_pictures_a_step_away_and_few_others() {
    let picture = |megabytes: usize| {
        Ok(Arc::new(Picture {
            rgba: chat::Pixels::new(1, 1, vec![0; megabytes * 1024 * 1024]),
            ..Default::default()
        }))
    };
    let kept = |viewer: &Viewer| {
        let mut kept: Vec<usize> = viewer.pictures.keys().copied().collect();
        kept.sort_unstable();
        kept
    };
    let mut viewer = Viewer::default();
    for index in [5, 4, 3, 2, 1, 9, 0] {
        viewer.keep(index, 10, picture(12));
    }
    assert_eq!(kept(&viewer), [0, 1, 2, 3, 9], "48 MB beside the one shown");
    // On a sharp display two are more than that, and stay.
    let mut viewer = Viewer::default();
    for index in [0, 5, 1, 9] {
        viewer.keep(index, 10, picture(30));
    }
    assert_eq!(kept(&viewer), [0, 1, 9]);
}

#[test]
fn closed_channels_keep_metadata_without_pinning_previews() {
    let picture = Arc::new(Picture::default());
    let with_picture = |index: usize| ChatMessage {
        attachments: vec![crate::chat::Attachment {
            name: "a.png".into(),
            size: None,
            image: true,
            dimensions: None,
            preview: Some(picture.clone()),
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: crate::chat::Placement::Message,
            gif: None,
            spoiler: false,
            video: false,
            url: None,
            description: None,
            ..Default::default()
        }],
        ..message(&format!("e:${index}"), false)
    };
    let rows: Vec<_> = (0..discord::KEPT_MESSAGES + 50)
        .map(|id| Arc::new(with_picture(id)))
        .collect();
    let kept = shelved(&rows);
    assert_eq!(kept.len(), discord::KEPT_MESSAGES);
    assert_eq!(kept[0].id, "e:$50", "the oldest went");
    let previews: Vec<bool> = kept
        .iter()
        .map(|message| message.attachments[0].preview.is_some())
        .collect();
    assert!(
        previews.iter().all(|shown| !shown),
        "remembered UI metadata does not pin decoded previews"
    );
    let plain = [Arc::new(message("e:$plain", false))];
    assert!(
        Arc::ptr_eq(&shelved(&plain)[0], &plain[0]),
        "rows without previews aren't copied"
    );
}

#[test]
fn pictures_off_screen_go_once_many_have_arrived() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            avatar: Some("ann.png".into()),
            ..message("e:$ann", false)
        }]),
    });
    let arrive = |app: &mut Application, url: String| {
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    };
    arrive(&mut app, "ann.png".into());
    // The emoji picker asks for a server's custom emoji all at once.
    let emoji = "https://cdn.discordapp.com/emojis/5.png?size=64";
    app.requested_pictures.insert(emoji.into());
    arrive(&mut app, emoji.into());
    // The last of these is one more than are kept, the emoji aside.
    for index in 0..KEPT_PICTURES {
        app.requested_pictures.insert(format!("{index}.png"));
        arrive(&mut app, format!("{index}.png"));
    }
    assert_eq!(
        app.state.pictures.len(),
        2,
        "all but the one on screen and the custom emoji went"
    );
    assert!(app.state.pictures.contains_key("ann.png"));
    assert!(app.state.pictures.contains_key(emoji));
    assert!(app.requested_pictures.contains(emoji));
    assert!(
        !app.requested_pictures.contains("1.png"),
        "asked for again when shown"
    );
    assert_eq!(app.state.picture_changes, KEPT_PICTURES as u64 + 2);
}

#[test]
fn decorations_and_nameplates_stay_while_their_people_show() {
    let mut app = connected();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            avatar: Some("ann.png".into()),
            decoration: Some("ring.png".into()),
            ..message("e:$ann", false)
        }]),
    });
    app.state.members = Some(Ok(Arc::new(vec![ChatMember {
        bot: false,
        decoration: Some("bobs-ring.png".into()),
        nameplate: Some(crate::chat::Nameplate {
            picture: "plate.png".into(),
            colors: Some([0x730bc8, 0x972fed]),
        }),
        ..member("@bob", "Bob")
    }])));
    for url in ["ring.png", "bobs-ring.png", "plate.png"]
        .into_iter()
        .map(String::from)
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    for shown in ["ring.png", "bobs-ring.png", "plate.png"] {
        assert!(app.state.pictures.contains_key(shown), "{shown} stays");
    }
    assert!(!app.state.pictures.contains_key("0.png"));
}

#[test]
fn the_invite_dialogs_people_keep_their_avatars_as_others_come() {
    let mut app = connected();
    app.state.invite = Some(InviteDialog {
        people: vec![InvitePerson {
            id: "3".into(),
            name: "Cara".into(),
            avatar: Some("cara.png".into()),
            friend: true,
            ..InvitePerson::default()
        }],
        ..InviteDialog::default()
    });
    for url in std::iter::once("cara.png".to_owned())
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(
        app.state.pictures.contains_key("cara.png"),
        "or it blinks, let go and asked for again"
    );
    assert!(!app.state.pictures.contains_key("0.png"));
}

#[test]
fn hidden_nameplates_are_not_kept_with_the_pictures_on_screen() {
    let mut app = connected();
    app.state.members = Some(Ok(Arc::new(vec![ChatMember {
        decoration: Some("bobs-ring.png".into()),
        nameplate: Some(crate::chat::Nameplate {
            picture: "plate.png".into(),
            colors: None,
        }),
        ..member("@bob", "Bob")
    }])));
    app.dispatch(Action::HideNameplates(true));
    for url in ["bobs-ring.png", "plate.png"]
        .into_iter()
        .map(String::from)
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(app.state.pictures.contains_key("bobs-ring.png"));
    assert!(!app.state.pictures.contains_key("plate.png"));
}

#[test]
fn profile_effects_are_kept_a_few_at_a_time_and_their_pictures_go_with_the_card() {
    use crate::chat::{EffectLayer, ProfileEffect};
    let effect = |sku: &str| {
        Arc::new(ProfileEffect {
            sku: sku.into(),
            still: Some(format!("{sku}-still.png#effect")),
            layers: vec![EffectLayer {
                src: format!("{sku}-layer.png#effect"),
                x: 0,
                y: 0,
                start: 0,
                duration: 1000,
                looped: false,
                loop_delay: 0,
            }],
        })
    };
    let mut app = connected();
    // Effects play only once the profile switch lets them.
    app.dispatch(Action::SetCosmetics(Cosmetics {
        effects: true,
        ..Cosmetics::default()
    }));
    for sku in 0..10 {
        app.apply(Event::ProfileEffect(effect(&sku.to_string())));
    }
    let kept: Vec<_> = app
        .state
        .profile_effects
        .iter()
        .map(|e| e.sku.as_str())
        .collect();
    assert_eq!(
        kept,
        ["2", "3", "4", "5", "6", "7", "8", "9"],
        "the last eight"
    );
    // The same one again replaces it rather than adding another.
    app.apply(Event::ProfileEffect(effect("5")));
    assert_eq!(app.state.profile_effects.len(), 8);
    assert_eq!(app.state.profile_effects.last().unwrap().sku, "5");
    // Open on a profile naming effect 9, only its still picture is asked for.
    app.state.profile = Some(Arc::new(ProfileView {
        profile: Profile {
            id: "1".into(),
            effect: Some("9".into()),
            theme: None,
            ..Default::default()
        },
        large: false,
        loading: false,
        kept: false,
        note: None,
        ..Default::default()
    }));
    app.dispatch(Action::CloseAside);
    assert!(app.requested_pictures.contains("9-still.png#effect"));
    assert!(!app.requested_pictures.contains("9-layer.png#effect"));
    // Its pictures stay as others arrive, even past the trim.
    for url in ["9-still.png#effect", "9-layer.png#effect"]
        .into_iter()
        .map(String::from)
        .chain((0..=KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    for shown in ["9-still.png#effect", "9-layer.png#effect"] {
        assert!(app.state.pictures.contains_key(shown), "{shown} stays");
    }
    assert!(!app.state.pictures.contains_key("0.png"));
    // The card closing takes them, though the trim is far off, and opening it
    // again asks for them again.
    let changes = app.state.picture_changes;
    app.dispatch(Action::CloseProfile);
    for gone in ["9-still.png#effect", "9-layer.png#effect"] {
        assert!(!app.state.pictures.contains_key(gone), "{gone} goes");
        assert!(!app.requested_pictures.contains(gone), "{gone} goes");
    }
    assert!(
        app.state.picture_changes > changes,
        "the window lets go too"
    );
    assert!(app.effect_pictures.is_empty());
}

#[test]
fn a_shop_cards_effect_layers_go_once_no_card_plays_them() {
    let mut app = connected();
    let layer = "https://x/a#effect-preview";
    app.apply(Event::Picture {
        url: layer.into(),
        picture: Arc::new(Picture::default()),
    });
    app.dispatch(Action::CloseAside);
    assert!(!app.state.pictures.contains_key(layer));
}

#[test]
fn the_open_servers_moving_banner_stays_while_it_shows() {
    let mut app = connected();
    let banner = "https://cdn.discordapp.com/banners/10/a_77.webp?size=600";
    let moving = "https://cdn.discordapp.com/banners/10/a_77.webp?size=600&animated=true";
    app.state.servers = vec![Arc::new(ChatServer {
        id: "discord:10".into(),
        name: "Test".into(),
        banner: Some(banner.into()),
        ..Default::default()
    })];
    app.state.navigation = Navigation::Server("discord:10".into());
    app.requested_pictures.insert(moving.into());
    app.apply(Event::Picture {
        url: moving.into(),
        picture: Arc::new(Picture::default()),
    });
    // No card is open; it stayed, rather than going at the next event and
    // being downloaded again, as it was every few seconds.
    app.dispatch(Action::CloseAside);
    app.dispatch(Action::CloseProfile);
    assert!(app.state.pictures.contains_key(moving));
    // Nor does a trim let it go.
    for url in (0..=2 * KEPT_PICTURES).map(|index| format!("{index}.png")) {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(app.state.pictures.contains_key(moving));
    // Another server opened lets it go.
    app.state.navigation = Navigation::DirectMessages;
    app.dispatch(Action::CloseAside);
    assert!(!app.state.pictures.contains_key(moving));
}

#[test]
fn a_cards_frame_and_moving_banner_go_with_it() {
    let mut app = connected();
    let layer = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/a/static";
    let banner = "https://cdn.discordapp.com/banners/1/a_77.webp?size=600";
    let moving = "https://cdn.discordapp.com/banners/1/a_77.webp?size=600&animated=true";
    app.state.profile = Some(Arc::new(ProfileView {
        profile: Profile {
            id: "1".into(),
            banner: Some(banner.into()),
            frame: Arc::from([crate::chat::ProfileFrameLayer {
                src: layer.into(),
                kind: "staple".into(),
                anchor: "top".into(),
                front: true,
            }]),
            theme: None,
            ..Default::default()
        },
        ..Default::default()
    }));
    for url in [layer, moving].into_iter().map(String::from) {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    // They stay while the card shows, and go as it closes, though the trim
    // is far off: each is about the card's size.
    app.dispatch(Action::CloseAside);
    for shown in [layer, moving] {
        assert!(app.state.pictures.contains_key(shown), "{shown} stays");
    }
    app.dispatch(Action::CloseProfile);
    for gone in [layer, moving] {
        assert!(!app.state.pictures.contains_key(gone), "{gone} goes");
        assert!(!app.requested_pictures.contains(gone), "{gone} goes");
    }
}

/// The moving banner of a server's own profile stays while its editor is
/// open: let go of, it never played there, and downloaded over and over.
#[test]
fn the_edited_profiles_own_moving_banner_stays_while_its_editor_is_open() {
    let mut app = connected();
    let banner = "https://cdn.discordapp.com/guilds/10/users/1/banners/a_77.webp?size=600";
    let moving = chat::moving_banner(banner).expect("it moves");
    app.state.profile_editor = Some(ProfileEditor {
        server: Some("discord:10".into()),
        profile: Some(chat::OwnProfile {
            banner: Some(banner.into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    app.requested_pictures.insert(moving.clone());
    app.apply(Event::Picture {
        url: moving.clone(),
        picture: Arc::new(Picture::default()),
    });
    app.dispatch(Action::CloseAside);
    assert!(app.state.pictures.contains_key(&moving), "it plays");
    app.state.profile_editor = None;
    app.dispatch(Action::CloseAside);
    assert!(!app.state.pictures.contains_key(&moving), "it goes with it");
}

/// The window's copies of the channels closed shrink with the Discord
/// side's: all but the last few keep only their newest messages.
#[test]
fn views_of_channels_closed_long_ago_keep_fewer_messages() {
    let messages: Vec<_> = (0..discord::KEPT_MESSAGES)
        .map(|index| Arc::new(message(&format!("e:${index}"), false)))
        .collect();
    let mut shown: Vec<Shown> = (0..=discord::FULL_CHANNELS)
        .map(|room| Shown {
            room: room.to_string(),
            messages: Arc::new(messages.clone()),
            members: None,
            readers: None,
        })
        .collect();
    age(&mut shown);
    assert_eq!(shown[0].messages.len(), discord::AGED_MESSAGES);
    assert_eq!(
        shown[0].messages.last().unwrap().item,
        messages.last().unwrap().item,
        "the newest stay"
    );
    assert!(
        shown[1..]
            .iter()
            .all(|view| view.messages.len() == discord::KEPT_MESSAGES)
    );
}

/// A picture of `bytes`, as its pixels take them.
fn heavy(bytes: usize) -> Arc<Picture> {
    Arc::new(Picture {
        rgba: chat::Pixels::new(1, 1, vec![0; bytes]),
        ..Picture::default()
    })
}

#[test]
fn a_few_large_pictures_go_as_many_small_ones_do() {
    let mut app = connected();
    let large = heavy(KEPT_PICTURE_BYTES / 8);
    let mut arrive = |url: String| {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: large.clone(),
        });
        app.state.pictures.len()
    };
    for index in 0..9 {
        assert_eq!(arrive(format!("{index}.png")), index + 1);
    }
    assert_eq!(arrive("9.png".into()), 0, "nothing shows them");
    assert_eq!(arrive("10.png".into()), 1, "and it counts anew");
}

/// The same picture come again and again takes its place once: those off
/// screen aren't let go of for it.
#[test]
fn a_picture_that_comes_again_counts_once() {
    let mut app = connected();
    for index in 0..20 {
        for url in ["still.png".to_owned(), "again.png".to_owned()] {
            if index > 0 && url == "still.png" {
                continue;
            }
            app.requested_pictures.insert(url.clone());
            app.apply(Event::Picture {
                url,
                picture: heavy(KEPT_PICTURE_BYTES / 8),
            });
        }
    }
    assert_eq!(app.state.pictures.len(), 2);
    assert_eq!(app.picture_bytes, KEPT_PICTURE_BYTES / 4);
    assert!(!app.pictures_crowded(0));
}

#[test]
fn custom_emoji_scrolled_past_are_crowded_by_their_bytes() {
    let mut app = connected();
    let picture = heavy(KEPT_EMOJI_BYTES / 4);
    let arrive = |app: &mut Application, index: usize| {
        let url = format!("https://cdn.discordapp.com/emojis/{index}.png");
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: picture.clone(),
        });
    };
    for index in 0..4 {
        arrive(&mut app, index);
    }
    assert!(!app.emoji_crowded());
    arrive(&mut app, 4);
    assert!(app.emoji_crowded());
    let shown: Vec<String> = (0..4)
        .map(|index| format!("https://cdn.discordapp.com/emojis/{index}.png"))
        .collect();
    app.dispatch(Action::KeepEmojiPictures(shown));
    assert_eq!(app.state.pictures.len(), 4);
    assert!(!app.emoji_crowded());
    // As much as what's on screen takes doesn't count against it.
    for index in 5..9 {
        arrive(&mut app, index);
    }
    assert!(!app.emoji_crowded());
    arrive(&mut app, 9);
    assert!(app.emoji_crowded());
}

#[test]
fn what_the_window_says_it_shows_stays() {
    let mut app = connected();
    let picture = |url: &str| Event::Picture {
        url: url.into(),
        picture: Arc::new(Picture::default()),
    };
    assert!(!app.pictures_crowded(KEPT_PICTURES));
    assert!(app.pictures_crowded(KEPT_PICTURES + 1));
    app.window_shows(vec!["decoration.png".into()]);
    for url in ["decoration.png".to_owned(), "gone.png".to_owned()]
        .into_iter()
        .chain((0..KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(picture(&url));
    }
    assert!(app.state.pictures.contains_key("decoration.png"));
    assert!(
        app.picture_requested("decoration.png"),
        "not asked for again"
    );
    assert!(!app.state.pictures.contains_key("gone.png"));
}

/// The window gone to the tray, only what it showed waits for it.
#[test]
fn pictures_off_screen_go_as_the_window_does() {
    let mut app = connected();
    let emoji = "https://cdn.discordapp.com/emojis/5.png?size=64";
    for url in ["shown.png", "scrolled-past.png", emoji] {
        app.requested_pictures.insert(url.into());
        app.apply(Event::Picture {
            url: url.into(),
            picture: heavy(64),
        });
    }
    assert_eq!(app.state.pictures.len(), 3, "few enough to stay");
    let changes = app.state.picture_changes;
    app.window_went(vec!["shown.png".into()]);
    assert!(app.state.pictures.contains_key("shown.png"));
    assert!(app.state.pictures.contains_key(emoji));
    assert!(!app.state.pictures.contains_key("scrolled-past.png"));
    assert!(
        !app.picture_requested("scrolled-past.png"),
        "asked for again"
    );
    assert_eq!(app.state.picture_changes, changes + 1);
    app.window_went(vec!["shown.png".into()]);
    assert_eq!(app.state.picture_changes, changes + 1, "nothing went");
}

#[test]
fn the_selected_dms_nameplate_stays_and_the_others_go() {
    let mut app = connected();
    let selected = app.state.selected.clone().unwrap();
    let plate = |picture: &str| {
        Some(Arc::new(chat::Nameplate {
            picture: picture.into(),
            colors: None,
        }))
    };
    let dm = |id: &str, picture: &str| {
        let room = app.state.rooms[0].clone();
        Arc::new(ChatRoom {
            id: id.into(),
            nameplate: plate(picture),
            ..(*room).clone()
        })
    };
    let rooms = vec![dm(&selected, "shown.png"), dm("other", "other.png")];
    app.state.rooms = rooms;
    for url in ["shown.png", "other.png"]
        .into_iter()
        .map(String::from)
        .chain((0..KEPT_PICTURES).map(|index| format!("{index}.png")))
    {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(app.state.pictures.contains_key("shown.png"));
    assert!(!app.state.pictures.contains_key("other.png"));
}

#[test]
fn server_tag_badges_on_screen_stay_with_the_avatars() {
    let mut app = connected();
    let badge = "https://cdn.discordapp.com/clan-badges/10/abc.png?size=32";
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(vec![ChatMessage {
            tag: Some(chat::ServerTag {
                text: "CODE".into(),
                badge: Some(badge.into()),
                guild: std::num::NonZeroU64::new(10),
            }),
            ..message("e:$ann", false)
        }]),
    });
    for url in std::iter::once(badge.to_owned()).chain((0..KEPT_PICTURES).map(|i| i.to_string())) {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(app.state.pictures.contains_key(badge));
    assert_eq!(app.state.pictures.len(), 1, "the rest went");
}

#[test]
fn avatars_stay_only_near_the_rows_on_screen() {
    let mut app = connected();
    // A busy channel followed for a while: each message someone else's.
    let messages: Vec<_> = (0..300)
        .map(|index| ChatMessage {
            avatar: Some(format!("{index}.png")),
            ..message(&format!("e:${index}"), false)
        })
        .collect();
    app.apply(Event::Timeline {
        room: "dm".into(),
        messages: timeline(messages),
    });
    app.dispatch(Action::VisibleMessages {
        room: "dm".into(),
        items: (280..290).map(|index| format!("e:${index}")).collect(),
        at_end: false,
    });
    for index in 0..=KEPT_PICTURES {
        app.requested_pictures.insert(format!("{index}.png"));
        app.apply(Event::Picture {
            url: format!("{index}.png"),
            picture: Arc::new(Picture::default()),
        });
    }
    let kept = |index: usize| app.state.pictures.contains_key(&format!("{index}.png"));
    assert!(kept(280) && kept(289), "those on screen stay");
    assert!(kept(250) && kept(299), "as do those a short scroll away");
    assert!(!kept(249) && !kept(0), "the rest of the timeline's go");
    assert_eq!(app.state.pictures.len(), 50);
}

#[test]
fn custom_emoji_kept_do_not_let_other_pictures_pile_up() {
    let mut app = connected();
    let mut arrive = |url: String| {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    };
    // A few servers' emoji, as the picker asks for them.
    for index in 0..2 * KEPT_PICTURES {
        arrive(format!("https://cdn.discordapp.com/emojis/{index}.png"));
    }
    for index in 0..=KEPT_PICTURES {
        arrive(format!("{index}.png"));
    }
    assert_eq!(
        app.state.pictures.len(),
        2 * KEPT_PICTURES,
        "only the emoji stay"
    );
}

#[test]
fn a_closed_picker_lets_go_of_every_emoji_but_those_on_screen() {
    let mut app = connected();
    let shown = "https://cdn.discordapp.com/emojis/1.png".to_owned();
    let mut message = ChatMessage {
        item: "m1".into(),
        ..Default::default()
    };
    message.emoji.push(backcord_core_emoji(&shown));
    app.state.messages = Arc::new(vec![Arc::new(message)]);
    let arrive = |app: &mut Application, url: String| {
        app.requested_pictures.insert(url.clone());
        app.apply(Event::Picture {
            url,
            picture: Arc::new(Picture::default()),
        });
    };
    arrive(&mut app, shown.clone());
    // A handful, far fewer than a large account has.
    for index in 2..12 {
        arrive(
            &mut app,
            format!("https://cdn.discordapp.com/emojis/{index}.png"),
        );
    }
    arrive(&mut app, "avatar.png".into());
    app.dispatch(Action::UnloadEmojiPictures);
    let mut kept: Vec<&str> = app.state.pictures.keys().map(String::as_str).collect();
    kept.sort_unstable();
    assert_eq!(kept, ["avatar.png", shown.as_str()]);
    // The next look asks for those it let go of again.
    assert!(
        !app.requested_pictures
            .contains("https://cdn.discordapp.com/emojis/2.png")
    );
    assert!(app.requested_pictures.contains(&shown));
}

/// A stage of thousands had every listener's avatar asked for at once, the
/// window naming only those near its view.
#[test]
fn a_stages_crowd_isnt_asked_for_whole() {
    use crate::application::picture_wants::CALL_PICTURES;
    let mut app = connected();
    let person = |index: usize| voice::Participant {
        id: index.to_string(),
        user: format!("Person {index}"),
        person: index.to_string(),
        local: index == 0,
        muted: false,
        deafened: false,
        server_muted: false,
        server_deafened: false,
        speaking: false.into(),
        connected: true,
        problem: None,
        streaming: false,
        video: None,
        avatar: Some(format!("call-{index}.png")),
        decoration: None,
        audience: index > 0,
        requested_to_speak: None,
    };
    app.apply(Event::Voice(voice::State {
        phase: voice::Phase::Connected,
        room: Some("lounge".into()),
        participants: (0..2000).map(person).collect(),
        ..Default::default()
    }));
    assert!(app.picture_requested("call-0.png"));
    assert!(app.picture_requested(&format!("call-{}.png", CALL_PICTURES - 1)));
    assert!(!app.picture_requested(&format!("call-{CALL_PICTURES}.png")));

    // Those listed under a voice channel, too.
    let rooms = &mut app.state.rooms;
    let lounge = rooms.iter_mut().find(|room| room.id == "lounge").unwrap();
    Arc::make_mut(lounge).people = (0..2000)
        .map(|index| chat::VoicePerson {
            id: index.to_string(),
            avatar: Some(format!("listed-{index}.png")),
            ..Default::default()
        })
        .collect();
    let listed = pictures_on_screen(&app.state, &[], false, true)
        .filter(|url| url.starts_with("listed-"))
        .count();
    assert!(listed <= CALL_PICTURES, "{listed}");
}

#[test]
fn emoji_the_picker_let_go_of_are_called_off_and_not_kept_if_they_come() {
    let mut app = connected();
    let near = "https://cdn.discordapp.com/emojis/1.png".to_owned();
    let far = "https://cdn.discordapp.com/emojis/2.png".to_owned();
    let asked = app.dispatch(Action::LoadPicturesFirst(vec![near.clone(), far.clone()]));
    assert_eq!(asked.len(), 1);
    // The picker scrolled on: the far one, not come yet, is called off.
    let effects = app.dispatch(Action::KeepEmojiPictures(vec![near.clone()]));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CancelPictures(urls)))]
            if *urls == [far.clone()]
    ));
    // It comes all the same, and isn't kept; the near one is.
    for url in [&far, &near] {
        app.apply(Event::Picture {
            url: url.clone(),
            picture: Arc::new(Picture::default()),
        });
    }
    assert!(!app.state.pictures.contains_key(&far));
    assert!(app.state.pictures.contains_key(&near));
    // Asked for again, it is kept when it comes.
    app.dispatch(Action::LoadPicturesFirst(vec![far.clone()]));
    app.apply(Event::Picture {
        url: far.clone(),
        picture: Arc::new(Picture::default()),
    });
    assert!(app.state.pictures.contains_key(&far));
}

#[test]
fn animation_pins_cover_viewport_emoji_not_every_loaded_message() {
    let mut app = connected();
    app.state.messages = Arc::new(
        (0..100)
            .map(|index| {
                Arc::new(ChatMessage {
                    item: format!("m{index}"),
                    emoji: vec![backcord_core_emoji(&format!("emoji-{index}.gif"))],
                    ..Default::default()
                })
            })
            .collect(),
    );
    assert_eq!(
        app.visible_message_emoji().count(),
        0,
        "no viewport has been reported yet"
    );
    app.visible_messages = vec!["m40".into(), "m42".into()];
    let pictures: Vec<&str> = app
        .visible_message_emoji()
        .map(|emoji| emoji.picture.as_str())
        .collect();
    assert_eq!(pictures, ["emoji-40.gif", "emoji-41.gif", "emoji-42.gif"]);
    app.visible_messages = vec!["m90".into()];
    assert_eq!(app.visible_message_emoji().count(), 1);
    app.visible_messages.clear();
    assert_eq!(app.visible_message_emoji().count(), 0);

    // Reply quotes in view also keep their custom emoji pinned.
    app.state.messages = Arc::new(vec![Arc::new(ChatMessage {
        item: "reply-row".into(),
        reply: Some(crate::chat::Reply {
            author: "desu".into(),
            body: ":AMkiss:".into(),
            emoji: vec![backcord_core_emoji("reply-emoji.png")],
            ..Default::default()
        }),
        ..Default::default()
    })]);
    app.visible_messages = vec!["reply-row".into()];
    let reply_pictures: Vec<&str> = app
        .visible_message_emoji()
        .map(|emoji| emoji.picture.as_str())
        .collect();
    assert_eq!(reply_pictures, ["reply-emoji.png"]);
}

fn backcord_core_emoji(picture: &str) -> crate::chat::CustomEmoji {
    crate::chat::CustomEmoji {
        text: ":one:".into(),
        id: "1".into(),
        animated: false,
        usable: true,
        picture: picture.into(),
    }
}
