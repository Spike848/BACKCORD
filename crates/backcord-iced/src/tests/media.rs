//! What a message shows large or plays: the picture viewer, and a voice
//! message's playing.

use std::{collections::HashMap, sync::Arc};

use backcord_core::{
    application::Viewer,
    chat::{Attachment, ChatMessage, Picture, Pixels, Placement},
};
use iced::keyboard::{self, key};

use super::{change, preview, shows};

/// The open room holding one message with a 40 by 30 picture, viewed.
fn viewing(app: &mut crate::app::App) {
    let picture = Arc::new(Picture {
        width: 40,
        height: 30,
        rgba: Pixels::new(40, 30, vec![128; 40 * 30 * 4]),
        ..Default::default()
    });
    change(app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "i0".into(),
            author: "Sam".into(),
            attachments: vec![Attachment {
                name: "a.png".into(),
                size: None,
                image: true,
                dimensions: Some((40, 30)),
                preview: Some(picture),
                preview_failed: false,
                placeholder: None,
                shown_size: None,
                placement: Placement::Message,
                gif: None,
                spoiler: false,
                video: false,
                url: None,
                description: None,
                ..Default::default()
            }],
            ..Default::default()
        })]);
        state.viewer = Some(Viewer {
            item: "i0".into(),
            index: 0,
            pictures: HashMap::new(),
        });
    });
}

#[test]
fn closing_the_viewer_lets_go_of_its_picture() {
    let (mut app, _folder) = preview();
    viewing(&mut app);
    assert!(app.viewer.size.is_some());
    assert!(shows(&app, "a.png"), "its name over it");
    let _ = app.update(crate::app::Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(app.client.state().viewer.is_none());
    assert!(app.viewer.size.is_none());
    assert!(!shows(&app, "a.png"), "and the viewer is gone");
}

#[test]
fn the_viewer_zooms_with_its_keys_buttons_wheel_and_a_click_and_pans() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    viewing(&mut app);
    let key = |app: &mut crate::app::App, character: &str| {
        let _ = app.update(Message::Key(
            keyboard::Key::Character(character.into()),
            keyboard::Modifiers::default(),
        ));
    };
    key(&mut app, "+");
    assert_eq!(app.viewer.zoom().0, 1.25);
    key(&mut app, "-");
    key(&mut app, "-");
    assert_eq!(app.viewer.zoom().0, 1.0, "never smaller than fitting");
    // A click zooms in where it was, and keeps that point under it.
    let _ = app.update(Message::Image(Event::ZoomClick(iced::Vector::new(
        10.0, 0.0,
    ))));
    let (level, pan) = app.viewer.zoom();
    assert_eq!(level, 2.0);
    assert!(pan.x <= 0.0, "{pan:?}");
    // The wheel zooms further; a drag moves it, held to its edges.
    let _ = app.update(Message::Image(Event::Wheel(3.0, iced::Vector::ZERO)));
    assert!(app.viewer.zoom().0 > 2.0);
    let _ = app.update(Message::Image(Event::Pan(iced::Vector::new(-5.0, 0.0))));
    assert_eq!(app.viewer.zoom().1, iced::Vector::new(-5.0, 0.0));
    key(&mut app, "0");
    assert_eq!(app.viewer.zoom(), (1.0, iced::Vector::ZERO));
    let _ = app.update(Message::Image(Event::ZoomIn));
    let _ = app.update(Message::Image(Event::Step(1)));
    assert_eq!(app.viewer.zoom().0, 1.0, "another picture starts fitted");
}

/// Zooming in draws the picture itself, larger; zooming back out shows the
/// fitted picture at once, the picture itself standing in, stretched, until
/// its copy at the fitted size is made again.
#[test]
fn the_viewer_zoomed_back_out_shows_its_picture_at_once() {
    use crate::app::Message;
    let (mut app, _folder) = preview();
    viewing(&mut app);
    let picture = Arc::new(Picture {
        width: 3000,
        height: 2000,
        rgba: Pixels::new(3000, 2000, vec![128; 3000 * 2000 * 4]),
        ..Default::default()
    });
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        let message = Arc::make_mut(&mut messages[0]);
        message.attachments[0].preview = Some(picture.clone());
        message.attachments[0].dimensions = Some((3000, 2000));
    });
    let drawn = |app: &crate::app::App| {
        drop(app.view());
        app.win.pictures.fitter.borrow().last_drawn(&picture, false)
    };
    let _ = drawn(&app);
    app.win.pictures.fitter.borrow_mut().make_asked(&picture);
    let fitted = drawn(&app).expect("its copy, fitted to the window");
    assert!(fitted.0 < 3000, "{fitted:?}");
    let key = |app: &mut crate::app::App, character: &str| {
        let _ = app.update(Message::Key(
            keyboard::Key::Character(character.into()),
            keyboard::Modifiers::default(),
        ));
    };
    key(&mut app, "+");
    assert_eq!(
        drawn(&app),
        Some((3000, 2000)),
        "zoomed, the picture itself"
    );
    key(&mut app, "0");
    assert_eq!(
        drawn(&app),
        Some((3000, 2000)),
        "back out, it stands in for the copy"
    );
    app.win.pictures.fitter.borrow_mut().make_asked(&picture);
    assert_eq!(drawn(&app), Some(fitted), "then the copy");
}

/// A GIF zoomed plays on, larger, from where it was; it used to stand still.
#[test]
fn a_gif_zoomed_in_the_viewer_plays_on() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    viewing(&mut app);
    let gif = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    );
    let gif = backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45);
    let gif = Arc::new(gif.expect("decoded"));
    let own = (Arc::as_ptr(&gif) as usize, gif.width, gif.height);
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        let message = Arc::make_mut(&mut messages[0]);
        message.attachments[0].preview = Some(gif.clone());
        message.attachments[0].dimensions = Some((600, 450));
    });
    let _ = app.update(Message::Image(Event::ZoomIn));
    assert!(app.viewer.zoom().0 > 1.0);
    drop(app.view());
    assert!(app.win.pictures.players.shown().contains(&own), "it plays");
    // Animations off, its still.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    drop(app.view());
    assert!(!app.win.pictures.players.shown().contains(&own));
}

/// Image Colour Picker copies the colour of the frame a GIF shows as it's
/// clicked, fitted or zoomed; it used to read its first frame.
#[test]
fn the_colour_picked_of_a_gif_is_the_one_showing() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    viewing(&mut app);
    let gif = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    );
    let gif = backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45);
    let gif = Arc::new(gif.expect("decoded"));
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        let message = Arc::make_mut(&mut messages[0]);
        message.attachments[0].preview = Some(gif.clone());
        message.attachments[0].dimensions = Some((600, 450));
    });
    let _ = app.update(Message::Image(Event::SmallToolsPick));
    for zoomed in [false, true] {
        if zoomed {
            let _ = app.update(Message::Image(Event::ZoomIn));
        }
        assert_eq!(app.viewer.zoom().0 > 1.0, zoomed);
        drop(app.view());
        let showing = app.viewer.showing().expect("it plays");
        assert!(showing.is(&gif));
        for colour in [[1, 2, 253], [4, 200, 6]] {
            let [r, g, b] = colour;
            let mut pixels = vec![r, g, b, 255];
            crate::paint::to_native(&mut pixels);
            let frame = iced::advanced::image::Handle::from_rgba(1, 1, pixels);
            app.win.pictures.players.put(&showing, frame);
            let at = iced::Vector::new(3.0, 3.0);
            let _ = app.update(Message::Image(Event::ZoomClick(at)));
            assert_eq!(app.viewer.small_tools_pick.picked, Some(colour));
        }
        let shown = app.win.pictures.players.shown();
        assert!(shown.iter().any(|key| key.0 == Arc::as_ptr(&gif) as usize));
    }
    // Animations off, its still is what's read.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    drop(app.view());
    assert!(app.viewer.showing().is_none());
}

