//! Someone's voice menu over their row, and their volumes
//! (`VolumeMenu`).

use backcord_core::{application::MenuChoice, chat::MemberChange, voice::Command};
use iced::{
    Element, Point, Task,
    widget::{column, operation},
};

use crate::call::Event;
use crate::{
    app::{App, Message, NOBODY},
    controls::{self, Check},
    fonts::BOLD,
    menus::{Menu, MenuAct, MenuRow},
};

/// Someone's volumes over their voice menu.
#[derive(Clone, Debug)]
pub struct Volumes {
    /// Their network id, which volumes are kept by, and name.
    pub person: String,
    pub name: String,
    /// They stream, which has a volume of its own.
    pub live: bool,
    pub voice: u32,
    pub stream: u32,
    /// A watched stream's menu: its volume alone.
    pub only_stream: bool,
    /// Their voice's pitch on its slider: [`PITCH_OFF`] is as it comes,
    /// each step a semitone up or down.
    pub pitch: u32,
    /// Upscale's Sharpness, in percent, while the menu offers Upscale.
    pub sharpness: Option<u32>,
    /// AI Upscale's strength, in percent, while the menu offers it (on
    /// the GPU).
    pub ai_strength: Option<u32>,
}

/// The pitch slider's middle, which leaves the voice as it comes; it goes
/// a semitone a step to twice this.
pub const PITCH_OFF: u32 = 12;

/// Someone's voice's pitch from their menu, in semitones from the
/// slider's middle; the drag's last is kept.
pub(in crate::call) fn person_pitch(app: &mut App, value: u32, done: bool) {
    let Some(volumes) = app.win.menu.as_mut().and_then(|menu| menu.volumes.as_mut()) else {
        return;
    };
    let value = value.min(2 * PITCH_OFF);
    volumes.pitch = value;
    let person = volumes.person.clone();
    let semitones = value as f32 - PITCH_OFF as f32;
    backcord_core::volume::set_pitch(&person, semitones);
    app.call.unkept_pitch = Some((person, semitones));
    if done {
        keep_pitch(app);
    }
}

/// Keeps the pitch last moved in someone's menu, if it isn't yet.
fn keep_pitch(app: &mut App) {
    let Some((person, semitones)) = app.call.unkept_pitch.take() else {
        return;
    };
    let kept = &mut app.layout.voice.pitches;
    if semitones == 0.0 {
        kept.remove(&person);
    } else {
        kept.insert(person, semitones);
    }
    crate::layout::store(app.client.root(), "pitches", &*kept);
}

/// Upscale's Sharpness from a menu's slider, in percent: every upscaled
/// picture follows it as it's dragged; the drag's last is kept.
pub(in crate::call) fn sharpness(app: &mut App, value: u32, done: bool) {
    let value = value.min(u32::from(crate::upscale::MOST_SHARPNESS)) as u8;
    if let Some(volumes) = app.win.menu.as_mut().and_then(|menu| menu.volumes.as_mut()) {
        volumes.sharpness = Some(u32::from(value));
    }
    crate::upscale::set_sharpness(value);
    if done {
        app.layout.voice.upscale_sharpness = Some(value);
        crate::layout::store(app.client.root(), "upscale_sharpness", value);
    }
}

/// AI Upscale's strength from a menu's slider, in percent: every AI
/// upscaled picture follows it from its next frame; the drag's last is
/// kept.
pub(in crate::call) fn ai_strength(app: &mut App, value: u32, done: bool) {
    let value = value.min(100) as u8;
    if let Some(volumes) = app.win.menu.as_mut().and_then(|menu| menu.volumes.as_mut()) {
        volumes.ai_strength = Some(u32::from(value));
    }
    crate::upscale::ai::set_strength(value);
    app.dirty = true;
    if done {
        app.layout.voice.ai_upscale_strength = Some(value);
        crate::layout::store(app.client.root(), "ai_upscale_strength", value);
    }
}

