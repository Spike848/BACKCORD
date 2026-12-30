//! The profile editor: the card shows what's written, a text clicked turns
//! into its field, Discord's bar offers to save once something changed and
//! Reset puts it all back, and Escape ends the editing before it closes
//! the editor.

use backcord_core::{
    application::{ProfileEditor, ProfileText},
    chat::{OwnProfile, Profile},
};
use iced::keyboard::{Key, key};

use super::{centred_in_button, change, interact, present, preview, shows};
use crate::{
    app::{App, Message},
    profile::{Event, editor::Event as EditorEvent},
};

const BAR: &str = "Careful — you have unsaved changes!";

/// The main profile's editor, open on what Discord has.
fn open() -> App {
    let (mut app, _folder) = preview();
    app.shell.frame.height = 1000.0;
    crate::window_bar::fit_window(&mut app);
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        let fallback = Profile {
            id: "42".into(),
            name: "Alice".into(),
            handle: "alice".into(),
            created: Some("May 4, 2024".into()),
            ..Default::default()
        };
        state.profile_editor = Some(ProfileEditor {
            profile: Some(OwnProfile {
                name: "Alice".into(),
                fallback,
                ..Default::default()
            }),
            name: "Alice".into(),
            ..Default::default()
        });
    });
    app
}

fn edit(event: EditorEvent) -> Message {
    Message::Profile(Event::Editor(event))
}

fn escape(app: &mut App) {
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
}

#[test]
fn the_editor_shows_the_profile_and_the_bar_once_something_changed() {
    let mut app = open();
    assert!(shows(&app, "Alice") && shows(&app, "Member Since"));
    assert!(shows(&app, "Tell everyone a bit about yourself"));
    assert!(!shows(&app, BAR), "nothing to save yet");
    // The name becomes its field; what's typed shows on the card.
    let _ = app.update(edit(EditorEvent::Edit(Some(
        crate::profile::editor::Text::Name,
    ))));
    let _ = app.update(edit(EditorEvent::Write(ProfileText::Name, "Alicia".into())));
    let core = |app: &App| app.client.state().profile_editor.clone().expect("open");
    assert_eq!(core(&app).name, "Alicia");
    assert!(shows(&app, BAR));
    // Escape ends the editing and leaves the editor open.
    escape(&mut app);
    assert!(app.client.state().profile_editor.is_some());
    assert!(shows(&app, "Alicia"), "the card shows what's written");
    // Reset puts it back, and the bar goes.
    interact(&mut app, |ui| {
        ui.click("Reset").expect("Reset");
    });
    assert_eq!(core(&app).name, "Alice");
    assert!(!shows(&app, BAR));
    // Escape with nothing being edited closes it.
    escape(&mut app);
    assert!(app.client.state().profile_editor.is_none());
    assert!(!shows(&app, "Member Since"));
}

/// Closing with changes not saved asks once, in the bar: something done
/// since asks again, and a second try in a row leaves without them.
#[test]
fn leaving_with_changes_not_saved_waits_for_a_second_try() {
    const AGAIN: &str = "You have unsaved changes. Save them, or try again to leave without them.";
    let mut app = open();
    let write = |name: &str| edit(EditorEvent::Write(ProfileText::Name, name.into()));
    let is_open = |app: &App| app.client.state().profile_editor.is_some();
    let _ = app.update(write("Alicia"));
    let _ = app.update(edit(EditorEvent::Close));
    assert!(is_open(&app) && shows(&app, AGAIN));
    let _ = app.update(write("Alicja"));
    assert!(shows(&app, BAR), "the plain warning again");
    let _ = app.update(edit(EditorEvent::Close));
    assert!(is_open(&app));
    let _ = app.update(edit(EditorEvent::Close));
    assert!(!is_open(&app));
}

/// A preset kept from a server's profile leaves the main profile's colour,
/// and the texts the server's left empty.
#[test]
fn a_servers_preset_leaves_the_main_profiles_colour_and_what_it_lacks() {
    let mut app = open();
    app.layout.prefs.profile_set_list = Vec::new();
    change(&mut app, |state| {
        let editor = state.profile_editor.as_mut().expect("open");
        editor.server = Some("10".into());
        editor.name = String::new();
        editor.pronouns = "they/them".into();
    });
    let _ = app.update(edit(EditorEvent::KeepSet));
    assert_eq!(app.layout.prefs.profile_set_list.len(), 1);
    change(&mut app, |state| {
        let editor = state.profile_editor.as_mut().expect("open");
        editor.server = None;
        editor.name = "Alice".into();
        editor.pronouns = String::new();
        editor.colour = "#336699".into();
    });
    let _ = app.update(edit(EditorEvent::LoadSet(0)));
    let editor = app.client.state().profile_editor.as_ref().expect("open");
    assert_eq!(
        (
            editor.name.as_str(),
            editor.pronouns.as_str(),
            editor.colour.as_str()
        ),
        ("Alice", "they/them", "#336699")
    );
}

/// The editor's chips hold their faces in their middles: the profile
/// edited over its top left corner, and the server tag worn.
#[test]
fn the_editors_chips_centre_their_faces() {
    let app = open();
    centred_in_button(&app, "Main Profile", false);
    centred_in_button(&app, "Server Tag", false);
}

#[test]
fn a_bio_too_long_says_so_and_cant_be_saved() {
    let mut app = open();
    interact(&mut app, |ui| {
        ui.click("Tell everyone a bit about yourself")
            .expect("the bio");
    });
    let long = "a".repeat(backcord_core::application::BIO_LIMIT + 3);
    let _ = app.update(edit(EditorEvent::Write(ProfileText::Bio, long)));
    assert!(shows(&app, "Too long by 3"));
    assert!(shows(&app, BAR));
    // Save Changes shows and does nothing while it's too long.
    {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Save Changes").expect("Save Changes shows");
        assert!(ui.into_messages().next().is_none(), "a press sends nothing");
    }
    assert!(
        !app.client
            .state()
            .profile_editor
            .as_ref()
            .expect("open")
            .saving
    );
    let _ = app.update(edit(EditorEvent::Write(ProfileText::Bio, "Hi".into())));
    interact(&mut app, |ui| {
        ui.click("Save Changes").expect("Save Changes");
    });
    assert!(
        app.client
            .state()
            .profile_editor
            .as_ref()
            .expect("open")
            .saving
    );
    assert!(shows(&app, "Saving..."));
}