#[test]
fn the_viewer_closes_when_its_message_goes_and_gives_the_keys_back() {
    let (mut app, _folder) = preview();
    viewing(&mut app);
    assert!(shows(&app, "a.png"));
    // A busy channel lets the message go.
    change(&mut app, |state| state.messages = Arc::new(Vec::new()));
    assert!(
        app.client.state().viewer.is_none(),
        "closed, its picture let go"
    );
    assert!(app.viewer.size.is_none());
}

#[test]
fn a_voice_messages_volume_opens_over_its_mute_and_the_wheel_turns_it() {
    use crate::playback::Event;
    let (mut app, _folder) = preview();
    let volume = |app: &crate::app::App| app.client.state().voice_tuning.volume;
    assert!((volume(&app) - 1.0).abs() < 0.001);
    let _ = crate::playback::voice_event(&mut app, Event::Turn(-1.0));
    assert!((volume(&app) - 0.95).abs() < 0.001, "{}", volume(&app));
    let _ = crate::playback::voice_event(&mut app, Event::Volume(0.3));
    assert!((volume(&app) - 0.3).abs() < 0.001);
    // The button and the slider over it overlap: it stays open until the
    // pointer has left both.
    let _ = crate::playback::voice_event(&mut app, Event::VolumeHover("v".into(), true));
    let _ = crate::playback::voice_event(&mut app, Event::VolumeHover("v".into(), true));
    let _ = crate::playback::voice_event(&mut app, Event::VolumeHover("v".into(), false));
    assert!(app.playback.voice_volume.is_some());
    let _ = crate::playback::voice_event(&mut app, Event::VolumeHover("v".into(), false));
    assert!(app.playback.voice_volume.is_none());
}

/// A sound file's card has the speaker at its end, shared with the voice
/// messages: it mutes, shows how loud they play, and what it's set to is
/// kept for the next start.
#[test]
fn a_sound_files_card_mutes_and_its_volume_is_kept_for_the_next_start() {
    use crate::pictures::Icon;
    use crate::{
        app::Message,
        playback::{Event, speaker},
    };
    let (mut app, folder) = preview();
    let mut song = picture_at("song.mp3", 0, Placement::Message, false);
    (song.image, song.dimensions, song.size) = (false, None, Some(2048));
    only(
        &mut app,
        ChatMessage {
            attachments: vec![song],
            ..Default::default()
        },
    );
    // Along the card's middle, past its name: the speaker before Save.
    let name = bounds_of(&app, "song.mp3");
    let y = name.y + name.height;
    let mutes = (0..60).any(|step| {
        let at = iced::Point::new(name.x + step as f32 * 8.0, y);
        clicked(&app, at, iced::mouse::Button::Left)
            .iter()
            .any(|message| matches!(message, Message::Voice(Event::Mute(true))))
    });
    assert!(mutes, "the card's speaker mutes it");
    let tuning = |app: &crate::app::App| app.client.state().voice_tuning;
    let _ = crate::playback::voice_event(&mut app, Event::Volume(0.3));
    assert!((tuning(&app).volume - 0.3).abs() < 0.001);
    assert_eq!(
        speaker(tuning(&app).muted, tuning(&app).volume),
        Icon::VolumeLow
    );
    let _ = crate::playback::voice_event(&mut app, Event::Mute(true));
    assert_eq!(
        speaker(tuning(&app).muted, tuning(&app).volume),
        Icon::VolumeOff
    );
    assert_eq!(speaker(false, 0.8), Icon::Volume);
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!((kept.audio_volume, kept.audio_muted), (Some(0.3), true));
    // The next start plays them as they were left.
    drop(app);
    let app = super::start(&folder, true);
    assert!(tuning(&app).muted);
    assert!((tuning(&app).volume - 0.3).abs() < 0.001);
}

/// A picture placed `placement`, `side` px square, at example.com.
fn picture_at(name: &str, side: u32, placement: Placement, spoiler: bool) -> Attachment {
    Attachment {
        name: name.into(),
        size: None,
        image: true,
        dimensions: Some((side, side)),
        preview: None,
        preview_failed: false,
        placeholder: None,
        shown_size: None,
        placement,
        gif: None,
        spoiler,
        video: false,
        url: Some(format!("https://example.com/{name}").into()),
        description: None,
        ..Default::default()
    }
}

/// A picture with a description shows Discord's ALT mark; one without
/// doesn't.
#[test]
fn a_described_picture_shows_its_alt_mark() {
    let (mut app, _folder) = preview();
    only(
        &mut app,
        ChatMessage {
            attachments: vec![picture_at("cat.png", 64, Placement::Message, false)],
            ..Default::default()
        },
    );
    assert!(!shows(&app, "ALT"));
    only(
        &mut app,
        ChatMessage {
            attachments: vec![Attachment {
                description: Some("A cat asleep".into()),
                ..picture_at("cat.png", 64, Placement::Message, false)
            }],
            ..Default::default()
        },
    );
    assert!(shows(&app, "ALT"));
}

/// The open room holding `message` alone, as item `i0` by Sam.
fn only(app: &mut crate::app::App, message: ChatMessage) {
    change(app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "i0".into(),
            author: "Sam".into(),
            ..message
        })]);
    });
}

/// What a click with `button` at `at` sends, not yet applied.
fn clicked(
    app: &crate::app::App,
    at: iced::Point,
    button: iced::mouse::Button,
) -> Vec<crate::app::Message> {
    use iced::{Event, mouse};
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.point_at(at);
    ui.simulate([
        Event::Mouse(mouse::Event::ButtonPressed(button)),
        Event::Mouse(mouse::Event::ButtonReleased(button)),
    ]);
    ui.into_messages().collect()
}

/// The bounds of the text in view reading `text`.
fn bounds_of(app: &crate::app::App, text: &str) -> iced::Rectangle {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let found = ui
        .find(text)
        .unwrap_or_else(|_| panic!("{text:?} isn't there"));
    found.visible_bounds().expect("in view")
}

fn apply(app: &mut crate::app::App, messages: Vec<crate::app::Message>) {
    for message in messages {
        let _ = app.update(message);
    }
}

/// A spoiler beside a card's text: a click uncovers it, the next shows
/// it large, and a right click opens the message's menu with its rows.
fn a_thumbnail_uncovers_opens_and_has_its_menu(message: ChatMessage) {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    only(&mut app, message);
    let at = bounds_of(&app, "SPOILER").center();
    let uncovered = clicked(&app, at, iced::mouse::Button::Left);
    apply(&mut app, uncovered);
    assert!(!shows(&app, "SPOILER"), "uncovered");
    let opened = clicked(&app, at, iced::mouse::Button::Left);
    assert!(
        opened
            .iter()
            .any(|message| matches!(message, Message::Image(Event::Open(item, 0)) if item == "i0")),
        "shown large"
    );
    let menu = clicked(&app, at, iced::mouse::Button::Right);
    apply(&mut app, menu);
    let menu = app.win.menu.as_ref().expect("the message's menu");
    assert!(menu.rows.iter().any(|row| row.label == "Copy Link"));
    assert!(menu.rows.iter().any(|row| row.label == "Open Link"));
}

#[test]
fn a_link_previews_thumbnail_uncovers_opens_and_has_its_menu() {
    a_thumbnail_uncovers_opens_and_has_its_menu(ChatMessage {
        body: "Look".into(),
        embeds: vec![backcord_core::chat::Embed {
            title: "A page".into(),
            url: "https://example.com/page".into(),
            ..Default::default()
        }],
        attachments: vec![picture_at("t.png", 80, Placement::Thumbnail(0), true)],
        ..Default::default()
    });
}

#[test]
fn an_app_cards_thumbnail_uncovers_opens_and_has_its_menu() {
    use backcord_core::chat::{Beside, Card, CardRow};
    a_thumbnail_uncovers_opens_and_has_its_menu(ChatMessage {
        bot: true,
        cards: vec![Card {
            framed: true,
            spoiler: false,
            color: None,
            rows: vec![CardRow::Text {
                mentions: Vec::new(),
                text: "Today's map".into(),
                beside: Some(Beside::Thumbnail(0)),
            }],
        }],
        attachments: vec![picture_at("t.png", 85, Placement::Component(0), true)],
        ..Default::default()
    });
}

