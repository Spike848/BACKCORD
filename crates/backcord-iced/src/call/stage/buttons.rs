//! The call's buttons in a row under its stage, or over it full screen, and
//! how they fit the call's width: closer together, then smaller, then the
//! less used ones behind More, which lists them. The red button that leaves
//! the call keeps its whole size at every width.

use std::borrow::Cow;

use backcord_core::{application::StageRole, voice};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{button, column, container, mouse_area, row, stack},
};

use super::{
    CONTROLS_HEIGHT, blur_button, can_share, corner_watched, effects_offered, full_shown,
    stage_size, theatre_room, theatre_shown,
};
use crate::{
    app::{App, Message},
    call::{Event, Popup, popups::popup_row, voice_ready},
    controls::{self, Check, ROUND, ROUND_GLYPH},
    pictures::Icon,
    style::faded,
    widgets::press::key_button,
};

/// How wide the red buttons are where there's room; the one that leaves is
/// at every width.
const WIDE: f32 = 76.0;
/// How large the round ones are once the row is tight.
const SMALL: f32 = 44.0;
/// The room at each side of the row, and between the button at its right
/// and the edge.
const EDGE: f32 = 16.0;
/// How wide Blur stream is with its words.
const BLUR_WORDS: f32 = 170.0;
/// How wide More's list is.
pub const MORE_WIDTH: f32 = 260.0;

/// A round button's place among them, the less used first: that's the order
/// they go behind More in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Still,
    Freeze,
    StreamMenu,
    Limit,
    Henchmen,
    Room,
    Full,
    Effects,
    Sounds,
    Mark,
    Draw,
    Pause,
    Blur,
    Share,
    Camera,
}

/// One of the call's round buttons, in the row or a line of More's list.
pub struct Control {
    rank: Rank,
    icon: Icon,
    label: Cow<'static, str>,
    /// Its ground while what it does is on.
    lit: Option<Color>,
    press: Option<Event>,
    /// What a right click opens.
    menu: Option<Event>,
    /// Its press opens a popup above it.
    opens: bool,
}

impl Control {
    fn new(rank: Rank, icon: Icon, label: impl Into<Cow<'static, str>>, press: Event) -> Self {
        Self {
            rank,
            icon,
            label: label.into(),
            lit: None,
            press: Some(press),
            menu: None,
            opens: false,
        }
    }

    fn lit(mut self, lit: Option<Color>) -> Self {
        self.lit = lit;
        self
    }

    /// Takes a press only while `ready`.
    fn when(mut self, ready: bool) -> Self {
        self.press = self.press.filter(|_| ready);
        self
    }

    fn opens(mut self) -> Self {
        self.opens = true;
        self
    }

    /// The button, `side` across.
    fn view(self, app: &App, side: f32) -> Element<'_, Message> {
        let theme = &app.theme;
        let look = crate::pictures::neon_look(app);
        let round = controls::round_button_of(
            look.lively(self.icon, ROUND_GLYPH, theme.text),
            self.label,
            self.lit.unwrap_or(theme.raised),
            theme,
            self.press.map(Message::Call),
            side,
        );
        let round = match self.menu {
            Some(menu) => mouse_area(round).on_right_press(Message::Call(menu)).into(),
            None => round,
        };
        if self.opens {
            app.ctx().spot(round)
        } else {
            round
        }
    }

    /// Its line in More's list, which goes as it's pressed.
    fn line(self, app: &App) -> Element<'_, Message> {
        let from_more = |event: Event| Message::Call(Event::FromMore(Box::new(event)));
        let check = if self.lit.is_some() {
            Check::Current
        } else {
            Check::None
        };
        let line = popup_row(
            app.ctx(),
            self.label,
            None,
            Some(self.icon),
            check,
            self.press.map(from_more),
        );
        match self.menu {
            Some(menu) => mouse_area(line).on_right_press(from_more(menu)).into(),
            None => line,
        }
    }
}

/// The button that puts the call over the whole screen, or back.
pub(super) fn theatre_button(app: &App) -> Control {
    let tr = backcord_iced_kit::i18n::tr;
    let on = theatre_shown(app);
    let (icon, label) = if on {
        (Icon::Minimize, tr("Exit full screen"))
    } else {
        (Icon::Maximize, tr("Full screen call"))
    };
    // On its way back it's turned again.
    Control::new(Rank::Full, icon, label, Event::Theatre(!app.call.theatre))
}

/// The button back from the large tile over the whole window.
pub fn exit_full() -> Control {
    Control::new(
        Rank::Full,
        Icon::Minimize,
        backcord_iced_kit::i18n::tr("Exit full screen"),
        Event::Full(false),
    )
}