/// A camera's or stream's two Upscale rows, by its video's key: Upscale
/// and AI Upscale, each ticked while it's the one chosen. On the CPU
/// renderer AI Upscale is greyed, with why.
pub(crate) fn upscale_rows(
    app: &App,
    video: &str,
    (plain, ai): (&'static str, &'static str),
) -> [MenuRow; 2] {
    use crate::upscale::Kind;
    let chosen = app.call.upscaled.get(video).copied();
    let gpu = crate::renderer::gpu();
    [
        MenuRow {
            key: video.to_owned(),
            check: Check::Box(chosen == Some(Kind::Plain)),
            ..MenuRow::plain(MenuAct::Upscale, plain)
        },
        MenuRow {
            key: video.to_owned(),
            check: Check::Box(chosen == Some(Kind::Ai)),
            disabled: !gpu,
            subtitle: (!gpu)
                .then(|| backcord_iced_kit::i18n::tr("Requires the graphics card").into()),
            ..MenuRow::plain(MenuAct::AiUpscale, ai)
        },
    ]
}

/// A camera's or stream's AI Smoothness row, by its video's key: ticked
/// while it's on, with either Upscale or none. On the CPU renderer it's
/// greyed, with why.
pub(crate) fn smooth_row(app: &App, video: &str, label: &'static str) -> MenuRow {
    let gpu = crate::renderer::gpu();
    MenuRow {
        key: video.to_owned(),
        check: Check::Box(app.call.smoothed.contains(video)),
        disabled: !gpu,
        subtitle: (!gpu).then(|| backcord_iced_kit::i18n::tr("Requires the graphics card").into()),
        ..MenuRow::plain(MenuAct::Smooth, label)
    }
}

/// AI Smoothness of the video `video` ticked (`ticked`, or flipped when
/// None) from its menu, for this viewing of it only
/// ([`crate::call::viewing`]); the open menu's row follows. Off, what
/// the GPU kept for it goes.
pub(crate) fn choose_smooth(app: &mut App, video: &str, ticked: Option<bool>) {
    let on = ticked.unwrap_or(!app.call.smoothed.contains(video));
    if on {
        app.call.smoothed.insert(video.to_owned());
    } else {
        app.call.smoothed.remove(video);
    }
    if let Some(menu) = &mut app.win.menu {
        for row in menu
            .rows
            .iter_mut()
            .filter(|row| row.key == video && row.act == MenuAct::Smooth)
        {
            row.check = Check::Box(on);
        }
    }
    crate::smooth::keep_smoothed(&app.call.smoothed);
    if !on {
        let drawn = app.call.upscaled.contains_key(video);
        crate::upscale::gpu::let_go(video, !drawn, true);
    }
    crate::call::viewing::chosen(app, video);
    app.dirty = true;
}

/// Upscale (`kind`) of the video `video` ticked (`ticked`, or flipped
/// when None) from its menu, for this viewing of it only
/// ([`crate::call::viewing`]): one Upscale at a time, so choosing one
/// takes the other off, and the open menu's rows follow.
pub(crate) fn choose_upscale(
    app: &mut App,
    video: &str,
    kind: crate::upscale::Kind,
    ticked: Option<bool>,
) {
    use crate::upscale::Kind;
    let chosen = app.call.upscaled.get(video).copied();
    if ticked.unwrap_or(chosen != Some(kind)) {
        app.call.upscaled.insert(video.to_owned(), kind);
    } else if chosen == Some(kind) {
        app.call.upscaled.remove(video);
    }
    let chosen = app.call.upscaled.get(video).copied();
    if let Some(menu) = &mut app.win.menu {
        for row in menu.rows.iter_mut().filter(|row| row.key == video) {
            let of = match row.act {
                MenuAct::Upscale => Kind::Plain,
                MenuAct::AiUpscale => Kind::Ai,
                _ => continue,
            };
            row.check = Check::Box(chosen == Some(of));
        }
    }
    crate::upscale::keep_upscaled(&app.call.upscaled);
    if chosen.is_none() && !app.call.smoothed.contains(video) {
        crate::upscale::gpu::let_go(video, true, false);
    }
    crate::call::viewing::chosen(app, video);
    app.dirty = true;
}