/// New colours pasted from Fake Profile Themes take the place of those the
/// bio hid: left in, the old code came first and went on showing.
#[test]
fn a_theme_pasted_in_the_bio_replaces_the_one_it_had() {
    use backcord_core::backcord_discord::profile::{hidden_theme, to_3y3};
    let mut app = open();
    let kept = format!("Hi{}", to_3y3("[#112233,#445566]"));
    change(&mut app, |state| {
        let core = state.profile_editor.as_mut().expect("open");
        core.bio.clone_from(&kept);
        core.profile
            .as_mut()
            .expect("a profile")
            .bio
            .clone_from(&kept);
    });
    let _ = app.update(edit(EditorEvent::Edit(Some(
        crate::profile::editor::Text::Bio,
    ))));
    let pasted = format!("{kept}{}", to_3y3("[#ff0000,#00ff80]"));
    let caret = pasted.len();
    let _ = app.update(edit(EditorEvent::Bio(crate::field::Event::Edited(
        pasted, caret,
    ))));
    let core = app.client.state().profile_editor.as_ref().expect("open");
    let sent = core.change().and_then(|change| change.bio).expect("a bio");
    assert_eq!(
        hidden_theme(&sent),
        Some(([0xFF0000, 0x00FF80], "Hi".to_owned())),
        "the new one alone"
    );
}

#[test]
fn a_banner_colour_that_isnt_one_says_so() {
    let mut app = open();
    let _ = app.update(edit(EditorEvent::Picture(
        backcord_core::chat::ProfilePicture::Banner,
    )));
    assert!(shows(&app, "Banner color"), "without Nitro, the colour");
    let _ = app.update(edit(EditorEvent::Write(ProfileText::Colour, "#12".into())));
    assert!(shows(&app, "Not a colour"));
    interact(&mut app, |ui| {
        ui.click("Default").expect("Default");
    });
    assert_eq!(
        app.client
            .state()
            .profile_editor
            .as_ref()
            .expect("open")
            .colour,
        ""
    );
    assert!(!shows(&app, "Not a colour"));
}

#[test]
fn a_custom_status_set_meanwhile_shows_on_the_card_and_plays() {
    let mut app = open();
    change(&mut app, |state| {
        state.custom_status = Some(backcord_core::chat::CustomStatus {
            text: "Testing".into(),
            emoji: Some("blob".into()),
            emoji_id: Some("77".into()),
            emoji_animated: true,
            ..Default::default()
        });
    });
    // Its emoji's moving picture is asked for by the card alone.
    let picture = backcord_core::discord::custom_emoji_picture("77", true).expect("an address");
    let asked = |app: &App| crate::profile::profile_pictures(app.ctx()).contains(&picture);
    assert!(asked(&app));
    change(&mut app, |state| state.custom_status = None);
    assert!(!asked(&app));
}

#[test]
fn the_effect_worn_shows_on_its_tile() {
    let mut app = open();
    change(&mut app, |state| {
        state
            .profile_effects
            .push(std::sync::Arc::new(backcord_core::chat::ProfileEffect {
                sku: "9".into(),
                still: Some("effect-still".into()),
                layers: Vec::new(),
            }));
        let editor = state.profile_editor.as_mut().expect("open");
        let own = editor.profile.as_mut().expect("own");
        own.fallback.effect = Some("9".into());
    });
    // The tile is the effect's still over a little card, its picture
    // asked for; until it comes the little card shows alone, no words.
    let asked = |app: &App| {
        crate::profile::profile_pictures(app.ctx())
            .iter()
            .any(|url| url == "effect-still")
    };
    assert!(asked(&app));
    assert!(!shows(&app, "Effect on"));
    change(&mut app, |state| state.profile_effects.clear());
    assert!(!asked(&app) && !shows(&app, "Effect on"));
}

/// The choice of a collectible is laid out as Discord's: None and Shop
/// first, no names under the tiles, a moving picture asked for only while
/// its tile is pointed at or it's the one the preview wears, and Go to
/// Shop for one not owned.
#[test]
fn the_choice_of_a_decoration_plays_what_is_pointed_at_and_what_it_previews() {
    use backcord_core::{
        application::Action,
        chat::{Collectible, CollectibleKind, Wardrobe},
    };
    let mut app = open();
    let item = |sku: &str| Collectible {
        kind: CollectibleKind::Decoration,
        sku: sku.into(),
        product: sku.into(),
        name: format!("Decoration {sku}"),
        picture: Some(format!("https://cdn/collectibles-shop/{sku}/static")),
        frame: Vec::new(),
        effect: None,
    };
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").wardrobe = Wardrobe::Loaded {
            owned: vec![item("7")],
            shop: vec![item("8")],
        };
    });
    let _ = app.update(edit(EditorEvent::Wardrobe(Some(
        CollectibleKind::Decoration,
    ))));
    for words in [
        "Change Avatar Decoration",
        "Your Decorations",
        "None",
        "Shop",
        "See What's in Shop",
        "Apply",
        "Cancel",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Decoration 7") && !shows(&app, "Go to Shop"));
    // While the shop's is on its way, what's owned is there, and no search
    // says there's nothing before it comes.
    let coming = |app: &mut App, sold: Vec<Collectible>, query: &str| {
        change(app, |state| {
            let editor = state.profile_editor.as_mut().expect("open");
            editor.shop_coming = sold.is_empty();
            editor.wardrobe = Wardrobe::Loaded {
                owned: vec![item("7")],
                shop: sold,
            };
        });
        let _ = app.update(edit(EditorEvent::WardrobeFind(query.into())));
    };
    coming(&mut app, Vec::new(), "");
    for words in ["None", "See What's in Shop", "Loading..."] {
        assert!(shows(&app, words), "{words}");
    }
    coming(&mut app, Vec::new(), "nothing like it");
    assert!(shows(&app, "See What's in Shop") && !shows(&app, "No results found"));
    coming(&mut app, vec![item("8")], "nothing like it");
    assert!(!shows(&app, "See What's in Shop") && shows(&app, "No results found"));
    coming(&mut app, vec![item("8")], "");
    let moves = |app: &App, sku: &str| {
        crate::profile::profile_pictures(app.ctx())
            .contains(&format!("https://cdn/collectibles-shop/{sku}/animated"))
    };
    assert!(!moves(&app, "7") && !moves(&app, "8"));
    let _ = app.update(edit(EditorEvent::Point("7".into(), true)));
    assert!(moves(&app, "7") && !moves(&app, "8"));
    let _ = app.update(edit(EditorEvent::Point("8".into(), true)));
    let _ = app.update(edit(EditorEvent::Point("7".into(), false)));
    assert!(!moves(&app, "7") && moves(&app, "8"), "one at a time");
    let _ = app.update(edit(EditorEvent::Point("8".into(), false)));
    app.client.dispatch(Action::ChooseCollectible(Some((
        CollectibleKind::Decoration,
        Some("8".into()),
    ))));
    change(&mut app, |_| {});
    assert!(moves(&app, "8"), "the preview wears it");
    assert!(shows(&app, "Go to Shop") && !shows(&app, "Apply"));
    assert!(shows(&app, "Decoration 8"), "what's chosen, by name");
    let _ = app.update(edit(EditorEvent::WardrobeFind("nothing like it".into())));
    assert!(shows(&app, "No results found"));
    let _ = app.update(edit(EditorEvent::WardrobeFind("ration 7".into())));
    assert!(!shows(&app, "No results found") && !shows(&app, "See What's in Shop"));
}