/// What the row has at its right now.
fn side(app: &App) -> Option<Control> {
    if full_shown(app) {
        Some(exit_full())
    } else {
        theatre_room(app).then(|| theatre_button(app))
    }
}

/// The call's round buttons as this account has them now, in their order.
/// Mute and Deafen stay in the dock and on their keys; the row starts at the
/// soundboard.
fn round_controls(app: &App) -> Vec<Control> {
    let tr = backcord_iced_kit::i18n::tr;
    let theme = &app.theme;
    let voice = &app.client.state().voice;
    let watching = !voice.watching.is_empty();
    let sharing = voice.sharing.as_ref();
    let ready = voice_ready(voice);
    let accent = faded(theme.accent, 0.3);
    let live = faded(theme.live, 0.22);
    let mut controls = Vec::new();
    if voice.soundboard.is_some() {
        controls.push(
            Control::new(
                Rank::Sounds,
                Icon::Soundboard,
                tr("Open Soundboard"),
                Event::Open(Popup::QuickSounds),
            )
            .when(ready)
            .opens(),
        );
    }
    // Summon Henchmen, beside the soundboard, in a Discord call once its
    // plug-in is on: this account's other saved accounts join the call, a
    // press again dismisses them, and a right click opens the menu choosing
    // who comes.
    if app.layout.prefs.summon_henchmen.unwrap_or(false)
        && voice.room.as_deref().is_some_and(|room| {
            backcord_core::network::Network::of(room) == backcord_core::network::Network::Discord
        })
    {
        let henchmen = &app.client.state().henchmen;
        let label = if henchmen.on {
            backcord_iced_kit::i18n::t(format!(
                "Dismiss Henchmen ({} in the call)",
                henchmen.in_call()
            ))
        } else {
            tr("Summon Henchmen").to_owned()
        };
        let mut summon = Control::new(Rank::Henchmen, Icon::Users, label, Event::Summon)
            .lit(henchmen.on.then_some(accent))
            .when(ready)
            .opens();
        summon.menu = Some(Event::Open(Popup::Henchmen));
        controls.push(summon);
    }
    // The limit on the cameras and streams received, lit while one is set.
    if voice.can_film || !voice.participants.is_empty() {
        let limited = !app.layout.voice.receive_limit().is_none();
        controls.push(
            Control::new(
                Rank::Limit,
                Icon::Tv,
                tr("Received quality limit"),
                Event::Open(Popup::Limit),
            )
            .lit(limited.then_some(accent))
            .opens(),
        );
    }
    // An emoji for everyone in the call, as Discord's voice channel
    // effects; the picker opens over the button.
    if effects_offered(voice) {
        controls.push(
            Control::new(
                Rank::Effects,
                Icon::Smile,
                tr("Send an emoji"),
                Event::Effects,
            )
            .when(ready),
        );
    }
    // Why a stage takes no camera nor stream of this account's, as in the
    // dock.
    let refused = app.client.app.stage_video_refused().map(tr);
    // As in the dock, the camera's button opens its menu: the camera, its
    // quality, on or off.
    if voice.can_film {
        let on = voice.camera_phase != voice::CameraPhase::Off;
        let label = if let Some(why) = refused.filter(|_| !on) {
            why
        } else if voice.camera_phase == voice::CameraPhase::Starting {
            tr("Starting camera...")
        } else if on {
            tr("Turn off camera")
        } else {
            tr("Turn on camera")
        };
        controls.push(
            Control::new(
                Rank::Camera,
                if on { Icon::Video } else { Icon::VideoOff },
                label,
                Event::Open(Popup::Camera),
            )
            .lit(on.then_some(live))
            .when(ready && (on || refused.is_none()))
            .opens(),
        );
    }
    if can_share(app.ctx()) || sharing.is_some() {
        // While live, it opens the stream's menu, as Discord's.
        let (label, popup) = if sharing.is_some() {
            (tr("Stream settings"), Popup::Live)
        } else {
            (
                refused.unwrap_or_else(|| tr("Share your screen")),
                Popup::Share,
            )
        };
        controls.push(
            Control::new(Rank::Share, Icon::ScreenShare, label, Event::Open(popup))
                .lit(sharing.map(|_| live))
                .when(ready && (sharing.is_some() || refused.is_none()))
                .opens(),
        );
    }
    // Room mode's square, while it's on.
    if app.layout.prefs.room_mode.unwrap_or(false) {
        let open = app.call.popup == Some(Popup::Room);
        controls.push(
            Control::new(
                Rank::Room,
                Icon::Users,
                tr("Room mode"),
                Event::Open(Popup::Room),
            )
            .lit(open.then_some(accent))
            .opens(),
        );
    }
    // Watching someone's stream: the menu ("...") of the one shown large,
    // full screen, and stopping, as Discord's bar has them.
    if let Some(watched) = corner_watched(app) {
        // Over the whole window, where its tile's own don't show.
        if full_shown(app) {
            let frozen = crate::call::frozen(app, watched);
            controls.push(
                Control::new(
                    Rank::Freeze,
                    if frozen { Icon::Play } else { Icon::Pause },
                    crate::call::freeze_label(app, watched),
                    Event::Freeze(watched.to_owned()),
                )
                .lit(frozen.then_some(accent)),
            );
            controls.push(Control::new(
                Rank::Still,
                Icon::Camera,
                tr("Save Screenshot"),
                Event::Still(watched.to_owned()),
            ));
        }
        controls.push(Control::new(
            Rank::StreamMenu,
            Icon::Ellipsis,
            tr("More Options"),
            Event::StreamMenu(watched.to_owned()),
        ));
    }
    // Full screen, the button back is at the bar's right.
    if watching && !full_shown(app) {
        controls.push(Control::new(
            Rank::Full,
            Icon::Maximize,
            tr("Full screen"),
            Event::Full(true),
        ));
    }
    // Marking a moment of the stream, drawing on it, pausing it and blurring
    // it, beside leaving, while sharing; the whiteboard has a pen of its own.
    if let Some(sharing) = sharing {
        let label = match app.call.live.marked {
            0 => tr("Mark this moment").to_owned(),
            marked => backcord_iced_kit::i18n::tf("Mark this moment ({})", &[marked.to_string()]),
        };
        controls.push(
            Control::new(Rank::Mark, Icon::Flag, label, Event::Mark)
                .when(sharing.phase == voice::SharePhase::Live),
        );
        if !sharing.showing.board {
            let drawing = super::draw::at_hand(app);
            let label = if drawing {
                tr("Stop drawing")
            } else {
                tr("Draw on the stream")
            };
            let press = Event::Draw(super::draw::Event::Open(!drawing));
            controls.push(
                Control::new(Rank::Draw, Icon::Pencil, label, press)
                    .lit(drawing.then_some(accent))
                    .when(super::draw::offered(app)),
            );
        }
        let paused = sharing.showing.paused;
        let label = if paused {
            tr("Stream paused")
        } else {
            tr("Pause stream")
        };
        let pause = Event::OnAir(crate::call::on_air::Event::Pause(!paused));
        controls.push(
            Control::new(Rank::Pause, Icon::Pause, label, pause)
                .lit(paused.then_some(super::BLURRED)),
        );
        let (icon, label) = if sharing.blurred {
            (Icon::EyeOff, tr("Stream blurred"))
        } else {
            (Icon::Eye, tr("Blur stream"))
        };
        controls.push(
            Control::new(Rank::Blur, icon, label, Event::BlurStream(!sharing.blurred))
                .lit(sharing.blurred.then_some(super::BLURRED)),
        );
    }
    controls
}