/// Someone's voice or stream volume from their menu: where the slider
/// shows the default is the default, which isn't a whole number for a
/// stream; the drag's last is kept.
pub(in crate::call) fn person_volume(app: &mut App, stream: bool, value: u32, done: bool) {
    use backcord_core::volume::{self, Kind};
    // Without its menu, `keep_volume` has kept it.
    let Some(volumes) = app.win.menu.as_mut().and_then(|menu| menu.volumes.as_mut()) else {
        return;
    };
    let value = value.min(volume::MOST);
    if stream {
        volumes.stream = value;
    } else {
        volumes.voice = value;
    }
    let person = volumes.person.clone();
    let kind = if stream { Kind::Stream } else { Kind::Voice };
    let default = kind.default_gain();
    let gain = if value == volume::to_slider(default).round() as u32 {
        default
    } else {
        volume::from_slider(value as f32)
    };
    volume::set(kind, &person, gain);
    // Their other volume, turned just before: the wheel says it's left there
    // only once it's still, which it may never be.
    let moved = Some((stream, person));
    if app.call.unkept_volume != moved {
        keep_volume(app);
    }
    app.call.unkept_volume = moved;
    if done {
        keep_volume(app);
    }
}

/// Keeps the volume last moved in someone's menu, if it isn't yet.
fn keep_volume(app: &mut App) {
    use backcord_core::volume::{self, Kind};
    let Some((stream, person)) = app.call.unkept_volume.take() else {
        return;
    };
    let kind = if stream { Kind::Stream } else { Kind::Voice };
    let gain = volume::get(kind, &person);
    let voice = &mut app.layout.voice;
    let (kept, key) = if stream {
        (&mut voice.stream_volumes, "stream_volumes")
    } else {
        (&mut voice.volumes, "volumes")
    };
    if gain == kind.default_gain() {
        kept.remove(&person);
    } else {
        kept.insert(person, gain);
    }
    crate::layout::store(app.client.root(), key, &*kept);
}

/// Someone's menu gone while their volume moved, or another of its sliders,
/// as Escape in a drag or the wheel just turned leaves it: what was heard
/// last is kept.
pub fn keep_left_volume(app: &mut App) {
    crate::call::keep_left_slider(app);
    let shown = |person: &String| {
        app.win
            .menu
            .as_ref()
            .and_then(|menu| menu.volumes.as_ref())
            .is_some_and(|volumes| volumes.person == *person)
    };
    let volume = app.call.unkept_volume.as_ref();
    let volume = volume.is_some_and(|(_, person)| !shown(person));
    let pitch = app.call.unkept_pitch.as_ref();
    let pitch = pitch.is_some_and(|(person, _)| !shown(person));
    if volume {
        keep_volume(app);
    }
    if pitch {
        keep_pitch(app);
    }
}