/// Go to Shop leaves the editor for BACKCORD's own Shop, on the item, once
/// no change is held back by it.
#[test]
fn go_to_shop_opens_the_shop_here_on_the_item() {
    use backcord_core::application::{Action, DmScreen, Navigation};
    let mut app = open();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(edit(EditorEvent::Shop(Some("8".into()))));
    let state = app.client.state();
    assert!(state.profile_editor.is_none(), "the editor closes");
    assert!(!app.win.settings.is_open());
    assert_eq!(state.dm_screen, Some(DmScreen::Shop));
}

/// A name of characters that draw nothing would leave its style's tile
/// empty: the username shows there instead.
#[test]
fn a_name_of_blanks_shows_the_username_on_its_styles_tile() {
    let mut app = open();
    assert!(!shows(&app, "alice.b"));
    change(&mut app, |state| {
        let editor = state.profile_editor.as_mut().expect("open");
        editor.name = "\u{3164}\u{200b}".into();
        editor.profile.as_mut().expect("own").fallback.handle = "alice.b".into();
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let tile = ui.find(
        |candidate: iced_test::selector::Candidate<'_>| match candidate {
            iced_test::selector::Candidate::Text {
                content: "alice.b",
                visible_bounds: Some(bounds),
                ..
            } if bounds.x < 300.0 => Some(bounds),
            _ => None,
        },
    );
    assert!(tile.is_ok());
}

/// The editor's card asks for the avatar's moving version, or it stays
/// still there while the profile's moves.
#[test]
fn the_editors_card_asks_for_the_moving_avatar() {
    let mut app = open();
    change(&mut app, |state| {
        let editor = state.profile_editor.as_mut().expect("open");
        editor.profile.as_mut().expect("own").fallback.avatar =
            Some("https://cdn/avatars/42/a_b.webp?size=80".into());
    });
    assert!(
        crate::profile::profile_pictures(app.ctx())
            .iter()
            .any(|url| url.contains("/a_b.webp?") && url.contains("animated=true"))
    );
}

#[test]
fn a_theme_colour_is_chosen_on_its_pad_or_by_its_code() {
    use crate::profile::editor::Pop;
    let mut app = open();
    // A theme takes Nitro.
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").premium = 2;
    });
    let core = |app: &App| app.client.state().profile_editor.clone().expect("open");
    let _ = app.update(edit(EditorEvent::Pop(Some(Pop::Top))));
    assert!(shows(&app, "#rrggbb"), "its code's field under the pad");
    // Dark blue: the hue's end of the square, halfway down.
    let _ = app.update(edit(EditorEvent::Hsv([240.0, 1.0, 0.5])));
    assert_eq!(core(&app).theme_top, "#000080");
    let _ = app.update(edit(EditorEvent::Write(
        ProfileText::ThemeTop,
        "#ff0000".into(),
    )));
    assert_eq!(core(&app).theme_top, "#ff0000");
    // The bottom colour's pad writes the bottom one.
    let _ = app.update(edit(EditorEvent::Pop(Some(Pop::Bottom))));
    let _ = app.update(edit(EditorEvent::Hsv([120.0, 1.0, 1.0])));
    assert_eq!(core(&app).theme_bottom, "#00ff00");
    assert_eq!(core(&app).theme_top, "#ff0000");
}

#[test]
fn the_name_style_tile_opens_its_window_which_applies_the_style_chosen() {
    use crate::profile::name_style::Event as Style;
    let mut app = open();
    let core = |app: &App| app.client.state().profile_editor.clone().expect("open");
    // Without Nitro the tile does nothing.
    interact(&mut app, |ui| {
        let _ = ui.click("Alice");
    });
    assert!(!shows(&app, "Change Display Name Style"));
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").premium = 2;
    });
    let _ = app.update(edit(EditorEvent::Style(Style::Open)));
    for words in ["Change Display Name Style", "Font", "Effect", "Colour"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(
        shows(&app, "does anyone read this?"),
        "the message's preview"
    );
    assert!(shows(&app, "Surprise Me") && shows(&app, "Apply"));
    // A gradient, its second end one's own blue.
    let _ = app.update(edit(EditorEvent::Style(Style::Effect(2))));
    let _ = app.update(edit(EditorEvent::Style(Style::Handle(1))));
    assert!(shows(&app, "fec491"), "the pad's code under it");
    let _ = app.update(edit(EditorEvent::Style(Style::Code("0000ff".into()))));
    // Escape closes the pad, then the window, keeping the editor.
    escape(&mut app);
    assert!(!shows(&app, "0000ff") && shows(&app, "Change Display Name Style"));
    let _ = app.update(edit(EditorEvent::Style(Style::Apply)));
    assert!(!shows(&app, "Change Display Name Style"));
    let applied = core(&app);
    assert_eq!(
        (applied.name_font, applied.name_effect, applied.name_colours),
        (Some(11), 2, vec![0x2dafa7, 0x0000ff])
    );
    assert!(shows(&app, BAR), "kept with the other edits until saved");
    // Opened again, it shows the style as it stands, and a click on the
    // dim closes it.
    let _ = app.update(edit(EditorEvent::Style(Style::Open)));
    let window = app
        .profiles
        .editor
        .get()
        .and_then(|editor| editor.style.as_ref());
    assert_eq!(
        window.map(|window| (window.ends.clone(), window.changed())),
        Some((["2dafa7".to_owned(), "0000ff".to_owned()], false))
    );
    let _ = app.update(edit(EditorEvent::Style(Style::Close)));
    // With the style not saved, the first try to leave only says so.
    escape(&mut app);
    assert!(app.client.state().profile_editor.is_some());
    escape(&mut app);
    assert!(app.client.state().profile_editor.is_none());
}