/// What the row holds beside the button that leaves.
#[derive(Clone, Copy, Debug)]
struct Holds {
    /// The round ones, Blur stream among them.
    rounds: usize,
    blur: bool,
    /// Stop Watching.
    stop: bool,
    /// The one at the row's right.
    side: bool,
}

/// How the row fits its width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// How large the round ones are.
    round: f32,
    gap: f32,
    /// How wide Stop Watching is.
    stop: f32,
    /// Blur stream with its words.
    words: bool,
    /// The one at the right shows there.
    side: bool,
    /// Stop Watching shows in the row.
    stops: bool,
    /// How many of the round ones show in the row, the most used.
    kept: usize,
    /// More shows, listing the rest.
    more: bool,
}

impl Fit {
    /// How wide a row of what `holds` says is.
    fn needs(self, holds: Holds) -> f32 {
        let mut count = self.kept + 1;
        let mut wide = self.kept as f32 * self.round + WIDE;
        if self.words && holds.blur {
            wide += BLUR_WORDS - self.round;
        }
        if self.more {
            count += 1;
            wide += self.round;
        }
        if self.stops {
            count += 1;
            wide += self.stop;
        }
        // The row is centred, so the button at its right takes as much at
        // its left.
        if self.side {
            wide += 2.0 * (self.round + EDGE);
        }
        wide + self.gap * (count - 1) as f32 + 2.0 * EDGE
    }