/// Someone's menu in a call: their volumes, while they're someone else,
/// over what one may do with them there.
pub(in crate::call) fn open_voice_menu(
    app: &mut App,
    room: String,
    user: String,
    at: Point,
) -> Task<Message> {
    let state = app.client.state();
    let in_call = state
        .voice
        .participants
        .iter()
        .find(|person| person.person == user || person.id == user);
    let listed = app.client.app.voice_person(&room, &user);
    let person = in_call.map_or(user.clone(), |person| person.person.clone());
    // Their tile's videos go by their place in the call, which on Matrix
    // isn't their user id.
    let tile = in_call.map_or_else(|| person.clone(), |person| person.id.clone());
    let local = in_call.is_some_and(|person| person.local);
    let name = in_call
        .map(|person| person.user.clone())
        .or_else(|| listed.map(|person| person.name.clone()))
        .unwrap_or_default();
    let live = in_call.map_or(listed.is_some_and(|person| person.streaming), |person| {
        person.streaming
    });
    // What this account just asked, before Discord says it back.
    let asked = |deafen| state.asked_voice.of(&room, &person, deafen);
    let server_muted =
        asked(false).unwrap_or_else(|| listed.is_some_and(|person| person.server_muted));
    let server_deafened =
        asked(true).unwrap_or_else(|| listed.is_some_and(|person| person.server_deafened));
    let slider = |kind| {
        backcord_core::volume::to_slider(backcord_core::volume::get(kind, &person)).round() as u32
    };
    let upscales = app.video.has(&tile) || app.video.has(&format!("stream:{tile}"));
    let volumes = (!local).then(|| Volumes {
        person: person.clone(),
        name,
        live,
        voice: slider(backcord_core::volume::Kind::Voice),
        stream: slider(backcord_core::volume::Kind::Stream),
        only_stream: false,
        pitch: (backcord_core::volume::pitch(&person) + PITCH_OFF as f32).round() as u32,
        sharpness: upscales.then(|| u32::from(crate::upscale::sharpness())),
        ai_strength: (upscales && crate::renderer::gpu())
            .then(|| u32::from(crate::upscale::ai::strength())),
    });
    let core = &app.client.app;
    // In the core's order, unlike the person menu's.
    let mut choices = core.voice_person_choices(&room, &person);
    // Follow, as in their other menus: after Profile, Mention, Message and
    // Call.
    if !local && crate::person_menu::offers_follow(app, &person) {
        let at = choices
            .iter()
            .rposition(|choice| crate::person_menu::discord_rank(*choice) <= 4)
            .map_or(0, |at| at + 1);
        choices.insert(at, MenuChoice::FollowVoice);
    }
    // Their camera, which this account may stop showing, in a call that
    // isn't a server's too (a DM's), where the core offers no voice rows.
    if !local && in_call.is_some() && !choices.contains(&MenuChoice::DisableVideo) {
        let at = choices
            .iter()
            .rposition(|choice| crate::place_menus::group_of(*choice) == 8)
            .map_or(choices.len(), |at| at + 1);
        choices.insert(at, MenuChoice::DisableVideo);
    }
    let video_off = video_hidden(app, &person);
    let following = state.following.as_deref() == Some(person.as_str());
    let developer = app.layout.developer_mode;
    let voice = &state.voice;
    let mut group = None;
    let rows: Vec<MenuRow> = choices
        .into_iter()
        .filter(|choice| developer || *choice != MenuChoice::CopyId)
        .map(|choice| {
            let starts = crate::place_menus::group_of(choice);
            let separated = group.replace(starts).is_some_and(|last| last != starts);
            let ticked = match choice {
                MenuChoice::LocalMute => Some(backcord_core::volume::muted(&person)),
                MenuChoice::SoundboardMute => {
                    Some(backcord_core::volume::soundboard_muted(&person))
                }
                MenuChoice::BypassEffects => Some(backcord_core::volume::effects_bypassed(&person)),
                MenuChoice::SelfMute => Some(voice.muted),
                MenuChoice::SelfDeafen => Some(voice.deafened),
                MenuChoice::ServerMute => Some(server_muted),
                MenuChoice::ServerDeafen => Some(server_deafened),
                MenuChoice::FollowVoice => Some(following),
                MenuChoice::MarkUser => Some(backcord_core::backcord_discord::local_names::marked(
                    &person,
                )),
                _ => None,
            };
            let label = if choice == MenuChoice::DisableVideo && video_off {
                backcord_iced_kit::i18n::tr("Enable Video")
            } else {
                crate::place_menus::label(choice)
            };
            let mut row = MenuRow {
                icon: Some(video_icon(choice, video_off)),
                danger: crate::person_menu::danger(choice),
                separated,
                check: ticked.map_or(Check::None, Check::Box),
                ..MenuRow::plain(MenuAct::Person(choice), label)
            };
            crate::person_menu::submenu(
                core,
                &mut row,
                choice,
                Some(&person),
                state.selected.as_deref(),
                Some((&room, &person)),
            );
            row.disabled = !(crate::person_menu::acts(choice)
                || ticked.is_some()
                || matches!(
                    choice,
                    MenuChoice::Disconnect | MenuChoice::InviteToSpeak | MenuChoice::MoveToAudience
                )
                || !row.submenu.is_empty());
            row
        })
        .collect();
    // While they're live, their stream's sound can be muted from here too,
    // under muting their voice.
    let mut rows = rows;
    if live && !local {
        let under = rows
            .iter()
            .position(|row| row.act == MenuAct::Person(MenuChoice::LocalMute))
            .map_or(rows.len(), |at| at + 1);
        rows.insert(
            under,
            MenuRow {
                key: person.clone(),
                check: Check::Box(backcord_core::volume::stream_muted(&person)),
                ..MenuRow::plain(
                    MenuAct::MuteStream,
                    backcord_iced_kit::i18n::tr("Mute Stream"),
                )
            },
        );
    }
    // Their camera and stream, while they show, can be upscaled from here,
    // by Upscale or AI Upscale: drawn larger than they come, each frame is
    // made at its drawn size and sharpened. And smoothed by AI Smoothness,
    // with either or alone.
    for (video, labels, smooth) in [
        (
            tile.clone(),
            (
                backcord_iced_kit::i18n::tr("Upscale Camera"),
                backcord_iced_kit::i18n::tr("AI Upscale Camera"),
            ),
            backcord_iced_kit::i18n::tr("AI Smoothness Camera"),
        ),
        (
            format!("stream:{tile}"),
            (
                backcord_iced_kit::i18n::tr("Upscale Stream"),
                backcord_iced_kit::i18n::tr("AI Upscale Stream"),
            ),
            backcord_iced_kit::i18n::tr("AI Smoothness Stream"),
        ),
    ] {
        if app.video.has(&video) {
            rows.extend(upscale_rows(app, &video, labels));
            rows.push(smooth_row(app, &video, smooth));
        }
    }
    // Their stream, or their camera, in a window of its own.
    for (video, label) in [
        (
            format!("stream:{tile}"),
            backcord_iced_kit::i18n::tr("Pop Out Stream"),
        ),
        (tile, backcord_iced_kit::i18n::tr("Pop Out User")),
    ] {
        if app.video.has(&video) {
            rows.push(MenuRow {
                key: video,
                ..MenuRow::plain(MenuAct::PopOut, label)
            });
        }
    }
    // Their verification, while the call is end-to-end encrypted, as
    // Discord's person menu offers it: the call's details on Privacy.
    if !local && in_call.is_some() && state.voice.end_to_end {
        rows.push(MenuRow {
            key: person.clone(),
            ..MenuRow::plain(
                MenuAct::VerifyEncryption,
                backcord_iced_kit::i18n::tr("Verify End-to-End Encryption"),
            )
        });
    }
    // The call's grid, from any tile in it, as Phoenix's call menus have
    // it: one's own Show My Own Camera, then Show Non-Video Participants
    // and Hide Names.
    if in_call.is_some() {
        let grid = &app.layout.voice;
        let choices = [
            (
                GRID_OWN,
                backcord_iced_kit::i18n::tr("Show My Own Camera"),
                grid.show_self_video.unwrap_or(true),
            ),
            (
                GRID_NON_VIDEO,
                backcord_iced_kit::i18n::tr("Show Non-Video Participants"),
                grid.show_non_video.unwrap_or(true),
            ),
            (
                GRID_NAMES,
                backcord_iced_kit::i18n::tr("Hide Names"),
                grid.hide_tile_names,
            ),
        ];
        let mut first = true;
        for (key, label, ticked) in choices {
            if key == GRID_OWN && !local {
                continue;
            }
            rows.push(MenuRow {
                key: key.to_owned(),
                separated: std::mem::take(&mut first),
                check: Check::Box(ticked),
                ..MenuRow::plain(MenuAct::Grid, label)
            });
        }
    }
    if rows.is_empty() && volumes.is_none() {
        return Task::none();
    }
    app.win.menu = Some(Menu {
        place: Some(person.clone()),
        voice: Some((room, person)),
        volumes,
        ..Menu::new(at, rows)
            .width(crate::menus::FIELD_WIDTH)
            .folding("voice")
    });
    crate::menu_folds::refold(app);
    operation::focus(NOBODY)
}