#[test]
fn a_spoiler_container_hides_whole_until_clicked() {
    use backcord_core::chat::{Beside, Card, CardRow};
    let (mut app, _folder) = preview();
    let message = ChatMessage {
        bot: true,
        cards: vec![Card {
            framed: true,
            spoiler: true,
            color: None,
            rows: vec![CardRow::Text {
                mentions: Vec::new(),
                text: "Today's map".into(),
                beside: Some(Beside::Thumbnail(0)),
            }],
        }],
        attachments: vec![picture_at("t.png", 85, Placement::Component(0), true)],
        ..Default::default()
    };
    only(&mut app, message);
    assert!(!shows(&app, "Today's map"), "its text too");
    let at = bounds_of(&app, "SPOILER").center();
    let uncovered = clicked(&app, at, iced::mouse::Button::Left);
    apply(&mut app, uncovered);
    assert!(shows(&app, "Today's map"));
    assert!(
        !shows(&app, "SPOILER"),
        "one click shows its picture as well"
    );
}

#[test]
fn a_video_links_poster_opens_the_videos_page() {
    use crate::app::Message;
    let (mut app, _folder) = preview();
    let page = "https://video.example.com/watch?v=1";
    let mut poster = picture_at("poster.jpg", 200, Placement::Embed(0), true);
    poster.image = false;
    poster.preview = Some(Arc::new(Picture {
        width: 200,
        height: 200,
        rgba: Pixels::new(200, 200, vec![128; 200 * 200 * 4]),
        ..Default::default()
    }));
    only(
        &mut app,
        ChatMessage {
            body: "Look".into(),
            embeds: vec![backcord_core::chat::Embed {
                title: "A video".into(),
                url: page.into(),
                video: true,
                ..Default::default()
            }],
            attachments: vec![poster],
            ..Default::default()
        },
    );
    let at = bounds_of(&app, "SPOILER").center();
    let uncovered = clicked(&app, at, iced::mouse::Button::Left);
    apply(&mut app, uncovered);
    let opened = clicked(&app, at, iced::mouse::Button::Left);
    assert!(
        opened
            .iter()
            .any(|message| matches!(message, Message::Link(link, _) if link == page)),
        "its page"
    );
}

/// The open room holding Sam's message with a card of `page`'s video,
/// whose 200 px poster is uncovered; the poster's middle.
fn a_video_card(app: &mut crate::app::App, page: &str, body: &str) -> iced::Point {
    let mut poster = picture_at("hqdefault.jpg", 200, Placement::Embed(0), true);
    poster.image = false;
    poster.preview = Some(Arc::new(Picture {
        width: 200,
        height: 200,
        rgba: Pixels::new(200, 200, vec![128; 200 * 200 * 4]),
        ..Default::default()
    }));
    only(
        app,
        ChatMessage {
            body: body.into(),
            embeds: vec![backcord_core::chat::Embed {
                provider: "YouTube".into(),
                title: "A video".into(),
                url: page.into(),
                video: true,
                ..Default::default()
            }],
            attachments: vec![poster],
            ..Default::default()
        },
    );
    let at = bounds_of(app, "SPOILER").center();
    let uncovered = clicked(app, at, iced::mouse::Button::Left);
    apply(app, uncovered);
    at
}

#[test]
fn a_youtube_cards_video_plays_in_its_place_until_its_room_is_left() {
    use crate::app::Message;
    crate::web_video::TEST_WEB_VIEW.set(true);
    let (mut app, _folder) = preview();
    let page = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    let at = a_video_card(&mut app, page, "Look https://youtu.be/dQw4w9WgXcQ?t=42");
    let pressed = clicked(&app, at, iced::mouse::Button::Left);
    assert!(
        !pressed
            .iter()
            .any(|message| matches!(message, Message::Link(..))),
        "it doesn't open the browser"
    );
    apply(&mut app, pressed);
    let playing = app.playback.web.clone().expect("it plays");
    assert_eq!((playing.item.as_str(), playing.index), ("i0", 0));
    assert_eq!(
        playing.video.player(),
        "https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&start=42",
        "from the time the message's link gives"
    );
    // The pointer going onto its web view stays on its message, whose
    // hover bar shows, until it comes back to the window.
    assert!(!crate::web_video::pointed_at(app.ctx(), "i0"));
    apply(
        &mut app,
        vec![Message::WebVideo(crate::web_video::Event::Pointed(true))],
    );
    assert!(crate::web_video::pointed_at(app.ctx(), "i0"));
    assert!(!crate::web_video::pointed_at(app.ctx(), "i1"));
    apply(
        &mut app,
        vec![Message::WebVideo(crate::web_video::Event::Pointed(false))],
    );
    assert!(!crate::web_video::pointed_at(app.ctx(), "i0"));
    // Its place is the player's now: a press there plays nothing again.
    let again = clicked(&app, at, iced::mouse::Button::Left);
    assert!(
        !again
            .iter()
            .any(|message| matches!(message, Message::WebVideo(_) | Message::Link(..)))
    );
    // A message's own video playing lets it go: one plays at a time.
    let _ = app.update(Message::Clip(crate::playback::Clip::Play(
        "i0".into(),
        0,
        iced::Size::new(200.0, 200.0),
    )));
    assert!(app.playback.web.is_none(), "another video took its place");
    apply(
        &mut app,
        vec![Message::WebVideo(crate::web_video::Event::Play(
            "i0".into(),
            0,
        ))],
    );
    assert!(app.playback.web.is_some());
    // Another room: it goes.
    change(&mut app, |state| state.selected = Some("elsewhere".into()));
    let _ = app.update(Message::Nothing);
    assert!(app.playback.web.is_none(), "leaving its room lets it go");
    crate::web_video::TEST_WEB_VIEW.set(false);
}

#[test]
fn a_cards_video_opens_its_page_without_a_web_view_or_turned_off() {
    use crate::app::Message;
    let (mut app, _folder) = preview();
    let page = "https://www.tiktok.com/@someone/video/7311111111111111111";
    let at = a_video_card(&mut app, page, "Look");
    let opens = |app: &crate::app::App| {
        clicked(app, at, iced::mouse::Button::Left)
            .iter()
            .any(|message| matches!(message, Message::Link(link, _) if link == page))
    };
    assert!(opens(&app), "no web view here: its page");
    crate::web_video::TEST_WEB_VIEW.set(true);
    assert!(!opens(&app), "with one, it plays");
    app.layout.prefs.web_videos = Some(false);
    assert!(opens(&app), "turned off: its page");
    crate::web_video::TEST_WEB_VIEW.set(false);
}

#[test]
fn play_videos_in_messages_is_on_unless_turned_off() {
    let mut prefs = crate::layout::Prefs::default();
    assert!(crate::web_video::enabled(&prefs));
    prefs.web_videos = Some(false);
    assert!(!crate::web_video::enabled(&prefs));
}

/// The open room holding Sam's message "Look" with a 200 px picture,
/// sent, out of the preview; where the picture's top left corner is.
fn a_sent_picture(app: &mut crate::app::App, picture: Attachment) -> iced::Point {
    only(
        app,
        ChatMessage {
            body: "Look".into(),
            attachments: vec![picture],
            ..Default::default()
        },
    );
    signed_in(app);
    let body = bounds_of(app, "Look");
    // Under the text, past the gallery's 4 px.
    iced::Point::new(body.x, body.y + body.height + 4.0)
}

/// Out of the preview, signed in, the preview's rooms kept.
fn signed_in(app: &mut crate::app::App) {
    change(app, |state| {
        state.preview = false;
        state.account = Some("1".into());
    });
}

