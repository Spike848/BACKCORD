//! What opens from the call's controls, above the control: the device menus
//! (with the microphone's level and noise suppression), the share menu, the
//! soundboard; and someone's voice menu, their volumes over their rows.

use std::{borrow::Cow, rc::Rc};

use backcord_core::{meter::InputMeter, voice::Command};
use iced::{
    Element, Point, Task,
    widget::{container, opaque, operation},
};

use super::Popup;
use crate::{
    app::{App, Message, NOBODY},
    controls::{Check, Item, menu_panel},
    pictures::Icon,
    widgets::{Anchor, Place, press::Role},
};

pub mod camera;
pub mod device;
pub mod henchmen;
pub mod limit;
pub mod person;
pub mod quality;
pub mod room;
pub mod share;
pub mod soundboard;
use device::DEVICE_WIDTH;
pub use device::device_rows;
pub use person::Volumes;
#[cfg(test)]
pub use share::Listing;
use share::{LIVE_WIDTH, list_sources};
pub use share::{Share, ShareEvent};
pub(crate) use soundboard::SOUNDBOARD_WIDTH;

/// The soundboard's whole width, its rail beside it.
pub(crate) const SOUNDBOARD_SPAN: f32 = SOUNDBOARD_WIDTH + soundboard::BOARD_RAIL;

pub(super) fn open_popup(app: &mut App, popup: Popup) -> Task<Message> {
    // A second click closes it, or cancels the share menu's listing.
    let listing = popup == Popup::Share && app.call.share_listing.is_some();
    // The soundboard's button closes the soundboard its See All opened.
    let board = popup == Popup::QuickSounds && app.call.popup == Some(Popup::Soundboard);
    if app.call.popup == Some(popup) || listing || board {
        close_popup(app);
        return Task::none();
    }
    close_popup(app);
    if popup == Popup::Link {
        backcord_core::backcord_discord::devtools::event(
            backcord_core::backcord_discord::devtools::Kind::Impression,
            "rtc_panel_viewed",
            "Call",
            &[],
        );
    }
    match popup {
        Popup::Input | Popup::Output => {
            app.client
                .dispatch(backcord_core::application::Action::Voice(Command::Devices));
            if popup == Popup::Input {
                let microphone = app.client.state().voice.microphone.clone();
                app.call.meter = crate::hardening::mic_refused(app)
                    .is_none()
                    .then(|| Rc::new(InputMeter::start(microphone.as_deref())));
            }
            app.call.popup = Some(popup);
        }
        Popup::Soundboard | Popup::QuickSounds => {
            let pictures: Vec<String> = app
                .client
                .state()
                .voice
                .soundboard
                .iter()
                .flat_map(|groups| groups.iter())
                .flat_map(|group| &group.sounds)
                .filter_map(|sound| sound.picture.clone())
                .collect();
            if !pictures.is_empty() {
                app.client
                    .dispatch(backcord_core::application::Action::LoadPictures(pictures));
            }
            app.call.popup = Some(popup);
            if popup == Popup::QuickSounds {
                return Task::batch([app.sync(), operation::focus(NOBODY)]);
            }
            // It opens with its search empty and taking the keys, as
            // Discord's, so typing finds a sound at once.
            app.call.board_query.reset("");
            app.call.board_keyed = None;
            app.call.board_scroll = 0.0;
            return Task::batch([app.sync(), operation::focus(soundboard::BOARD_FIELD)]);
        }
        // Shown once its sources are listed, so it opens at its height;
        // meanwhile it's as good as open (Escape or a click elsewhere
        // cancels it).
        Popup::Share => {
            app.call.listings += 1;
            app.call.share_listing = Some(app.call.listings);
            return Task::batch([list_sources(app.call.listings), operation::focus(NOBODY)]);
        }
        Popup::Link => {
            app.call.popup = Some(popup);
            crate::call::details::read_link(app);
            return Task::none();
        }
        Popup::Live | Popup::Limit | Popup::More => app.call.popup = Some(popup),
        Popup::Henchmen => {
            app.client
                .dispatch(backcord_core::application::Action::Henchmen(
                    backcord_core::application::HenchInput::List,
                ));
            app.call.popup = Some(popup);
        }
        Popup::Activities => {
            app.call.popup = Some(popup);
            return Task::batch([
                crate::call::activities::opened(app),
                app.sync(),
                operation::focus(crate::call::activities::SEARCH),
            ]);
        }
        Popup::Room => {
            room::place_newcomers(app);
            app.call.popup = Some(popup);
        }
        Popup::Camera => {
            app.client
                .dispatch(backcord_core::application::Action::Voice(Command::Devices));
            app.call.popup = Some(popup);
        }
    }
    Task::batch([app.sync(), operation::focus(NOBODY)])
}

/// More goes with what it's for: once the row holds all its buttons, or the
/// call no longer shows. Left open unseen, it would take the keys.
pub(crate) fn follow_more(app: &mut App) {
    if app.call.popup == Some(Popup::More) && !crate::call::stage::more_shown(app) {
        close_popup(app);
    }
}