/// The call grid's choices in a voice menu, by their rows' keys.
const GRID_OWN: &str = "own";
const GRID_NON_VIDEO: &str = "non_video";
const GRID_NAMES: &str = "names";

/// One of the call grid's choices from a voice menu, `on` or flipped,
/// kept in `layout.json`: this account's own tile while it films, those
/// without a camera showing, the names on people's tiles.
pub fn grid_choice(app: &mut App, key: &str, on: Option<bool>) {
    let root = app.client.root().to_owned();
    let grid = &mut app.layout.voice;
    match key {
        GRID_OWN => {
            let on = on.unwrap_or(!grid.show_self_video.unwrap_or(true));
            grid.show_self_video = Some(on);
            crate::layout::store(&root, "show_self_video", on);
        }
        GRID_NON_VIDEO => {
            let on = on.unwrap_or(!grid.show_non_video.unwrap_or(true));
            grid.show_non_video = Some(on);
            crate::layout::store(&root, "show_non_video", on);
        }
        GRID_NAMES => {
            let on = on.unwrap_or(!grid.hide_tile_names);
            grid.hide_tile_names = on;
            crate::layout::store(&root, "hide_tile_names", on);
        }
        _ => return,
    }
    // A tile gone that was large gives the grid back.
    crate::call::stage::keep_focus(app);
    crate::call::stage::place_videos(app);
}