#[test]
fn a_picture_of_the_message_under_the_pointer_has_save() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    let corner = a_sent_picture(
        &mut app,
        picture_at("a.png", 200, Placement::Message, false),
    );
    // The button's middle: 8 px in from the top right, 32 px across.
    let save = iced::Point::new(corner.x + 200.0 - 24.0, corner.y + 24.0);
    let away = clicked(&app, save, iced::mouse::Button::Left);
    assert!(
        !away
            .iter()
            .any(|message| matches!(message, Message::Image(Event::Save(..)))),
        "no Save off the message"
    );
    app.pointed.message = Some("i0".into());
    let saved = clicked(&app, save, iced::mouse::Button::Left);
    assert!(
        saved
            .iter()
            .any(|message| matches!(message, Message::Image(Event::Save(item, 0)) if item == "i0")),
        "saved"
    );
}

/// Texts in view whose content starts with `start`, with their bounds.
fn texts_from(app: &crate::app::App, start: &str) -> Vec<(String, iced::Rectangle)> {
    use iced_test::selector::Candidate;
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let mut found = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content, bounds, ..
        } = candidate
            && content.starts_with(start)
        {
            found.push((content.to_owned(), bounds));
        }
        None::<()>
    });
    found
}

/// A long name with no spaces, as a TikTok video's.
const LONG_NAME: &str =
    "v26044gc0000dcg4f2fog65mtbnq8a3l0i9n7xq2p4r6s8t0u2w4y6z8a0c2e4g6i8k0m2o4.mp4";

#[test]
fn a_pictures_long_name_is_cut_inside_it_and_a_video_shows_none() {
    let (mut app, _folder) = preview();
    let corner = a_sent_picture(
        &mut app,
        picture_at(LONG_NAME, 200, Placement::Message, false),
    );
    assert!(
        texts_from(&app, "v26044").is_empty(),
        "only under the pointer"
    );
    app.pointed.message = Some("i0".into());
    let shown = texts_from(&app, "v26044");
    let [(content, bounds)] = shown.as_slice() else {
        panic!("one name, on one line: {shown:?}");
    };
    assert!(content.ends_with('…'), "cut, not wrapped: {content:?}");
    assert!(
        bounds.x >= corner.x && bounds.x + bounds.width <= corner.x + 200.0,
        "inside the picture: {bounds:?} from {corner:?}"
    );
    assert!(bounds.height < 2.0 * 13.0, "one line: {bounds:?}");

    let (mut app, _folder) = preview();
    let mut clip = picture_at(LONG_NAME, 200, Placement::Message, false);
    (clip.image, clip.video, clip.preview, clip.preview_failed) = (false, true, None, true);
    let _ = a_sent_picture(&mut app, clip);
    app.pointed.message = Some("i0".into());
    assert!(
        texts_from(&app, "v26044").is_empty(),
        "nothing over a video's controls"
    );
}

/// The name under the pointer lay over the ALT mark, in the same corner,
/// so a described picture's description couldn't be read there.
#[test]
fn a_described_pictures_name_comes_after_its_alt_mark() {
    let (mut app, _folder) = preview();
    let corner = a_sent_picture(
        &mut app,
        Attachment {
            description: Some("A cat asleep".into()),
            ..picture_at(LONG_NAME, 200, Placement::Message, false)
        },
    );
    app.pointed.message = Some("i0".into());
    assert!(shows(&app, "ALT"));
    let shown = texts_from(&app, "v26044");
    let [(_, bounds)] = shown.as_slice() else {
        panic!("one name: {shown:?}");
    };
    // The mark is 6 px in and 32 across.
    assert!(bounds.x >= corner.x + 38.0, "{bounds:?} from {corner:?}");
    assert!(
        bounds.x + bounds.width <= corner.x + 200.0,
        "{bounds:?} from {corner:?}"
    );
}

#[test]
fn a_messages_gif_has_a_star_that_makes_it_a_favourite() {
    let (mut app, _folder) = preview();
    let url = "https://tenor.com/view/wave-1";
    let mut gif = picture_at("wave.gif", 200, Placement::Message, false);
    gif.gif = Some(backcord_core::chat::Gif {
        url: url.into(),
        src: "https://media.tenor.com/wave.mp4".into(),
        gif_src: "https://media.tenor.com/wave.gif".into(),
        width: 200,
        height: 200,
        ..Default::default()
    });
    let corner = a_sent_picture(&mut app, gif);
    change(&mut app, |state| state.favorite_gifs = Some(Vec::new()));
    // The star's middle: 8 px in from the top left, 32 px across.
    let star = iced::Point::new(corner.x + 24.0, corner.y + 24.0);
    app.pointed.message = Some("i0".into());
    let starred = clicked(&app, star, iced::mouse::Button::Left);
    apply(&mut app, starred);
    assert!(app.client.state().is_favorite_gif(url), "a favourite");
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            backcord_core::chat::Command::Discord(
                backcord_core::chat::DiscordCommand::FavoriteGifs
            )
        )),
        "the favourites asked for"
    );
}

/// Sam's message with a 40 s video, playing full screen, out of the
/// preview.
fn a_video_full_screen(app: &mut crate::app::App) {
    let mut clip = picture_at("clip.mp4", 200, Placement::Message, false);
    (clip.image, clip.video) = (false, true);
    signed_in(app);
    only(
        app,
        ChatMessage {
            body: "Look".into(),
            attachments: vec![clip],
            ..Default::default()
        },
    );
    change(app, |state| {
        state.video = Some(backcord_core::chat::Video {
            room: String::new(),
            item: "i0".into(),
            index: 0,
            frames: None,
            duration_ms: Some(40_000),
            size: Some((1280, 720)),
            loading: false,
            playing: true,
            ended: false,
            sound: true,
            muted: false,
            volume: 0.5,
            speed: 1.0,
            error: None,
        });
    });
    let _ = crate::playback::clip_event(app, crate::playback::Clip::Full(true));
    assert!(app.playback.clip_full);
    app.client.sent.clear();
}

/// The video commands the core sent since last asked.
fn video_commands(app: &mut crate::app::App) -> Vec<backcord_core::chat::VideoCommand> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|command| match command {
            backcord_core::chat::Command::Video(command) => Some(command),
            _ => None,
        })
        .collect()
}

#[test]
fn a_video_full_screen_plays_pauses_and_moves_five_seconds_from_the_keys() {
    use backcord_core::chat::VideoCommand;
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let press = |app: &mut crate::app::App, named| {
        let _ = app.update(crate::app::Message::Key(
            keyboard::Key::Named(named),
            keyboard::Modifiers::default(),
        ));
    };
    press(&mut app, key::Named::Space);
    assert_eq!(video_commands(&mut app), [VideoCommand::Pause]);
    // 10 s in, as its last frame says.
    app.playback.clip_time = Some(10_000);
    press(&mut app, key::Named::ArrowRight);
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(15_000)]);
    app.playback.clip_time = Some(20_000);
    press(&mut app, key::Named::ArrowLeft);
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(15_000)]);
    press(&mut app, key::Named::Escape);
    assert!(!app.playback.clip_full, "back in its cell");
}

#[test]
fn a_video_under_the_pointer_takes_discords_keys() {
    use backcord_core::chat::VideoCommand;
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let _ = crate::playback::clip_event(&mut app, crate::playback::Clip::Full(false));
    app.client.sent.clear();
    let press = |app: &mut crate::app::App, key: keyboard::Key| {
        let _ = app.update(crate::app::Message::Key(
            key,
            keyboard::Modifiers::default(),
        ));
    };
    let letter = |letter: &str| keyboard::Key::Character(letter.into());
    // Away from it, the keys are the window's.
    press(&mut app, keyboard::Key::Named(key::Named::Space));
    assert!(video_commands(&mut app).is_empty(), "not pointed at");
    app.pointed.clip = Some("i0/0".into());
    press(&mut app, keyboard::Key::Named(key::Named::Space));
    assert_eq!(video_commands(&mut app), [VideoCommand::Pause]);
    press(&mut app, letter("k"));
    assert_eq!(video_commands(&mut app), [VideoCommand::Pause]);
    press(&mut app, letter("m"));
    assert_eq!(video_commands(&mut app), [VideoCommand::Mute(true)]);
    press(&mut app, keyboard::Key::Named(key::Named::ArrowUp));
    assert!(matches!(
        video_commands(&mut app).as_slice(),
        [VideoCommand::Volume(volume)] if (volume - 0.55).abs() < 0.001
    ));
    app.playback.clip_time = Some(10_000);
    press(&mut app, keyboard::Key::Named(key::Named::ArrowLeft));
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(5_000)]);
    press(&mut app, letter("f"));
    assert!(app.playback.clip_full, "F: full screen");
    press(&mut app, letter("F"));
    assert!(!app.playback.clip_full, "and back");
}