    /// The roomiest row that fits `space`.
    fn within(holds: Holds, space: f32) -> Self {
        let whole = |round, gap, stop, words| Self {
            round,
            gap,
            stop,
            words,
            side: holds.side,
            stops: holds.stop,
            kept: holds.rounds,
            more: false,
        };
        let less = Self {
            side: false,
            more: true,
            ..whole(SMALL, 6.0, SMALL, false)
        };
        // With only one behind it, More would take that one's place.
        let most = if holds.side {
            holds.rounds
        } else {
            holds.rounds.saturating_sub(1)
        };
        [
            whole(ROUND, 12.0, WIDE, true),
            whole(ROUND, 8.0, WIDE, false),
            whole(ROUND, 8.0, ROUND, false),
            whole(SMALL, 6.0, SMALL, false),
        ]
        .into_iter()
        .chain((0..=most).rev().map(|kept| Self { kept, ..less }))
        .chain([Self {
            kept: 0,
            stops: false,
            ..less
        }])
        .find(|fit| fit.needs(holds) <= space)
        // No room even for More beside it: leaving alone.
        .unwrap_or(Self {
            kept: 0,
            stops: false,
            more: false,
            ..less
        })
    }
}

/// How the row fits, the buttons in it and those behind More.
fn laid(app: &App, side: Option<Control>) -> (Fit, Vec<Control>, Option<Control>, Vec<Control>) {
    let controls = round_controls(app);
    let holds = Holds {
        rounds: controls.len(),
        blur: controls.iter().any(|control| control.rank == Rank::Blur),
        stop: !app.client.state().voice.watching.is_empty(),
        side: side.is_some(),
    };
    let fit = Fit::within(holds, stage_size(app).width);
    // The least used of those there leave first; each keeps its order.
    let mut ranks: Vec<Rank> = controls.iter().map(|control| control.rank).collect();
    ranks.sort_unstable();
    let least = ranks.get(ranks.len() - fit.kept).copied();
    let (row, mut behind): (Vec<_>, Vec<_>) = controls
        .into_iter()
        .partition(|control| least.is_some_and(|least| control.rank >= least));
    let side = if fit.side {
        side
    } else {
        behind.extend(side);
        None
    };
    if holds.stop && !fit.stops {
        behind.push(Control::new(
            Rank::Full,
            Icon::ScreenShareOff,
            backcord_iced_kit::i18n::tr("Stop Watching"),
            Event::StopWatching(None),
        ));
    }
    (fit, row, side, behind)
}

/// Whether the call's row shows, with More in it.
pub fn more_shown(app: &App) -> bool {
    super::stage_shown(app) && laid(app, side(app)).0.more
}

/// More's list: the buttons the call's width leaves no room for. None once
/// they all fit.
pub fn more_menu(app: &App) -> Option<Element<'_, Message>> {
    let (fit, _, _, behind) = laid(app, side(app));
    if !fit.more {
        return None;
    }
    let lines = behind.into_iter().map(|control| control.line(app));
    Some(column(lines).spacing(2).padding(6).into())
}

/// The call's controls under the stage: the soundboard, the camera, share
/// the screen, and leave; a call that may go over the whole screen has its
/// button at their right.
pub(super) fn call_controls(app: &App) -> Element<'_, Message> {
    controls_bar(app, theatre_room(app).then(|| theatre_button(app)))
}