/// A row's icon, where Enable Video shows the camera on.
pub(crate) fn video_icon(choice: MenuChoice, video_off: bool) -> crate::pictures::Icon {
    if choice == MenuChoice::DisableVideo && video_off {
        crate::pictures::Icon::Video
    } else {
        crate::place_menus::icon(choice)
    }
}

/// Shows `person`'s camera again, or stops: their tile shows their
/// picture, and the call is asked for it no more, as Discord's Disable
/// Video. Kept by their Discord or Matrix id, across calls.
pub fn show_video(app: &mut App, person: &str, shown: bool) {
    let default_off = app.layout.prefs.disable_cameras.unwrap_or(false);
    let voice = &mut app.layout.voice;
    if shown {
        voice.video_off_people.remove(person);
        // Disable Cameras: theirs shows from now on.
        if default_off {
            voice.video_on_people.insert(person.to_owned());
        }
    } else {
        voice.video_off_people.insert(person.to_owned());
        voice.video_on_people.remove(person);
    }
    crate::layout::store(
        app.client.root(),
        "video_off_people",
        &voice.video_off_people,
    );
    crate::layout::store(app.client.root(), "video_on_people", &voice.video_on_people);
    // Without a camera their tile may be hidden: large, it gives the grid
    // back.
    crate::call::stage::keep_focus(app);
    crate::call::stage::place_videos(app);
}

/// Mutes `user` for this account alone, or unmutes them, and keeps it.
pub fn local_mute(app: &mut App, user: &str, muted: bool) {
    backcord_core::volume::mute(user, muted);
    let people = &mut app.layout.voice.muted_people;
    if muted {
        people.insert(user.to_owned());
    } else {
        people.remove(user);
    }
    crate::layout::store(app.client.root(), "muted_people", &*people);
}

/// Whether `person`'s camera is off here: Disable Video turned it off, or
/// Disable Cameras keeps everyone's off but those it lets through.
pub fn video_hidden(app: &App, person: &str) -> bool {
    let voice = &app.layout.voice;
    voice.video_off_people.contains(person)
        || (app.layout.prefs.disable_cameras.unwrap_or(false)
            && !voice.video_on_people.contains(person))
}

/// A row of someone's voice menu: a checkbox's new state, or what the
/// person menu does.
pub fn choose_voice(
    app: &mut App,
    room: String,
    user: String,
    choice: MenuChoice,
    ticked: Option<bool>,
) -> Task<Message> {
    use backcord_core::application::Action;
    let root = app.client.root().to_owned();
    let member = |change| Action::ChangeMember {
        place: room.clone(),
        user: user.clone(),
        change,
    };
    let action = match (choice, ticked) {
        (MenuChoice::LocalMute, Some(muted)) => {
            local_mute(app, &user, muted);
            None
        }
        (MenuChoice::SoundboardMute, Some(muted)) => {
            backcord_core::volume::mute_soundboard(&user, muted);
            let people = &mut app.layout.voice.soundboard_muted_people;
            if muted {
                people.insert(user.clone());
            } else {
                people.remove(&user);
            }
            crate::layout::store(&root, "soundboard_muted_people", &*people);
            None
        }
        (MenuChoice::DisableVideo, _) => {
            show_video(app, &user, video_hidden(app, &user));
            None
        }
        (MenuChoice::BypassEffects, Some(bypassed)) => {
            backcord_core::volume::bypass_effects(&user, bypassed);
            let people = &mut app.layout.voice.effects_bypassed_people;
            if bypassed {
                people.insert(user.clone());
            } else {
                people.remove(&user);
            }
            crate::layout::store(&root, "effects_bypassed_people", &*people);
            None
        }
        (MenuChoice::SelfMute, Some(muted)) => Some(Action::Voice(Command::Mute(muted))),
        (MenuChoice::SelfDeafen, Some(deafened)) => Some(Action::Voice(Command::Deafen(deafened))),
        (MenuChoice::ServerMute, Some(mute)) => Some(member(MemberChange::ServerMute(mute))),
        (MenuChoice::ServerDeafen, Some(deaf)) => Some(member(MemberChange::ServerDeafen(deaf))),
        (MenuChoice::Disconnect, _) => Some(member(MemberChange::Move(None))),
        (MenuChoice::InviteToSpeak, _) => Some(Action::StageChannel(
            backcord_core::application::StageInput::Invite(user.clone()),
        )),
        (MenuChoice::MoveToAudience, _) => {
            use backcord_core::application::StageInput;
            let own = app.client.state().voice.participants.iter();
            let own = own.filter(|person| person.local);
            Some(Action::StageChannel(
                if own.map(|person| &person.id).any(|id| *id == user) {
                    StageInput::ToAudience
                } else {
                    StageInput::MoveToAudience(user.clone())
                },
            ))
        }
        // In the group DM whose call it is, which may not be the one open.
        (MenuChoice::RemoveFromGroup | MenuChoice::MakeGroupOwner, _) => {
            Some(Action::AskGroupMember {
                room: room.clone(),
                user: user.clone(),
                remove: choice == MenuChoice::RemoveFromGroup,
            })
        }
        _ => {
            return crate::person_menu::choose_person(
                app,
                user,
                crate::person_menu::CONTEXT_MENU,
                choice,
                ticked,
            );
        }
    };
    match action {
        Some(action) => {
            app.client.dispatch(action);
            app.sync()
        }
        None => Task::none(),
    }
}