#[test]
fn a_video_that_cant_play_offers_download_and_the_browser() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let _ = crate::playback::clip_event(&mut app, crate::playback::Clip::Full(false));
    // Its poster failed too: the cell shows on black.
    let mut clip = picture_at("clip.mp4", 200, Placement::Message, false);
    (clip.image, clip.video, clip.preview_failed) = (false, true, true);
    only(
        &mut app,
        ChatMessage {
            body: "Look".into(),
            attachments: vec![clip],
            ..Default::default()
        },
    );
    change(&mut app, |state| {
        let video = state.video.as_mut().unwrap();
        video.error = Some(
            "This video can't play on this device\nThis device has no decoder for ProRes video."
                .into(),
        );
    });
    assert!(shows(&app, "This video can't play on this device"));
    let url = app.client.state().message("i0").unwrap().attachments[0]
        .url
        .clone()
        .unwrap();
    let opened = clicked(
        &app,
        bounds_of(&app, "Open in Browser").center(),
        iced::mouse::Button::Left,
    );
    assert!(
        opened
            .iter()
            .any(|message| matches!(message, Message::Link(link, _) if link.as_str() == &*url)),
        "its file in the browser"
    );
    let saved = clicked(
        &app,
        bounds_of(&app, "Download").center(),
        iced::mouse::Button::Left,
    );
    assert!(
        saved
            .iter()
            .any(|message| matches!(message, Message::Image(Event::Save(item, 0)) if item == "i0")),
        "saved"
    );
    // One that's gone offers neither.
    change(&mut app, |state| {
        state.video.as_mut().unwrap().error = Some("This video is no longer available.".into());
    });
    assert!(!shows(&app, "Open in Browser"));
}

#[test]
fn a_video_with_no_poster_plays_on_black() {
    use crate::{app::Message, playback::Clip};
    let (mut app, _folder) = preview();
    let mut clip = picture_at("clip.mkv", 200, Placement::Message, false);
    (clip.image, clip.video, clip.preview, clip.preview_failed) = (false, true, None, true);
    let corner = a_sent_picture(&mut app, clip);
    let middle = iced::Point::new(corner.x + 100.0, corner.y + 100.0);
    let pressed = clicked(&app, middle, iced::mouse::Button::Left);
    assert!(
        pressed.iter().any(
            |message| matches!(message, Message::Clip(Clip::Play(item, 0, _)) if item == "i0")
        ),
        "it plays"
    );
}

#[test]
fn a_videos_buttons_move_ten_seconds_and_change_its_speed() {
    use crate::playback::{Clip, clip_event};
    use backcord_core::chat::VideoCommand;
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    assert!(shows(&app, "1x"), "the speed shows on its bar");
    app.playback.clip_time = Some(5_000);
    let _ = clip_event(&mut app, Clip::Skip(10_000));
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(15_000)]);
    // Its frame there not shown yet, the next goes on from there: this video
    // has no frames, whose time would stand.
    app.playback.clip_time = Some(5_000);
    let _ = clip_event(&mut app, Clip::Skip(10_000));
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(25_000)]);
    // Shown, it goes from the frame.
    app.playback.clip_time = Some(8_000);
    let _ = clip_event(&mut app, Clip::Skip(-10_000));
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(0)]);
    let _ = clip_event(&mut app, Clip::Skip(60_000));
    assert_eq!(video_commands(&mut app), [VideoCommand::Seek(40_000)]);
    let _ = clip_event(&mut app, Clip::Speed);
    assert_eq!(video_commands(&mut app), [VideoCommand::Speed(1.25)]);
}

/// Its room left or its message deleted, a video full screen kept the keys
/// with nothing showing, and the next one opened full screen.
#[test]
fn full_screen_goes_with_its_video() {
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    change(&mut app, |state| state.video = None);
    assert!(!app.playback.clip_full);
}

#[test]
fn a_video_that_cant_play_says_so_in_its_own_window_and_doesnt_play_on() {
    use crate::playback::{Clip, clip_event};
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let _ = clip_event(&mut app, Clip::Full(false));
    app.playback.pip = Some(crate::pip::Pip {
        id: iced::window::Id::unique(),
        size: iced::Size::new(480.0, 270.0),
        scale: None,
    });
    let reads = |app: &crate::app::App, words: &str| {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(480.0, 270.0),
            crate::pip::view(app),
        );
        ui.find(words).is_ok()
    };
    assert!(reads(&app, "Loading..."));
    change(&mut app, |state| {
        let video = state.video.as_mut().unwrap();
        video.playing = false;
        video.error = Some("This video is no longer available.".into());
    });
    assert!(reads(&app, "This video is no longer available."));
    assert!(!reads(&app, "Loading...") && !reads(&app, "Paused"));
    app.client.sent.clear();
    let _ = clip_event(&mut app, Clip::Toggle);
    assert!(video_commands(&mut app).is_empty(), "nothing to play on");
}

#[test]
fn a_videos_volume_is_kept_for_the_next_start() {
    use crate::playback::{Clip, clip_event};
    use backcord_core::chat::VideoCommand;
    let (mut app, folder) = preview();
    a_video_full_screen(&mut app);
    let _ = clip_event(&mut app, Clip::Volume(0.3));
    // Down to nothing mutes it, its level kept.
    let _ = clip_event(&mut app, Clip::Volume(0.0));
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!((kept.video_volume, kept.video_muted), (Some(0.3), true));
    drop(app);
    let mut app = super::start(&folder, true);
    a_video_full_screen(&mut app);
    let play = Clip::Play("i0".into(), 0, iced::Size::new(200.0, 200.0));
    let _ = clip_event(&mut app, play);
    assert_eq!(
        video_commands(&mut app),
        [VideoCommand::Volume(0.3), VideoCommand::Mute(true)]
    );
    let _ = clip_event(&mut app, Clip::Mute(false));
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!((kept.video_volume, kept.video_muted), (Some(0.3), false));
}

/// A voice message held as its row went was never let go of: another's
/// waveform still pauses while held, and only its own release plays it on.
#[test]
fn a_voice_message_left_held_doesnt_disturb_the_next() {
    use crate::playback::{Event, voice_event};
    let (mut app, _folder) = preview();
    signed_in(&mut app);
    a_voice_message(&mut app);
    let _ = voice_event(&mut app, Event::Toggle("i0".into(), 0));
    let playing = |app: &crate::app::App| {
        let state = app.client.state();
        state.voice_message.as_ref().unwrap().playing
    };
    assert!(playing(&app));
    app.playback.voice_held = Some("gone".into());
    let _ = voice_event(&mut app, Event::Released("i0".into(), 0));
    assert!(playing(&app), "another's hold ends without pausing it");
    app.playback.voice_held = Some("gone".into());
    let _ = voice_event(&mut app, Event::Seek("i0".into(), 0, 0.5));
    assert!(!playing(&app), "it pauses while held");
    let _ = voice_event(&mut app, Event::Released("i0".into(), 0));
    assert!(playing(&app), "and plays on");
}

#[test]
fn a_video_pauses_when_the_window_is_minimized_and_says_so() {
    use crate::playback::{Clip, clip_event};
    use backcord_core::chat::VideoCommand;
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let _ = clip_event(&mut app, Clip::Minimized(Some(false)));
    assert!(video_commands(&mut app).is_empty(), "shown, it plays on");
    let _ = clip_event(&mut app, Clip::Minimized(Some(true)));
    assert_eq!(video_commands(&mut app), [VideoCommand::Pause]);
    assert!(app.playback.clip_hidden);
    let _ = clip_event(&mut app, Clip::Toggle);
    assert!(!app.playback.clip_hidden, "playing again, the notice goes");
}