pub fn close_popup(app: &mut App) {
    let link = app.call.popup == Some(Popup::Link);
    app.call.popup = None;
    if link {
        app.call.details.tab = super::LinkTab::Connection;
        app.call.details.debug = false;
        app.call.details.debug_tab = super::DebugTab::Overview;
        app.call.details.filter.clear();
        crate::call::details::read_link(app);
    }
    app.call.share = None;
    app.call.share_listing = None;
    // Opened again, "Sound from" asks who plays sound anew.
    app.call.stream_apps = None;
    app.call.board_menu = None;
    app.call.board_keyed = None;
    app.call.board_volume_open = false;
    soundboard::forget_words();
    // Volumes still moving as it closes stay where they were heard last.
    if let Some(value) = app.call.board_volume.take() {
        app.client
            .dispatch(backcord_core::application::Action::SoundboardVolume(
                value as f32,
            ));
    }
    device::keep_left_volume(app);
    super::keep_left_slider(app);
    app.call.hench_menu = None;
    app.call.listing = false;
    app.call.meter = None;
    // A face held on Room mode's square is let go where it is.
    room::room_event(app, room::RoomEvent::Drop);
    stop_mic_test(app);
}

/// Ends the input menu's mic test, if it runs: the call it deafened hears
/// again.
pub fn stop_mic_test(app: &mut App) {
    if app.call.mic_test.take().is_none() {
        return;
    }
    // Whether or not the backend has said the call is deafened yet.
    if std::mem::take(&mut app.call.mic_test_deafened) && app.client.state().voice.active() {
        app.client
            .dispatch(backcord_core::application::Action::Voice(
                backcord_core::voice::Command::Deafen(false),
            ));
    }
}

/// The popup open from a control, above it.
pub fn call_popup_view<'a>(app: &'a App) -> Option<Element<'a, Message>> {
    let ctx = app.ctx();
    let popup = ctx.call.popup?;
    let (panel, width) = match popup {
        Popup::Input => (
            crate::call::popups::device::device_menu(ctx, true),
            DEVICE_WIDTH,
        ),
        Popup::Output => (
            crate::call::popups::device::device_menu(ctx, false),
            DEVICE_WIDTH,
        ),
        // A window over the call, dimmed under it, as Discord's.
        Popup::Share => {
            let share = ctx.call.share.as_ref()?;
            return Some(opaque(iced::widget::stack![
                crate::controls::dimmed(Message::Call(super::Event::Close), crate::sheet::DIM),
                container(opaque(crate::call::popups::share::share_menu(ctx, share)))
                    .center(iced::Length::Fill),
            ]));
        }
        Popup::Live => {
            ctx.state.voice.sharing.as_ref()?;
            (crate::call::popups::share::live_menu(ctx), LIVE_WIDTH)
        }
        Popup::Camera => (
            crate::call::popups::camera::camera_menu(ctx),
            camera::CAMERA_WIDTH,
        ),
        Popup::Limit => (
            crate::call::popups::limit::limit_menu(ctx),
            limit::LIMIT_WIDTH,
        ),
        Popup::Room => (room::room_menu(ctx), room::ROOM_WIDTH),
        // Gone once the call is wide enough for all it lists.
        Popup::More => (
            crate::call::stage::more_menu(app)?,
            crate::call::stage::MORE_WIDTH,
        ),
        Popup::Henchmen => (henchmen::henchmen_menu(ctx), henchmen::HENCHMEN_WIDTH),
        Popup::Activities => (
            crate::call::activities::menu(ctx),
            crate::call::activities::WIDTH,
        ),
        Popup::Soundboard => (
            crate::call::popups::soundboard::soundboard(ctx),
            SOUNDBOARD_SPAN,
        ),
        Popup::QuickSounds => (
            crate::call::popups::soundboard::quick_sounds(ctx),
            SOUNDBOARD_WIDTH,
        ),
        // Under its signal, or above it without room.
        Popup::Link => {
            let spot = ctx.call.spot.get();
            return Some(
                Place::new(
                    opaque(crate::call::details::link_card(ctx)),
                    spot.position(),
                    8.0,
                )
                .anchor(Anchor::Span(spot.height))
                .into(),
            );
        }
    };
    let spot = ctx.call.spot.get();
    // The frosted background under the panel's see-through ground.
    let panel = backcord_iced_kit::widgets::frost::Frost::new(
        [8.0; 4],
        container(panel)
            .width(width)
            .style(menu_panel(ctx.look.theme)),
    );
    // The soundboard grows as it opens, as Phoenix's does (with its
    // animations on); the menus show at once.
    let panel: Element<'a, Message> = if matches!(popup, Popup::Soundboard | Popup::QuickSounds) {
        crate::widgets::motion::grow(opaque(panel))
    } else {
        opaque(panel)
    };
    Some(
        Place::new(panel, Point::new(spot.x - 6.0, spot.y - 6.0), 8.0)
            .anchor(Anchor::Bottom)
            .into(),
    )
}

/// A row of a popup, lit under the pointer, which Tab and the arrows reach.
pub(super) fn popup_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: impl Into<Cow<'a, str>>,
    subtitle: Option<Cow<'a, str>>,
    icon: Option<Icon>,
    check: Check,
    press: Option<Message>,
) -> Element<'a, Message> {
    let item = Item {
        picture: None,
        label: label.into(),
        icon,
        danger: false,
        slot: false,
        disabled: press.is_none(),
        subtitle,
        check,
    };
    let role = match check {
        Check::Box(on) => Role::Switch(on),
        Check::Submenu | Check::Fold(_) => Role::Button,
        Check::None | Check::Current => Role::Option {
            chosen: check == Check::Current,
        },
    };
    ctx.look
        .choice_item(item, role, press.unwrap_or(Message::Nothing))
}