#[test]
fn the_typing_indicator_tile_opens_its_window_which_applies_the_style_chosen() {
    use crate::profile::typing_style::Event as Typing;
    use backcord_core::chat::typing_style::{TypingAnimation, TypingEmoji};
    let mut app = open();
    let core = |app: &App| app.client.state().profile_editor.clone().expect("open");
    let typing = |event: Typing| edit(EditorEvent::Typing(event));
    // Without Nitro it doesn't open.
    let _ = app.update(typing(Typing::Open));
    assert!(!shows(&app, "is yapping..."));
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").premium = 2;
    });
    let _ = app.update(typing(Typing::Open));
    for words in [
        "Typing Indicator",
        "Emojis",
        "Animation",
        "Text",
        "is typing...",
        "is yapping...",
        "is keysmashing...",
        "Select 3 emojis to replace the dots.",
        "Surprise Me",
        "Cancel",
        "Apply",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(
        shows(&app, "Alice is typing..."),
        "the preview: Discord's own line"
    );
    // Three emojis, each picked for its slot, a wave and "yapping".
    for (slot, emoji) in ["🔥", "✨", "💬"].into_iter().enumerate() {
        let _ = app.update(typing(Typing::Slot(slot)));
        let _ = app.update(typing(Typing::Picked(emoji.into())));
    }
    let _ = app.update(typing(Typing::Animation(TypingAnimation::Wave)));
    let _ = app.update(typing(Typing::Word(1)));
    assert!(shows(&app, "Alice is yapping..."));
    let _ = app.update(typing(Typing::Apply));
    assert!(!shows(&app, "is yapping..."));
    let applied = core(&app).typing_style.expect("a style");
    assert_eq!(
        applied.emojis,
        ["🔥", "✨", "💬"]
            .map(|emoji| TypingEmoji::Unicode(emoji.into()))
            .to_vec()
    );
    assert_eq!(
        (applied.animation, applied.suggestion),
        (TypingAnimation::Wave, 1)
    );
    assert!(shows(&app, BAR), "kept with the other edits until saved");
    // Opened again, it shows the style as it stands; Reset and Apply go
    // back to Discord's own line.
    let _ = app.update(typing(Typing::Open));
    let window = app
        .profiles
        .editor
        .get()
        .and_then(|editor| editor.typing.as_ref());
    assert_eq!(
        window.map(|window| (window.emojis.clone(), window.changed())),
        Some((applied.emojis, false))
    );
    let _ = app.update(typing(Typing::Reset));
    // A slot opens the expression picker over the window, and what it
    // picks fills it and the empty ones.
    let _ = app.update(crate::app::Message::Format(
        crate::format::Event::TypingEmoji,
    ));
    let target = app.win.picker.get().map(|picker| picker.target.clone());
    assert!(matches!(
        target,
        Some(crate::picker::Target::TypingStyle(_))
    ));
    let _ = crate::picker::place_emoji(
        &mut app,
        crate::picker::Target::TypingStyle(iced::Point::ORIGIN),
        "🐱".into(),
        false,
    );
    let window = app
        .profiles
        .editor
        .get()
        .and_then(|editor| editor.typing.as_ref());
    assert_eq!(
        window.map(|window| window.emojis.len()),
        Some(3),
        "the picked emoji"
    );
    let _ = app.update(typing(Typing::Reset));
    let _ = app.update(typing(Typing::Apply));
    assert!(core(&app).typing_style.is_none());
    // Escape closes the window, keeping the editor.
    let _ = app.update(typing(Typing::Open));
    escape(&mut app);
    assert!(!shows(&app, "is yapping..."));
    assert!(app.client.state().profile_editor.is_some());
}

/// The bio as the core holds it.
fn bio(app: &App) -> String {
    app.client
        .state()
        .profile_editor
        .as_ref()
        .expect("open")
        .bio
        .clone()
}

/// Whether the bio's field is open.
fn writing_bio(app: &App) -> bool {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.find(iced::widget::Id::new("profile-edit-bio")).is_ok()
}

/// The bio's field, opened by a click on its text.
fn edit_bio(app: &mut App) {
    interact(app, |ui| {
        ui.click("Tell everyone a bit about yourself")
            .expect("the bio");
    });
    assert!(writing_bio(app));
}

#[test]
fn enter_in_the_bio_breaks_the_line_and_a_click_on_the_card_ends_the_editing() {
    let mut app = open();
    edit_bio(&mut app);
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new("profile-edit-bio"))
            .expect("the bio's field");
        ui.typewrite("a");
        ui.tap_key(Key::Named(key::Named::Enter));
        ui.typewrite("b");
    });
    assert_eq!(bio(&app), "a\nb");
    assert!(writing_bio(&app), "still editing");
    // A click on the card's plain words, which nothing takes.
    interact(&mut app, |ui| {
        ui.click("Bio").expect("the bio's heading");
    });
    assert!(!writing_bio(&app), "the editing ends");
    assert!(
        app.client.state().profile_editor.is_some(),
        "the editor stays"
    );
}