#[test]
fn a_video_full_screen_has_save_and_a_menu_of_the_videos_rows() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let window = app.shell.frame;
    // Left of Exit full screen in the title bar.
    let save = iced::Point::new(window.width - 12.0 - 32.0 - 8.0 - 16.0, 32.0);
    let saved = clicked(&app, save, iced::mouse::Button::Left);
    assert!(
        saved
            .iter()
            .any(|message| matches!(message, Message::Image(Event::Save(item, 0)) if item == "i0")),
        "saved"
    );
    let middle = iced::Point::new(window.width / 2.0, window.height / 2.0);
    let menu = clicked(&app, middle, iced::mouse::Button::Right);
    apply(&mut app, menu);
    let menu = app.win.menu.as_ref().expect("its menu");
    let rows: Vec<String> = menu.rows.iter().map(|row| row.label.to_string()).collect();
    assert_eq!(rows, ["Save Video", "Copy Link", "Open Link"]);
}

#[test]
fn the_wheel_on_a_videos_volume_turns_it_five_percent() {
    use backcord_core::chat::VideoCommand;
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    let mut turn = |up: f32| {
        let _ = crate::playback::clip_event(&mut app, crate::playback::Clip::Turn(up));
        match video_commands(&mut app).as_slice() {
            [VideoCommand::Volume(volume)] => *volume,
            other => panic!("{other:?}"),
        }
    };
    assert!((turn(1.0) - 0.55).abs() < 0.001);
    assert!((turn(-1.0) - 0.45).abs() < 0.001);
    // A turn sideways is none: nothing is sent.
    let _ = crate::playback::clip_event(&mut app, crate::playback::Clip::Turn(0.0));
    assert!(video_commands(&mut app).is_empty());
}

/// Sam's voice message of 5 s, sent.
fn a_voice_message(app: &mut crate::app::App) {
    let mut recording = picture_at("voice-message.ogg", 0, Placement::Message, false);
    (recording.image, recording.dimensions) = (false, None);
    only(
        app,
        ChatMessage {
            attachments: vec![recording],
            voice: Some(backcord_core::chat::VoiceMessage {
                duration_ms: 5_000,
                waveform: Arc::from(vec![128; 32]),
            }),
            ..Default::default()
        },
    );
}

#[test]
fn a_voice_messages_speed_and_mute_always_show_with_animations_off() {
    let (mut app, _folder) = preview();
    a_voice_message(&mut app);
    assert!(shows(&app, "0:05"), "the card");
    assert!(!shows(&app, "1x"), "its speed only under the pointer");
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(shows(&app, "1x"), "and always with animations off");
}

#[test]
fn a_voice_messages_volume_takes_the_arrows_and_page_keys_until_escape() {
    use crate::{app::Message, playback::Event};
    let (mut app, _folder) = preview();
    a_voice_message(&mut app);
    let volume = |app: &crate::app::App| app.client.state().voice_tuning.volume;
    let press = |app: &mut crate::app::App, named| {
        let _ = app.update(Message::Key(
            keyboard::Key::Named(named),
            keyboard::Modifiers::default(),
        ));
    };
    let _ = crate::playback::voice_event(&mut app, Event::VolumeHover("i0".into(), true));
    let _ = crate::playback::voice_event(&mut app, Event::Volume(0.5));
    press(&mut app, key::Named::ArrowUp);
    assert!((volume(&app) - 0.55).abs() < 0.001, "{}", volume(&app));
    press(&mut app, key::Named::PageDown);
    assert!((volume(&app) - 0.35).abs() < 0.001, "{}", volume(&app));
    press(&mut app, key::Named::Escape);
    assert!(app.playback.voice_volume.is_none(), "closed");
    press(&mut app, key::Named::ArrowUp);
    assert!(
        (volume(&app) - 0.35).abs() < 0.001,
        "the keys go on as before"
    );
}

#[test]
fn a_store_button_on_a_bots_message_without_its_app_opens_the_bots_store_checkout() {
    use crate::app::Message;
    use backcord_core::chat::{ButtonStyle, Card, CardButton, CardRow};
    let (mut app, _folder) = preview();
    only(
        &mut app,
        ChatMessage {
            bot: true,
            sender: "discord:42".into(),
            cards: vec![Card {
                framed: false,
                spoiler: false,
                color: None,
                rows: vec![CardRow::Buttons(vec![CardButton {
                    emoji: None,
                    label: String::new(),
                    style: ButtonStyle::Premium,
                    url: None,
                    custom_id: None,
                    sku_id: Some("7".into()),
                    disabled: false,
                }])],
            }],
            ..Default::default()
        },
    );
    let at = bounds_of(&app, "Open Store").center();
    let opened = clicked(&app, at, iced::mouse::Button::Left);
    assert!(
        opened.iter().any(|message| matches!(
            message,
            Message::AppPurchase(backcord_core::application::AppPurchaseInput::Open { app, sku })
                if app == "42" && sku == "7"
        )),
        "the bot's store's checkout, which buys nothing yet"
    );
}

#[test]
fn the_question_before_removing_reactions_or_embeds_says_discords_words() {
    use backcord_core::application::{Asked, MessageAsk};
    let (mut app, _folder) = preview();
    let ask = |app: &mut crate::app::App, ask: MessageAsk| {
        change(app, |state| {
            state.asked = Some(Asked {
                item: "i0".into(),
                ask,
            });
        });
    };
    ask(&mut app, MessageAsk::RemoveAllReactions);
    assert!(shows(
        &app,
        "Are you sure you want to remove all reactions from this message?"
    ));
    assert!(shows(&app, "Yes") && shows(&app, "No"));
    // Escape says no.
    let _ = app.update(crate::app::Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(app.client.state().asked.is_none());
    ask(&mut app, MessageAsk::RemoveEmbeds);
    assert!(shows(
        &app,
        "This will remove all embeds on this message for everyone."
    ));
    assert!(shows(
        &app,
        "Hold shift when clearing embeds to skip this modal."
    ));
}

#[test]
fn a_text_files_card_expands_to_its_first_lines_coloured() {
    use backcord_core::chat::{Attachment, ChatMessage, Placement};
    let (mut app, _folder) = preview();
    let notes = ChatMessage {
        item: "n".into(),
        author: "Sam".into(),
        body: "The fix".into(),
        timestamp: 1,
        attachments: vec![Attachment {
            name: "main.rs".into(),
            size: Some(64),
            image: false,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Placement::Message,
            gif: None,
            spoiler: false,
            video: false,
            url: Some("https://cdn.example/main.rs".into()),
            description: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(notes)]);
    });
    let _ = app.update(crate::app::Message::Timeline(
        crate::timeline::Event::PreviewFile("n".into(), 0),
    ));
    assert!(!app.client.state().file_previews.is_empty(), "previewed");
    // Drawn, its rich text with it.
    super::redraw(&app);
    let _ = app.update(crate::app::Message::Timeline(
        crate::timeline::Event::PreviewFile("n".into(), 0),
    ));
    assert!(app.client.state().file_previews.is_empty(), "collapsed");
}