/// The call's controls in a row, centred, with `side` at their right while
/// there's room for it: under the stage, or over it full screen.
pub(super) fn controls_bar(app: &App, side: Option<Control>) -> Element<'_, Message> {
    let theme = &app.theme;
    let voice = &app.client.state().voice;
    // Its icons in Neon icons and text's glow, the red buttons in a red one.
    let neon = crate::pictures::neon(&app.layout.prefs);
    let look = crate::pictures::neon_look(app);
    let red_glow = move |style: iced::widget::button::Style| iced::widget::button::Style {
        shadow: if neon > 0 {
            let strength = f32::from(neon) / 100.0;
            iced::Shadow {
                color: faded(look.neon_ink(theme.danger), 0.25 + 0.45 * strength),
                offset: iced::Vector::ZERO,
                blur_radius: 6.0 + 8.0 * strength,
            }
        } else {
            style.shadow
        },
        ..style
    };
    let (fit, round, side, behind) = laid(app, side);
    let mut controls = row![].spacing(fit.gap).align_y(Alignment::Center);
    let mut blur = None;
    for control in round {
        if control.rank == Rank::Blur {
            blur = blur_button(app, !fit.words, fit.round);
        } else {
            controls = controls.push(control.view(app, fit.round));
        }
    }
    if fit.more {
        // Lit while something it lists is on.
        let lit = behind.iter().find_map(|control| control.lit);
        controls = controls.push(app.ctx().spot(controls::round_button_of(
            look.glyph(Icon::Ellipsis, ROUND_GLYPH, theme.text),
            backcord_iced_kit::i18n::tr("More"),
            lit.unwrap_or(theme.raised),
            theme,
            Some(Message::Call(Event::Open(Popup::More))),
            fit.round,
        )));
    }
    let leaving = voice.phase == voice::Phase::Leaving;
    let (danger, danger_hover) = (theme.danger, theme.danger_hover);
    let opacity = if leaving { 0.5 } else { 1.0 };
    if fit.stops {
        let stop = button(
            look.glyph(Icon::ScreenShareOff, ROUND_GLYPH, theme.on_danger)
                .boxed(Length::Fill),
        )
        .width(fit.stop)
        .height(fit.round)
        .padding(0)
        .on_press(Message::Call(Event::StopWatching(None)))
        .style(move |t, s| {
            red_glow(controls::lit_style(Some(danger), danger_hover, ROUND / 2.0)(t, s))
        });
        let stop = key_button(
            backcord_iced_kit::i18n::tr("Stop Watching"),
            theme.text,
            ROUND / 2.0,
            Some(Message::Call(Event::StopWatching(None))),
            stop,
        );
        controls = controls.push(
            iced::widget::tooltip(
                stop,
                controls::tip(theme, backcord_iced_kit::i18n::tr("Stop Watching")),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    let leave = button(
        container(look.lively(Icon::PhoneOff, ROUND_GLYPH, theme.on_danger)).center(Length::Fill),
    )
    .width(WIDE)
    .height(ROUND)
    .padding(0)
    .on_press_maybe((!leaving).then_some(Message::Call(Event::Leave)))
    .style(move |t, s| {
        red_glow(controls::lit_style(
            Some(faded(danger, opacity)),
            faded(danger_hover, opacity),
            ROUND / 2.0,
        )(t, s))
    });
    // Nobody hears one of a stage's audience go, as Discord's says.
    let leaves = match app.client.app.call_stage() {
        Some(stage) if stage.role != StageRole::Speaker => {
            backcord_iced_kit::i18n::tr("Leave Quietly")
        }
        _ => backcord_iced_kit::i18n::tr("Leave voice"),
    };
    let leave = key_button(
        leaves,
        theme.text,
        ROUND / 2.0,
        (!leaving).then_some(Message::Call(Event::Leave)),
        leave,
    );
    let leave = crate::widgets::near::exact(leave);
    let leave = iced::widget::tooltip(
        leave,
        controls::tip(theme, leaves),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6);
    if let Some(blur) = blur {
        controls = controls.push(blur);
    }
    let bar = container(controls.push(leave))
        .padding(Padding {
            top: 8.0,
            bottom: 16.0,
            left: EDGE,
            right: EDGE,
        })
        .center_x(Length::Fill)
        .height(CONTROLS_HEIGHT);
    // A voice channel's call goes over the whole screen from its bottom
    // right, and back.
    let Some(side) = side else {
        return bar.into();
    };
    stack![
        bar,
        container(side.view(app, fit.round))
            .padding(Padding {
                top: 8.0 + (ROUND - fit.round) / 2.0,
                right: EDGE,
                bottom: 16.0,
                left: 0.0,
            })
            .width(Length::Fill)
            .align_x(Alignment::End),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At every width down to the narrowest that holds the red button, the
    /// row fits, nothing is lost (what isn't in the row is behind More) and
    /// a wider call never shows fewer of its buttons.
    #[test]
    fn the_row_fits_every_width_with_leave_whole() {
        for rounds in 0..=13 {
            for flags in 0..8_u8 {
                let holds = Holds {
                    rounds,
                    blur: flags & 1 > 0 && rounds > 0,
                    stop: flags & 2 > 0,
                    side: flags & 4 > 0,
                };
                let mut before = 0;
                for space in 108..=1600_u16 {
                    let space = f32::from(space);
                    let fit = Fit::within(holds, space);
                    assert!(fit.needs(holds) <= space, "{holds:?} at {space}: {fit:?}");
                    let all =
                        fit.kept == rounds && fit.side == holds.side && fit.stops == holds.stop;
                    // Under 158 px More itself has no room.
                    assert!(all || fit.more || space < 158.0, "{holds:?} at {space}");
                    assert!(!(all && fit.more), "More with nothing in it");
                    assert!(fit.kept >= before, "{holds:?} at {space}");
                    before = fit.kept;
                }
            }
        }
    }
}