#[test]
fn the_editors_tabs_say_what_the_profile_will_show() {
    let mut app = open();
    app.shell.frame.width = 1600.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(edit(EditorEvent::Tab(crate::profile::look::Tab::Board)));
    for words in [
        "Nothing on your board yet.",
        "Favorite Game",
        "Games in Rotation",
        "Games I Like",
        "Want to Play",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _ = app.update(edit(EditorEvent::Tab(crate::profile::look::Tab::Activity)));
    for words in ["Current activity", "Nothing going on right now."] {
        assert!(shows(&app, words), "{words}");
    }
    // While the profile is read, and once it couldn't be.
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").profile = None;
    });
    let _ = app.update(edit(EditorEvent::Tab(crate::profile::look::Tab::Board)));
    assert!(shows(&app, "Loading the board..."));
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").error = Some("Discord said no.".into());
    });
    assert!(shows(&app, "Couldn't load the board."));
}

#[test]
fn the_editor_keeps_its_frames_pictures_while_it_shows_them() {
    use std::sync::Arc;

    use backcord_core::chat::{Event, Picture, ProfileFrameLayer};
    const FRAME: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/1/2/static";
    let mut app = open();
    change(&mut app, |state| {
        let own = state.profile_editor.as_mut().expect("open");
        own.profile.as_mut().expect("read").fallback.frame = Arc::from(vec![ProfileFrameLayer {
            src: FRAME.into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        }]);
    });
    let _ = app.ask_now();
    assert!(app.client.app.picture_requested(FRAME), "asked for");
    app.client.apply(Event::Picture {
        url: FRAME.into(),
        picture: Arc::new(Picture::default()),
    });
    let _ = app.ask_now();
    assert!(
        app.client.state().pictures.contains_key(FRAME),
        "kept while the editor's preview wears it"
    );
}

#[test]
fn a_frame_shows_on_the_first_view_after_its_pictures_came() {
    use std::sync::Arc;

    use backcord_core::chat::{Event, Picture, Pixels, ProfileFrameLayer};
    const FRAME: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/1/2/static";
    let mut app = open();
    change(&mut app, |state| {
        let own = state.profile_editor.as_mut().expect("open");
        own.profile.as_mut().expect("read").fallback.frame = Arc::from(vec![ProfileFrameLayer {
            src: FRAME.into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        }]);
    });
    let _ = app.ask_now();
    // As large as a frame's layer comes, which the fitter's thread would
    // copy smaller, off the view.
    app.client.apply(Event::Picture {
        url: FRAME.into(),
        picture: Arc::new(Picture {
            width: 460,
            height: 251,
            rgba: Pixels::new(460, 251, vec![200; 460 * 251 * 4]),
            ..Default::default()
        }),
    });
    change(&mut app, |_| {});
    assert!(
        !shows(&app, "Frame on"),
        "the tile wears the frame at once, rather than waiting on a copy"
    );
}

/// The bio's "Aa" opens the formatting panel while it's written, which
/// keeps the field open and puts the style at its caret.
#[test]
fn the_bios_formatting_button_writes_markdown_at_its_caret() {
    let mut app = open();
    edit_bio(&mut app);
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new("profile-edit-bio"))
            .expect("the bio's field");
        ui.typewrite("hey");
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let field = ui
        .find(iced::widget::Id::new("profile-edit-bio"))
        .expect("the bio's field")
        .visible_bounds()
        .expect("in view");
    // The bio's "Aa", not the composer's under the editor.
    let (top, bottom) = (field.y - 8.0, field.y + 110.0);
    let aa = ui
        .find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content: "Aa",
                    visible_bounds: Some(bounds),
                    ..
                } if bounds.y > top && bounds.y < bottom => Some(bounds),
                _ => None,
            },
        )
        .expect("the bio's formatting button");
    assert!(
        aa.x > field.x + field.width && aa.x + aa.width < field.x + field.width + 48.0,
        "inside the box, right of the text: {aa:?} by {field:?}"
    );
    ui.point_at(aa.center());
    ui.simulate(iced_test::simulator::click());
    let sent: Vec<crate::app::Message> = ui.into_messages().collect();
    for message in sent {
        let _ = app.update(message);
    }
    assert!(app.format.is_some(), "the panel opened");
    assert!(writing_bio(&app), "still editing with the panel open");
    interact(&mut app, |ui| {
        let _ = ui.click("Italic").expect("Italic in the panel");
    });
    assert_eq!(bio(&app), "hey**");
    assert!(writing_bio(&app), "still editing");
}

/// The bio's emoji button opens the picker over the editor, whose emoji
/// goes in the bio at its caret.
#[test]
fn the_bios_emoji_button_puts_an_emoji_in_the_bio() {
    let mut app = open();
    edit_bio(&mut app);
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new("profile-edit-bio"))
            .expect("the bio's field");
        ui.typewrite("hi ");
    });
    let _ = app.update(crate::app::Message::Format(crate::format::Event::BioEmoji));
    let target = app.win.picker.get().map(|picker| picker.target.clone());
    assert!(
        matches!(target, Some(crate::picker::Target::Bio(_))),
        "{target:?}"
    );
    let _ = crate::picker::place_emoji(
        &mut app,
        crate::picker::Target::Bio(iced::Point::ORIGIN),
        "😀".into(),
        false,
    );
    assert_eq!(bio(&app), "hi 😀");
    assert!(writing_bio(&app), "still editing");
}

/// A bio of code, italics with spaces before their last star, a box
/// drawing and a link on a line of its own's blanks, written in its field,
/// lays out.
#[test]
fn a_bio_of_code_italics_and_blanks_shows_in_its_field() {
    let mut app = open();
    edit_bio(&mut app);
    for bio in [
        "`discord.gg/backdoor666 [-] [\u{25a2}] [X]`\n *Organismo infettivo pluricellulare  *\n                https://discord.gg/backdoor666",
        "`discord.gg/backdoor666 [-] [\u{25a2}] [X]`\n\u{3164}*Organismo infettivo pluricellulare\u{a0}\u{a0}*\n\u{3164}\u{3164}\u{3164}https://discord.gg/backdoor666",
    ] {
        let _ = app.update(crate::profile::editor::insert_in_bio(bio.into()));
        assert!(writing_bio(&app), "still editing");
    }
}