/// More lines than the card's box shows: View whole file opens them all,
/// numbered, wrapped or not, in another language, and Escape closes it.
#[test]
fn a_long_text_file_opens_whole_with_its_lines_numbered() {
    use crate::{app::Message, file_view::Event};
    use backcord_core::application::{FilePreview, file_preview_key};
    use backcord_core::chat::{Attachment, ChatMessage, Placement};
    let (mut app, _folder) = preview();
    let log = ChatMessage {
        item: "n".into(),
        author: "Sam".into(),
        timestamp: 1,
        attachments: vec![Attachment {
            name: "main.rs".into(),
            size: Some(64),
            image: false,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Placement::Message,
            gif: None,
            spoiler: false,
            video: false,
            url: Some("https://cdn.example/main.rs".into()),
            description: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    let text = (1..=300)
        .map(|line| format!("let a{line} = {line};"))
        .collect::<Vec<_>>()
        .join("\n");
    change(&mut app, |state| {
        state.messages = std::sync::Arc::new(vec![std::sync::Arc::new(log)]);
        state.file_previews.insert(
            file_preview_key("n", 0),
            FilePreview::Shown(text.as_str().into(), false),
        );
    });
    super::interact(&mut app, |ui| {
        ui.click("View whole file").expect("the card's button");
    });
    assert!(shows(&app, "300 lines"));
    assert!(super::present(&app, "1"), "the first line's number");
    assert!(!super::present(&app, "299"), "only those in view are built");
    let _ = app.update(Message::FileView(Event::Scrolled(290.0 * 18.0)));
    assert!(super::present(&app, "299"));
    // A window tall enough for every line shows the first again.
    let small = app.shell.frame;
    app.shell.frame.height = 9000.0;
    crate::window_bar::fit_window(&mut app);
    assert!(super::present(&app, "1"));
    app.shell.frame = small;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::FileView(Event::Wrap(true)));
    let _ = app.update(Message::FileView(Event::Languages));
    let _ = app.update(Message::FileView(Event::Language(0)));
    super::redraw(&app);
    let shown = app.file_view.as_ref().expect("still open");
    assert!(shown.wrap, "wrapped");
    // Ctrl+F finds in the file, not in the channel, and goes there.
    let _ = app.update(Message::Search(crate::search::Event::Focus {
        channel: true,
    }));
    let _ = app.update(Message::FileView(Event::Scrolled(0.0)));
    let _ = app.update(Message::FileView(Event::Words("LET A25".into())));
    assert!(shows(&app, "1 of 11"), "a25, then a250 to a259");
    assert!(super::present(&app, "25"));
    let _ = app.update(Message::FileView(Event::Next(false)));
    assert!(shows(&app, "11 of 11"), "round to the last");
    assert!(super::present(&app, "259"), "in view");
    let _ = app.update(Message::FileView(Event::Words("nowhere".into())));
    assert!(shows(&app, "No matches"));
    // Escape closes Find, then the file.
    let escape = || {
        Message::Key(
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            iced::keyboard::Modifiers::default(),
        )
    };
    let _ = app.update(escape());
    assert!(app.file_view.is_some(), "only Find closed");
    assert!(!shows(&app, "No matches"));
    let _ = app.update(escape());
    assert!(app.file_view.is_none(), "closed");
}

/// A solid `side` px square of `rgba`.
fn solid(side: u32, rgba: [u8; 4]) -> Arc<Picture> {
    Arc::new(Picture {
        width: side,
        height: side,
        rgba: Pixels::new(side, side, rgba.repeat((side * side) as usize)),
        ..Default::default()
    })
}

/// The box, in the simulator's pixels, of those drawn `rgba`.
fn box_of(drawn: &(u32, u32, Vec<u8>), rgba: [u8; 4]) -> Option<(u32, u32, u32, u32)> {
    let (width, _, pixels) = drawn;
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for (at, pixel) in pixels.chunks_exact(4).enumerate() {
        if pixel != rgba {
            continue;
        }
        let (x, y) = (at as u32 % width, at as u32 / width);
        found = Some(match found {
            None => (x, y, x, y),
            Some((left, top, right, bottom)) => {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            }
        });
    }
    found
}

/// An app's buttons show their custom emoji as pictures before their
/// labels, not their `:name:`, as a menu's box does the options it
/// picked; and a row of buttons wider than the card goes on to more lines,
/// each button as wide as its label, none cut off.
#[test]
fn an_apps_buttons_show_their_emoji_and_wrap_whole() {
    use backcord_core::chat::{ButtonStyle, Card, CardButton, CardRow, CustomEmoji};
    let (mut app, _folder) = preview();
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    let load = CustomEmoji {
        text: ":vmpLoadWhite:".into(),
        id: "5".into(),
        animated: false,
        usable: true,
        picture: "https://cdn.discordapp.com/emojis/5.png?size=48".into(),
    };
    let labels: Vec<String> = (1..=6)
        .map(|n| format!("A rather long button label {n}"))
        .collect();
    let mut buttons: Vec<CardButton> = labels
        .iter()
        .map(|label| CardButton {
            emoji: None,
            label: label.clone(),
            style: ButtonStyle::Secondary,
            url: None,
            custom_id: Some(label.clone()),
            sku_id: None,
            disabled: false,
        })
        .collect();
    buttons[0].emoji = Some(load.text.clone());
    buttons[0].style = ButtonStyle::Danger;
    only(
        &mut app,
        ChatMessage {
            bot: true,
            emoji: vec![load.clone()],
            cards: vec![Card {
                framed: true,
                spoiler: false,
                color: None,
                rows: vec![
                    CardRow::Select {
                        text: ":vmpLoadWhite: Staging server".into(),
                        disabled: false,
                        kind: 3,
                        custom_id: "menu".into(),
                        options: Vec::new(),
                        defaults: Vec::new(),
                        channel_types: Vec::new(),
                        min_values: 1,
                        max_values: 1,
                    },
                    CardRow::Buttons(buttons),
                ],
            }],
            ..Default::default()
        },
    );
    change(&mut app, |state| {
        state
            .pictures
            .insert(load.picture.clone(), solid(18, MAGENTA));
    });
    assert!(!super::present(
        &app,
        ":vmpLoadWhite: A rather long button label 1"
    ));
    assert!(!super::present(&app, ":vmpLoadWhite: Staging server"));
    assert!(
        shows(&app, "Staging server"),
        "the menu's pick, its emoji drawn"
    );
    let first = bounds_of(&app, &labels[0]);
    // The emoji's picture, just before the first label.
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let drawn = super::drawn(&mut ui);
    let scale = 2.0;
    let found = box_of(&drawn, MAGENTA).expect("the emoji drawn");
    let (left, top, right, bottom) = (
        found.0 as f32 / scale,
        found.1 as f32 / scale,
        found.2 as f32 / scale,
        found.3 as f32 / scale,
    );
    assert!(
        right < first.x && first.x - right < 16.0,
        "before its label: {found:?} by {first:?}"
    );
    assert!(top < first.center_y() && bottom > first.center_y());
    assert!(left > 0.0);
    // Every label on one line, inside the card, some on a later line.
    let shown: Vec<iced::Rectangle> = labels.iter().map(|label| bounds_of(&app, label)).collect();
    let card_left = shown.iter().map(|each| each.x).fold(f32::MAX, f32::min);
    for each in &shown {
        assert!(
            (each.height - first.height).abs() < 0.5,
            "one line each: {shown:?}"
        );
        assert!(
            each.x + each.width <= card_left + 600.0,
            "inside the card: {shown:?}"
        );
    }
    assert!(
        shown.iter().any(|each| each.y > first.y + first.height),
        "a later line: {shown:?}"
    );
    for (at, one) in shown.iter().enumerate() {
        for other in &shown[at + 1..] {
            assert!(one.intersection(other).is_none(), "apart: {shown:?}");
        }
    }
}

/// A picture on its way shows its placeholder over the whole of its place.
#[test]
fn a_picture_on_its_way_shows_its_placeholder() {
    let (mut app, _folder) = preview();
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    only(
        &mut app,
        ChatMessage {
            attachments: vec![Attachment {
                placeholder: Some(solid(32, MAGENTA)),
                ..picture_at("cat.png", 200, Placement::Message, false)
            }],
            ..Default::default()
        },
    );
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (left, top, right, bottom) =
        box_of(&super::drawn(&mut ui), MAGENTA).expect("the placeholder");
    assert!(right - left >= 196 && bottom - top >= 196);
}

/// A picture with see-through parts shows what is behind it, as
/// Discord's do: no ground of its own behind a card's thumbnail once it
/// has come.
#[test]
fn a_see_through_thumbnail_shows_its_card_behind_it() {
    use backcord_core::chat::{Beside, Card, CardRow};
    let (mut app, _folder) = preview();
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    let with = |app: &mut crate::app::App, picture| {
        only(
            app,
            ChatMessage {
                bot: true,
                attachments: vec![Attachment {
                    preview: Some(picture),
                    ..picture_at("bot.png", 85, Placement::Component(0), false)
                }],
                cards: vec![Card {
                    framed: true,
                    spoiler: false,
                    color: None,
                    rows: vec![CardRow::Text {
                        text: "Welcome".into(),
                        mentions: Vec::new(),
                        beside: Some(Beside::Thumbnail(0)),
                    }],
                }],
                ..Default::default()
            },
        );
    };
    let draw = |app: &crate::app::App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui)
    };
    with(&mut app, solid(85, MAGENTA));
    let (left, top, right, bottom) = box_of(&draw(&app), MAGENTA).expect("the thumbnail");
    with(&mut app, solid(85, [0, 0, 0, 0]));
    let (width, _, pixels) = draw(&app);
    let pixel = |x: u32, y: u32| {
        let at = ((y * width + x) * 4) as usize;
        pixels[at..at + 4].to_vec()
    };
    let middle = ((top + bottom) / 2, (left + right) / 2);
    // Left of it, the gap between the card's text and its thumbnail.
    assert_eq!(
        pixel(middle.1, middle.0),
        pixel(left - 8, middle.0),
        "the card's ground through it"
    );
}