/// How many places Tab goes among in [`volumes_view`]: each slider, and the
/// number typed beside a volume's.
pub(crate) fn volume_controls(volumes: &Volumes) -> usize {
    let voice = if volumes.only_stream { 0 } else { 3 };
    let stream = if volumes.live { 2 } else { 0 };
    let upscale = [volumes.sharpness, volumes.ai_strength];
    voice + stream + upscale.iter().flatten().count()
}

/// Someone's volumes: their name, then their voice's slider, and their
/// stream's while they share.
pub fn volumes_view<'a>(ctx: crate::ctx::Ctx<'a>, volumes: &'a Volumes) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let slider = |label, stream: bool, value| {
        // A stream's plays at its own default unless it's chosen.
        let kind = if stream {
            backcord_core::volume::Kind::Stream
        } else {
            backcord_core::volume::Kind::Voice
        };
        let reset = backcord_core::volume::to_slider(kind.default_gain()).round() as u32;
        controls::slider(label, value, backcord_core::volume::MOST, move |value| {
            Message::Call(Event::Volume(stream, value, false))
        })
        .on_release(Message::Call(Event::Volume(stream, value, true)))
        .typed(move |value| Message::Call(Event::Volume(stream, value, true)))
        .resets(reset)
        .wheels()
        .view(theme)
    };
    let mut panel = column![
        crate::elide::elide(volumes.name.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text),
    ]
    .spacing(12)
    .padding(12);
    if !volumes.only_stream {
        panel = panel.push(slider(
            backcord_iced_kit::i18n::tr("User volume"),
            false,
            volumes.voice,
        ));
        let semitones = volumes.pitch as i32 - PITCH_OFF as i32;
        let shown = if semitones == 0 {
            backcord_iced_kit::i18n::tr("Off").to_owned()
        } else {
            format!("{semitones:+}")
        };
        panel = panel.push(
            controls::slider(
                backcord_iced_kit::i18n::tr("Voice pitch (semitones)"),
                volumes.pitch,
                2 * PITCH_OFF,
                |value| Message::Call(Event::Pitch(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(shown)
            .on_release(Message::Call(Event::Pitch(volumes.pitch, true)))
            .view(theme),
        );
    }
    if volumes.live {
        panel = panel.push(slider(
            backcord_iced_kit::i18n::tr("Stream volume"),
            true,
            volumes.stream,
        ));
    }
    // How strongly Upscale sharpens their camera and stream, and every
    // other upscaled.
    if let Some(sharpness) = volumes.sharpness {
        panel = panel.push(
            controls::slider(
                backcord_iced_kit::i18n::tr("Sharpness"),
                sharpness,
                u32::from(crate::upscale::MOST_SHARPNESS),
                |value| Message::Call(Event::Sharpness(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(format!("{sharpness}%"))
            .on_release(Message::Call(Event::Sharpness(sharpness, true)))
            .view(theme),
        );
    }
    // How far AI Upscale takes their camera and stream's luma to its
    // network's, and every other AI upscaled.
    if let Some(strength) = volumes.ai_strength {
        panel = panel.push(
            controls::slider(
                backcord_iced_kit::i18n::tr("AI Strength"),
                strength,
                100,
                |value| Message::Call(Event::AiStrength(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(format!("{strength}%"))
            .on_release(Message::Call(Event::AiStrength(strength, true)))
            .view(theme),
        );
    }
    panel.into()
}