/// A bio as Discord's client shows it: its link, after a run of spaces the
/// line has no room for, starts at the text's left (it was indented by the
/// spaces left over), its dash is a dash, not a bullet, its lines are 18 px
/// apart, and it starts where its heading does.
#[test]
fn a_bio_shows_in_the_editor_as_on_discord() {
    use iced_test::selector::Candidate;
    let code = "`discord.gg/backdoor666 [-] [\u{25a2}] [X]`";
    let end = "https://discord.gg/backdoor666\n\n- https://github.com/Spike848";
    let gap = " ".repeat(27);
    for bio in [
        format!("{code}\n   *Organismo infettivo pluricellulare*{gap}{end}"),
        format!("{code}\n\u{3164}*Organismo infettivo pluricellulare\u{a0}\u{a0}*{gap}{end}"),
    ] {
        let mut app = open();
        let written = bio.clone();
        change(&mut app, move |state| {
            state.profile_editor.as_mut().expect("open").bio = written;
        });
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut text = |holds: &str| {
            ui.find(|candidate: Candidate<'_>| match candidate {
                Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } if content == holds || (holds != "Bio" && content.contains(holds)) => {
                    Some((content.to_owned(), bounds))
                }
                _ => None,
            })
            .expect(holds)
        };
        let (_, heading) = text("Bio");
        let (shown, bounds) = text("Organismo infettivo");
        assert!((bounds.x - heading.x).abs() < 0.5, "{bounds:?} {heading:?}");
        assert!((bounds.height - 5.0 * 18.0).abs() < 0.5, "{bounds:?}");
        assert!(shown.starts_with("discord.gg"), "no pad in it: {shown:?}");
        assert!(
            shown.ends_with("\n- https://github.com/Spike848"),
            "{shown:?}"
        );
        // The third line's first letter is the link's.
        ui.point_at(iced::Point::new(bounds.x + 2.0, bounds.y + 45.0));
        ui.simulate(iced_test::simulator::click());
        let pressed = ui.into_messages().any(|message| {
            matches!(message, Message::Link(link, _) if link == "https://discord.gg/backdoor666")
        });
        assert!(pressed, "the link starts at the left: {bio:?}");
    }
}

/// The editor at `width` by `height`, with a name and pronouns as long
/// as Discord takes, which the card must hold.
fn open_long(width: f32, height: f32) -> App {
    let mut app = open();
    app.shell.frame = iced::Size::new(width, height);
    crate::window_bar::fit_window(&mut app);
    let name = "W".repeat(backcord_core::application::NAME_LIMIT);
    let pronouns = "they/them/xe/xem/ze/zir/fae/faer/ey/emmm";
    let _ = app.update(edit(EditorEvent::Write(ProfileText::Name, name)));
    let _ = app.update(edit(EditorEvent::Write(
        ProfileText::Pronouns,
        pronouns.into(),
    )));
    app
}

/// The editor's card, and each text over the dim it's on, where it's laid
/// out whether it shows or not.
fn card_and_texts(app: &App) -> (iced::Rectangle, Vec<(String, iced::Rectangle)>) {
    use iced::widget::Id;
    use iced_test::selector::Candidate;

    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (dimmed, card_id) = (
        Id::new(crate::controls::DIMMED),
        Id::new(crate::profile::editor::CARD),
    );
    let (mut over, mut card, mut texts) = (false, None, Vec::new());
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } => {
                if *id == dimmed {
                    over = true;
                } else if *id == card_id {
                    card = Some(bounds);
                }
            }
            Candidate::Text {
                content,
                bounds,
                visible_bounds: Some(_),
                ..
            } if over => texts.push((content.to_owned(), bounds)),
            _ => {}
        }
        None::<()>
    });
    (card.expect("the editor's card"), texts)
}

/// Nothing the card shows reaches past its sides.
fn nothing_past_the_card(app: &App, at: &str) {
    let (card, texts) = card_and_texts(app);
    assert!(!texts.is_empty(), "{at}: the card's texts");
    for (words, bounds) in texts {
        assert!(
            bounds.x >= card.x - 0.5 && bounds.x + bounds.width <= card.x + card.width + 0.5,
            "{at}: {words:?} at {bounds:?} reaches past the card {card:?}"
        );
    }
}