/// Channel Gallery: a video's tile can't open in the picture viewer, so it
/// brings its message into view, where the video plays.
#[test]
fn a_video_in_the_gallery_jumps_to_its_message() {
    let (mut app, _folder) = preview();
    only(
        &mut app,
        ChatMessage {
            attachments: vec![Attachment {
                image: false,
                video: true,
                ..picture_at("clip.mp4", 64, Placement::Message, false)
            }],
            ..Default::default()
        },
    );
    app.gallery_open = true;
    let _ = app.gallery_event(crate::gallery::Event::Show("i0".into(), 0));
    assert!(!app.gallery_open, "the gallery closes");
    let state = app.client.state();
    assert!(state.viewer.is_none(), "no viewer for a video");
    assert_eq!(
        state.jump.as_ref().map(|(item, _)| item.as_str()),
        Some("i0"),
        "the timeline brings the video's message into view"
    );
}

#[test]
fn escape_closes_the_gallery() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    let (mut app, _folder) = preview();
    app.gallery_open = true;
    let _ = app.key(Key::Named(Named::Escape), Modifiers::default());
    assert!(!app.gallery_open);
}

/// Metadata Scanner: a scan closed and replaced by another may still
/// answer; its reports don't fill the new scan's files.
#[test]
fn a_replaced_metadata_scan_keeps_out_the_old_reports() {
    use crate::{app::Message, look_plugins::Event};
    let (mut app, _folder) = preview();
    only(
        &mut app,
        ChatMessage {
            attachments: vec![picture_at("a.png", 64, Placement::Message, false)],
            ..Default::default()
        },
    );
    let _ = app.update(Message::Look(Event::Scan("i0".into())));
    let old = app.look.scan.as_ref().expect("the scan").round;
    let _ = app.update(Message::Look(Event::CloseScan));
    let _ = app.update(Message::Look(Event::Scan("i0".into())));
    let new = app.look.scan.as_ref().expect("the new scan").round;
    assert_ne!(old, new);
    let _ = app.update(Message::Look(Event::Scanned(old, 0, Err("old".into()))));
    assert!(
        app.look.scan.as_ref().expect("the new scan").files[0]
            .1
            .is_none(),
        "the old scan's report is dropped"
    );
    let _ = app.update(Message::Look(Event::Scanned(new, 0, Err("new".into()))));
    assert!(matches!(
        &app.look.scan.as_ref().expect("the new scan").files[0].1,
        Some(Err(why)) if why == "new"
    ));
}

/// Better Image Editor: a cut still saving when another picture is chosen
/// counts for nothing; the editor stays open on the new picture.
#[test]
fn a_cut_of_a_replaced_picture_doesnt_close_the_editor() {
    use backcord_core::chat::ProfilePicture;

    use crate::crop_step::{Crop, Event, Made, ZOOM, update};
    let made = |path: &str| Some(std::sync::Arc::new(Made::new(path.into())));
    let (mut app, _folder) = preview();
    let (crop, _) = Crop::open(
        ProfilePicture::Avatar,
        "avatar".into(),
        "/a.png".into(),
        None,
        ZOOM,
        true,
        false,
    );
    let old = crop.round;
    let mut slot = Some(crop);
    let _ = update(
        &mut slot,
        Event::Chosen(old, Some("/b.png".into())),
        &mut crate::ctx::cx!(app),
    );
    let new = slot.as_ref().expect("still open").round;
    let _ = update(
        &mut slot,
        Event::Saved(old, made("/a-cut.png")),
        &mut crate::ctx::cx!(app),
    );
    assert!(slot.is_some(), "the old cut doesn't apply");
    let _ = update(
        &mut slot,
        Event::Loaded(old, None),
        &mut crate::ctx::cx!(app),
    );
    assert!(
        slot.is_some(),
        "nor does the old picture's read answer for the new"
    );
    let _ = update(
        &mut slot,
        Event::Saved(new, made("/b-cut.png")),
        &mut crate::ctx::cx!(app),
    );
    assert!(slot.is_none(), "the new picture's cut applies");
}

/// A reply's activity and a Checkpoint card keep their words inside a
/// narrow message, wrapped: a name with no spaces, a long game and long
/// Italian-length favourites.
#[test]
fn an_activity_and_a_checkpoint_stay_inside_a_narrow_card() {
    use backcord_core::{
        backcord_discord::{activity_feed::Kind, components::Checkpoint},
        chat::{Card, CardActivity, CardRow},
    };
    let (app, _folder) = preview();
    let long = "Massimiliano_DellaRovereDiSanGiovanniInPersicetoEDintorni_1234567890";
    let card = Card {
        framed: true,
        spoiler: false,
        color: None,
        rows: vec![
            CardRow::Activity(Box::new(CardActivity {
                author: long.into(),
                kind: Kind::TopGame,
                title:
                    "La leggenda degli eroi dimenticati nelle terre di mezzo, edizione definitiva"
                        .into(),
                live: false,
                hours: Some(12),
                tracks: None,
                thumbnail: None,
            })),
            CardRow::Checkpoint(Box::new(Checkpoint {
                messages: 1_234_567,
                voice_minutes: 98_765,
                emojis: 4321,
                top_server: Some(long.into()),
                top_game: Some(
                    "Simulatore di agricoltura con trattori particolarmente lunghi".into(),
                ),
                top_emoji: Some("🎉".into()),
            })),
        ],
    };
    let message = ChatMessage {
        bot: true,
        cards: vec![card.clone()],
        ..Default::default()
    };
    let room = 300.0;
    let view: iced::Element<'_, crate::app::Message> = iced::widget::container(
        crate::components::app_card(app.ctx(), 0, &message, &card, &[]),
    )
    .width(room)
    .into();
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(600.0, 2000.0),
        view,
    );
    assert!(ui.find("Your Discord Checkpoint").is_ok());
    let area = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(room, 2000.0));
    let spilt = super::shop::spilling(&mut ui, area);
    assert!(spilt.is_empty(), "{spilt:#?}");
}

/// Tab goes among a full-screen video's own controls and a picture's, never
/// to what's under them.
#[test]
fn tab_goes_among_the_controls_of_a_video_or_a_picture_full_screen() {
    let (mut app, _folder) = preview();
    a_video_full_screen(&mut app);
    for words in ["Playback speed: 1x", "Exit full screen"] {
        assert!(super::tabs_to(&app, words), "{words}");
    }
    let under = super::keyed(&app);
    assert!(
        under.iter().all(|(_, role, topmost)| !*topmost
            || !matches!(role, crate::widgets::press::Role::Row { .. })),
        "{under:?}"
    );
    let (mut app, _folder) = preview();
    viewing(&mut app);
    assert!(super::tabs_to(&app, "Close"), "{:?}", super::keyed(&app));
}