#[test]
fn the_editor_has_discords_three_columns_on_a_large_window() {
    let mut app = open();
    app.shell.frame = iced::Size::new(1600.0, 1000.0);
    crate::window_bar::fit_window(&mut app);
    // What it wears down the left, under the profiles' switch, the
    // preview in the middle and the tabs on the right.
    for words in [
        "Main Profile",
        "Nameplate",
        "Avatar & Decorations",
        "Banner Color",
        "Profile Effects & Frames",
        "Display Name Style",
        "Add pronouns",
        "Member Since",
        "Connections",
        "Add Connection",
        "Note (only visible to you)",
        "Board",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // Without Nitro, its offer at the column's foot.
    assert!(shows(&app, "Level up your look, only with Nitro"));
    let (card, texts) = card_and_texts(&app);
    assert!(card.width >= 1199.0, "Discord's 1200: {card:?}");
    let x = |words: &str| {
        texts
            .iter()
            .find(|(text, _)| text == words)
            .unwrap_or_else(|| panic!("{words:?}"))
            .1
            .x
    };
    assert!(x("Nameplate") < x("Member Since"));
    assert!(x("Member Since") < x("Board"));
    // A narrower window loses the tabs first.
    app.shell.frame = iced::Size::new(1000.0, 700.0);
    crate::window_bar::fit_window(&mut app);
    assert!(shows(&app, "Nameplate") && shows(&app, "Member Since"));
    assert!(!shows(&app, "Board"));
}

#[test]
fn nothing_in_the_editor_reaches_past_its_card_at_any_roundness_or_size() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for percent in [0, 200] {
        backcord_iced_kit::renderer::set_corners(percent);
        for (width, height) in [(1600.0, 1000.0), (1000.0, 600.0)] {
            let app = open_long(width, height);
            nothing_past_the_card(&app, &format!("{percent}% at {width}x{height}"));
            // The name is cut short rather than wrapped or cut off.
            assert!(
                !shows(&app, &"W".repeat(backcord_core::application::NAME_LIMIT)),
                "{percent}% at {width}x{height}: the name ends in an ellipsis"
            );
        }
    }
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

#[test]
fn the_styles_column_rounds_with_the_cards_corners() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut app = open();
    app.shell.frame = iced::Size::new(1600.0, 1000.0);
    crate::window_bar::fit_window(&mut app);
    let (card, _) = card_and_texts(&app);
    // The pixel just inside the card's top left corner, and one of the
    // column's own ground under its head.
    let corner = |percent: u32| {
        backcord_iced_kit::renderer::set_corners(percent);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (width, _, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / app.shell.frame.width;
        let pixel = |x: f32, y: f32| {
            let at = ((y * scale) as usize * width as usize + (x * scale) as usize) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        (
            pixel(card.x + 2.0, card.y + 2.0),
            pixel(card.x + 3.0, card.y + 45.0),
        )
    };
    let (square, ground) = corner(0);
    assert_eq!(square, ground, "square: the column fills its corner");
    let (round, _) = corner(200);
    assert_ne!(
        round, ground,
        "round: the column's corner rounds as the card's"
    );
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

#[test]
fn a_field_written_in_the_new_layout_is_saved() {
    let mut app = open();
    app.shell.frame = iced::Size::new(1600.0, 1000.0);
    crate::window_bar::fit_window(&mut app);
    interact(&mut app, |ui| {
        ui.click("Add pronouns").expect("the pronouns");
    });
    let _ = app.update(edit(EditorEvent::Write(
        ProfileText::Pronouns,
        "they/them".into(),
    )));
    assert!(shows(&app, BAR));
    interact(&mut app, |ui| {
        ui.click("Save Changes").expect("Save Changes");
    });
    let core = app.client.state().profile_editor.clone().expect("open");
    assert!(core.saving);
    assert_eq!(core.pronouns, "they/them");
}

#[test]
fn what_only_this_window_shows_says_so_in_the_styles_column() {
    let local_decoration = "Local Decoration: only visible to you, Discord isn't told.";
    let spoofed = "Badge Spoofer's badges: only visible to you, Discord isn't told.";
    let mut app = open();
    assert!(!shows(&app, local_decoration) && !present(&app, spoofed));
    app.layout.prefs.local_decoration_on = Some(true);
    app.layout.prefs.local_decoration = Some("1500000000000000003".into());
    change(&mut app, |state| {
        state.badge_spoofer = backcord_core::badge_spoofer::BadgeSpoofer {
            on: true,
            badges: 1,
            ..backcord_core::badge_spoofer::BadgeSpoofer::OFF
        };
    });
    assert!(shows(&app, local_decoration), "Local Decoration says so");
    // The badges are at the column's foot, which scrolls.
    assert!(present(&app, spoofed), "Badge Spoofer says so");
    // Turned on with nothing to show, neither says anything.
    app.layout.prefs.local_decoration = None;
    change(&mut app, |state| {
        state.badge_spoofer = backcord_core::badge_spoofer::BadgeSpoofer {
            on: true,
            ..backcord_core::badge_spoofer::BadgeSpoofer::OFF
        };
    });
    assert!(!shows(&app, local_decoration) && !present(&app, spoofed));
}

#[test]
fn a_game_is_added_to_the_board_from_its_window_and_taken_off() {
    use crate::profile::editor::board::Event as Board;
    use backcord_core::chat::{BoardList, ProfileGame};
    let mut app = open();
    app.shell.frame.width = 1600.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(edit(EditorEvent::Tab(crate::profile::look::Tab::Board)));
    let _ = app.update(edit(EditorEvent::Board(Board::Open(Some(
        BoardList::Played,
    )))));
    assert!(shows(&app, "Add a game you like"));
    change(&mut app, |state| {
        state
            .profile_editor
            .as_mut()
            .expect("open")
            .board_games
            .found = Some(Ok(vec![ProfileGame {
            id: "9".into(),
            name: "Moss Garden".into(),
            ..Default::default()
        }]));
    });
    interact(&mut app, |ui| {
        ui.click("Moss Garden").expect("the game found");
    });
    let listed = |app: &App| {
        app.client
            .state()
            .profile_editor
            .as_ref()
            .expect("open")
            .board_list(BoardList::Played)
            .len()
    };
    assert_eq!(listed(&app), 1);
    // Escape closes the window, then the editor would be next.
    escape(&mut app);
    assert!(!shows(&app, "Add a game you like"));
    assert!(app.client.state().profile_editor.is_some());
    assert!(shows(&app, BAR), "it's saved with the profile");
    let _ = app.update(edit(EditorEvent::Board(Board::Remove(
        BoardList::Played,
        "9".into(),
    ))));
    assert_eq!(listed(&app), 0);
    assert!(!shows(&app, BAR), "back as Discord has it");
}

#[test]
fn the_avatars_menu_offers_the_last_ones() {
    use backcord_core::chat::{ProfilePicture, RecentAvatar, RecentAvatars};
    let mut app = open();
    let _ = app.update(edit(EditorEvent::Picture(ProfilePicture::Avatar)));
    assert!(shows(&app, "Change Avatar") && shows(&app, "Recent avatars"));
    assert!(!shows(&app, "Remove Avatar"), "she has none to remove");
    change(&mut app, |state| {
        state.profile_editor.as_mut().expect("open").recent_avatars =
            RecentAvatars::Loaded(vec![RecentAvatar {
                id: "7".into(),
                picture: "seven.webp".into(),
                animated: false,
                description: String::new(),
            }]);
    });
    let _ = app.update(edit(EditorEvent::RecentAvatar("7".into())));
    assert!(shows(&app, BAR), "worn once saved");
}

/// The avatar just chosen shows, and plays, in the previews of the windows
/// over the editor too, which drew its name's initial in its place.
#[test]
fn a_picked_avatar_plays_in_every_preview() {
    use crate::profile::name_style::Event as Style;
    use backcord_core::{
        application::PictureEdit,
        chat::{CollectibleKind, PickedPicture, Wardrobe},
    };
    let mut app = open();
    let face = super::animated_emoji();
    let avatar = PictureEdit::New(PickedPicture {
        mime: "image/gif",
        data: std::sync::Arc::from(&b"gif"[..]),
        preview: face.clone(),
        studio: None,
    });
    change(&mut app, |state| {
        let core = state.profile_editor.as_mut().expect("open");
        core.premium = 2;
        core.avatar = avatar;
        core.picture_edits += 1;
        core.wardrobe = Wardrobe::Loaded {
            owned: Vec::new(),
            shop: Vec::new(),
        };
    });
    // Whether the view shows it playing `side` across.
    let plays = |app: &App, side: u32| {
        super::redraw(app);
        let address = std::sync::Arc::as_ptr(&face) as usize;
        let shown = app.win.pictures.players.shown();
        shown
            .iter()
            .any(|key| key.0 == address && key.1.abs_diff(side) <= 1)
    };
    assert!(!plays(&app, 80) && !plays(&app, 32));
    let _ = app.update(edit(EditorEvent::Style(Style::Open)));
    for side in [80, 40, 32] {
        assert!(plays(&app, side), "{side} across, beside the name's style");
    }
    let _ = app.update(edit(EditorEvent::Style(Style::Close)));
    let _ = app.update(edit(EditorEvent::Wardrobe(Some(
        CollectibleKind::Decoration,
    ))));
    for side in [152, 40, 32] {
        assert!(plays(&app, side), "{side} across, in a decoration");
    }
    let _ = app.update(edit(EditorEvent::Wardrobe(Some(
        CollectibleKind::Nameplate,
    ))));
    assert!(plays(&app, 32), "on a nameplate");
}

/// A moving avatar and banner just chosen play on the card before they're
/// saved, and in the cropper before that.
#[test]
fn a_moving_picture_plays_before_its_saved() {
    use backcord_core::{
        application::PictureEdit,
        chat::{PickedPicture, ProfilePicture},
    };
    let mut app = open();
    let (face, banner, framed) = (
        super::animated_emoji(),
        super::animated_emoji(),
        super::animated_emoji(),
    );
    let picked = |preview: &std::sync::Arc<backcord_core::chat::Picture>| {
        PictureEdit::New(PickedPicture {
            mime: "image/gif",
            data: std::sync::Arc::from(&b"gif"[..]),
            preview: preview.clone(),
            studio: None,
        })
    };
    let (avatar_edit, banner_edit) = (picked(&face), picked(&banner));
    change(&mut app, |state| {
        let core = state.profile_editor.as_mut().expect("open");
        core.premium = 2;
        core.avatar = avatar_edit;
        core.banner = banner_edit;
        core.picture_edits += 1;
    });
    let plays = |app: &App, picture: &std::sync::Arc<backcord_core::chat::Picture>| {
        super::redraw(app);
        let address = std::sync::Arc::as_ptr(picture) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().any(|key| key.0 == address)
    };
    assert!(plays(&app, &face), "the avatar");
    assert!(plays(&app, &banner), "the banner");

    let _ = app.update(edit(EditorEvent::Picked(
        ProfilePicture::Avatar,
        None,
        "/moving.gif".into(),
    )));
    assert!(shows(&app, "Edit Avatar"), "framed with no plug-in on");
    assert!(shows(&app, "Loading…"));
    let editor = app.profiles.editor.get().expect("open");
    let round = editor.cropping().expect("the cropper is open");
    let _ = app.update(edit(EditorEvent::Crop(crate::crop_step::Event::Loaded(
        round,
        Some(Box::new(crate::crop_step::Ready::new(
            ProfilePicture::Avatar,
            framed.clone(),
        ))),
    ))));
    assert!(plays(&app, &framed), "in the cropper");
}

/// The cropper's words stay inside its card, off its edges, in Italian and
/// in windows from the least to one narrower than the picture's stage.
#[test]
fn the_croppers_words_stay_inside_its_card() {
    use backcord_core::chat::ProfilePicture;
    use iced_test::selector::Candidate;
    let _italian = backcord_iced_kit::i18n::italian_here();
    let mut app = open();
    let _ = app.update(edit(EditorEvent::Picked(
        ProfilePicture::Banner,
        None,
        "/moving.gif".into(),
    )));
    let editor = app.profiles.editor.get().expect("open");
    let round = editor.cropping().expect("the cropper is open");
    let _ = app.update(edit(EditorEvent::Crop(crate::crop_step::Event::Loaded(
        round,
        Some(Box::new(crate::crop_step::Ready::new(
            ProfilePicture::Banner,
            super::animated_emoji(),
        ))),
    ))));
    for (width, height) in [(1000.0, 600.0), (560.0, 480.0), (320.0, 640.0)] {
        app.shell.frame = iced::Size::new(width, height);
        crate::window_bar::fit_window(&mut app);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let dimmed = iced::widget::Id::new(crate::controls::DIMMED);
        let mut words: Vec<(String, iced::Rectangle)> = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            match candidate {
                Candidate::Text {
                    content, bounds, ..
                } if !content.trim().is_empty() => words.push((content.to_owned(), bounds)),
                // What's under the cropper's own dim isn't its.
                Candidate::Container { id: Some(id), .. } if *id == dimmed => words.clear(),
                _ => {}
            }
            None::<()>
        });
        assert!(words.iter().any(|(word, _)| word == "Modifica banner"));
        let card = f32::min(width - 48.0, 516.0);
        let left = (width - card) / 2.0;
        for (word, at) in words {
            assert!(
                at.x >= left + 12.0 && at.x + at.width <= left + card - 12.0,
                "{word:?} at {at:?} in a window {width} wide"
            );
        }
    }
}

/// Tab reaches the card's own texts and pictures, each by its name.
#[test]
fn tab_reaches_what_the_editors_card_opens() {
    let app = open();
    for words in [
        "Change Avatar",
        "Change Banner",
        "Display Name: Alice",
        "Set a custom status",
        "Add Connection",
    ] {
        let met = super::keyed(&app);
        assert!(
            met.iter()
                .any(|(said, _, topmost)| *topmost && said.contains(words)),
            "{words}: {met:?}"
        );
    }
}
