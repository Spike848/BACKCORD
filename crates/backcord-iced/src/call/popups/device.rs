//! The device menus (`QuickDeviceMenu`): the device to use, its volume,
//! and on the input side the microphone's level (`InputLevel`) and noise
//! suppression.

use std::rc::Rc;

use crate::widgets::scroll_view;
use backcord_core::{
    noise::Suppressor,
    voice::{self},
};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{column, container, row, text},
};
use iced_wgpu::swap::Shape;

use crate::call::Event;
use crate::{
    app::{App, Message},
    controls::{self, Check, heading, separator},
    fonts::BOLD,
    pictures::Icon,
};

/// The device menus' width, the share menu's with screens and without,
/// the soundboard's.
pub(super) const DEVICE_WIDTH: f32 = 280.0;

/// A device menu's rows before its list scrolls.
pub(super) const DEVICES_SHOWN: usize = 5;

/// The microphone's level, in segments.
pub(super) const SEGMENTS: usize = 24;

/// How often the microphone's level is drawn anew while it shows.
pub(super) const METER_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// The level's segments across `bounds`, those up to `level` (0 to 1) `lit`,
/// the rest `line`: 3 px apart, corners of 2 px.
fn segments(bounds: iced::Rectangle, level: f32, line: Color, lit: Color) -> Vec<Shape> {
    use iced::advanced::renderer::Quad;
    const GAP: f32 = 3.0;
    let width = (bounds.width - GAP * (SEGMENTS - 1) as f32) / SEGMENTS as f32;
    (0..SEGMENTS)
        .map(|segment| {
            let on = (segment as f32 + 0.5) / SEGMENTS as f32 <= level;
            let quad = Quad {
                bounds: iced::Rectangle {
                    x: bounds.x + segment as f32 * (width + GAP),
                    width,
                    ..bounds
                },
                border: crate::style::round(2),
                ..Default::default()
            };
            let ink = if on { lit } else { line };
            Shape::Quad(quad, ink.into())
        })
        .collect()
}

/// The segments, of what `level` reads, drawn again alone as it goes: with
/// every frame of the screen, or each [`METER_EVERY`] with Reduce motion,
/// or less in Game Mode.
fn level_meter<'a>(
    level: impl Fn() -> f32 + 'static,
    line: Color,
    lit: Color,
) -> crate::widgets::Gauge<'a> {
    use crate::widgets::{game_mode, motion::reduce_motion, paced, parts};
    let level = Rc::new(level);
    crate::widgets::part_gauge(METER_EVERY, move |bounds| -> parts::Paint {
        let level = Rc::clone(&level);
        Rc::new(move |now: std::time::Instant| parts::Painted {
            shapes: segments(bounds, level(), line, lit),
            due: Some(if reduce_motion() || game_mode() {
                now + paced(METER_EVERY)
            } else {
                now
            }),
        })
    })
}

/// A device menu's rows and the chosen one's: without a choice, voice uses
/// the system's default, listed first; a chosen device that isn't connected
/// shows last, as not connected.
pub fn device_rows(
    devices: &[voice::Device],
    chosen: Option<&str>,
) -> (Vec<String>, Option<usize>) {
    let mut rows: Vec<String> = devices
        .iter()
        .map(|device| device_label(&device.name))
        .collect();
    let index = match chosen {
        None => (!devices.is_empty()).then_some(0),
        Some(chosen) => Some(
            devices
                .iter()
                .position(|device| device.id == chosen)
                .or_else(|| {
                    let default = |id: &str| id.starts_with(DEFAULT_DEVICE);
                    default(chosen)
                        .then(|| devices.iter().position(|device| default(&device.id)))
                        .flatten()
                })
                .unwrap_or_else(|| {
                    let name = chosen.strip_prefix(voice::NAMED).map_or_else(
                        || backcord_iced_kit::i18n::tr("Chosen device").to_owned(),
                        device_label,
                    );
                    rows.push(backcord_iced_kit::i18n::t(format!(
                        "{name} (not connected)"
                    )));
                    rows.len() - 1
                }),
        ),
    };
    (rows, index)
}

pub(super) const DEFAULT_DEVICE: &str = "name:default: ";

pub(super) fn device_label(name: &str) -> String {
    match name.strip_prefix("default: ") {
        Some(device) => backcord_iced_kit::i18n::t(format!("Default ({device})")),
        None => name.to_owned(),
    }
}

/// A device menu's volume: how loud calls send the microphone or play,
/// kept as the drag lets go.
pub(in crate::call) fn device_volume(app: &mut App, input: bool, value: u32, done: bool) {
    // The other device's, moved just before and never let go of: VC Panel
    // Settings shows both.
    if app.call.unkept_device == Some(!input) {
        keep_left_volume(app);
    }
    let value = value.min(backcord_core::volume::MOST) as u16;
    let voice = &mut app.layout.voice;
    let (kept, key) = if input {
        (&mut voice.microphone_volume, "microphone_volume")
    } else {
        (&mut voice.speaker_volume, "speaker_volume")
    };
    *kept = Some(value);
    // Only the volume moved: the rest of the audio settings stay as they
    // are.
    let gain = backcord_core::volume::from_slider(f32::from(value));
    if input {
        backcord_core::volume::set_microphone(gain);
    } else {
        backcord_core::volume::set_speakers(gain);
    }
    app.call.unkept_device = (!done).then_some(input);
    if done {
        crate::layout::store(app.client.root(), key, value);
    }
}

/// The menu gone while its volume moved, as Escape in a drag leaves it:
/// what was heard last is kept.
pub(super) fn keep_left_volume(app: &mut App) {
    if let Some(input) = app.call.unkept_device.take() {
        let voice = &app.layout.voice;
        let value = if input {
            voice.microphone_volume
        } else {
            voice.speaker_volume
        };
        device_volume(app, input, u32::from(value.unwrap_or(100)), true);
    }
}

/// How loud calls send the microphone (`input`) or play: up to 400%, a
/// percentage typed too. The device menus and VC Panel Settings have it.
pub(in crate::call) fn volume_slider<'a>(
    ctx: crate::ctx::Ctx<'a>,
    input: bool,
) -> Element<'a, Message> {
    let kind = if input { "Input" } else { "Output" };
    let volume = if input {
        ctx.layout.voice.microphone_volume
    } else {
        ctx.layout.voice.speaker_volume
    }
    .unwrap_or(100);
    let volume = u32::from(volume);
    controls::slider(
        backcord_iced_kit::i18n::t(format!("{kind} Volume")),
        volume,
        backcord_core::volume::MOST,
        move |value| Message::Call(Event::DeviceVolume(input, value, false)),
    )
    .on_release(Message::Call(Event::DeviceVolume(input, volume, true)))
    .typed(move |value| Message::Call(Event::DeviceVolume(input, value, true)))
    .resets(100)
    .wheels()
    .view(ctx.look.theme)
}

/// A device menu: the device in use, which opens the list of them; how
/// loud; for the microphone its level and noise suppression; Voice
/// Settings.
pub(super) fn device_menu<'a>(ctx: crate::ctx::Ctx<'a>, input: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let voice = &ctx.state.voice;
    let (devices, chosen) = if input {
        (&voice.microphones, voice.microphone.as_deref())
    } else {
        (&voice.speakers, voice.speaker.as_deref())
    };
    let (rows, current) = device_rows(devices, chosen);
    let kind = if input { "Input" } else { "Output" };
    let subtitle = if devices.is_empty() {
        backcord_iced_kit::i18n::tr("None found").to_owned()
    } else {
        current
            .and_then(|current| rows.get(current).cloned())
            .unwrap_or_else(|| backcord_iced_kit::i18n::tr("System default").to_owned())
    };
    let mut menu = column![
        row![
            container(crate::call::popups::popup_row(
                ctx,
                backcord_iced_kit::i18n::t(format!("{kind} Device")),
                Some(subtitle.into()),
                None,
                Check::None,
                Some(Message::Call(Event::List)),
            ))
            .width(Length::Fill),
        ]
        .push(
            container(ctx.look.glyph(Icon::ChevronRight, 24, theme.text))
                .height(44)
                .align_y(Alignment::Center)
        )
    ]
    .spacing(4)
    .padding(6);
    if ctx.call.listing {
        if rows.is_empty() {
            let empty = if input {
                backcord_iced_kit::i18n::tr(
                    "No microphones found. Connect one, then reopen this menu.",
                )
            } else {
                backcord_iced_kit::i18n::tr(
                    "No speakers found. Connect one, then reopen this menu.",
                )
            };
            menu = menu.push(container(text(empty).size(14).color(theme.muted)).padding([0, 8]));
        } else {
            let mut list = column![];
            // The list's height counts a chosen device's "(not connected)"
            // row too.
            let shown = rows.len().clamp(1, DEVICES_SHOWN) as f32;
            // Room for the bar once the list scrolls.
            let side = if rows.len() > DEVICES_SHOWN {
                12.0_f32
            } else {
                0.0
            };
            for (index, label) in rows.into_iter().enumerate() {
                let check = if current == Some(index) {
                    Check::Current
                } else {
                    Check::None
                };
                let press =
                    (index < devices.len()).then_some(Message::Call(Event::Device(input, index)));
                list = list.push(crate::call::popups::popup_row(
                    ctx, label, None, None, check, press,
                ));
            }
            menu = menu.push(
                scroll_view(list.padding(Padding::ZERO.right(side)))
                    .height(shown * controls::ITEM + 4.0),
            );
        }
    }
    menu = menu
        .push(separator(theme))
        .push(container(volume_slider(ctx, input)).padding([4, 8]));
    // Under the microphone's volume, where the others hear it, as Voice's
    // settings set it too.
    if input && ctx.state.discord_user.is_some() {
        use crate::settings::voice::{PAN_MIDDLE, pan_shown, pan_value};
        // The microphone's pitch, right under its volume, as someone's
        // menu has theirs.
        let (pitch, top, shown) = crate::settings::voice::pitch_slider(&ctx.layout.voice);
        let pitching = controls::slider(
            backcord_iced_kit::i18n::tr("Voice pitch (semitones)"),
            pitch,
            top,
            |value| Message::Call(Event::MicPitch(value, false)),
        )
        .step(1)
        .mark(false)
        .shown(shown)
        .on_release(Message::Call(Event::MicPitch(pitch, true)));
        menu = menu.push(container(pitching.view(theme)).padding([4, 8]));
        let wide = ctx.layout.voice.microphone_wide();
        let pan = ctx.layout.voice.microphone_pan.unwrap_or(0);
        let value = pan_value(pan);
        let panning = controls::slider(
            backcord_iced_kit::i18n::tr("Panning"),
            value,
            PAN_MIDDLE * 2,
            |value| Message::Call(Event::MicPan(value, false)),
        )
        .step(1)
        .mark(false)
        .shown(pan_shown(pan))
        .on_release(Message::Call(Event::MicPan(value, true)));
        menu = menu.push(crate::call::popups::popup_row(
            ctx,
            backcord_iced_kit::i18n::tr("Stereo widener"),
            Some(backcord_iced_kit::i18n::tr("Sounds wide in the others' headphones.").into()),
            None,
            Check::Box(wide),
            Some(Message::Call(Event::MicWide(!wide))),
        ));
        if wide {
            use crate::settings::voice::{WIDTH_STEPS, width_value};
            let (percent, value) = width_value(&ctx.layout.voice);
            let intensity = controls::slider(
                backcord_iced_kit::i18n::tr("Intensity"),
                value,
                WIDTH_STEPS,
                |value| Message::Call(Event::MicWidth(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(format!("{percent}%"))
            .on_release(Message::Call(Event::MicWidth(value, true)));
            menu = menu.push(container(intensity.view(theme)).padding([4, 8]));
        }
        menu = menu.push(container(panning.view(theme)).padding([4, 8]));
        let (bits, top, shown) = crate::settings::voice::bits_slider(&ctx.layout.voice);
        let depth = controls::slider(
            backcord_iced_kit::i18n::tr("Bit depth"),
            bits,
            top,
            |value| Message::Call(Event::MicBits(value, false)),
        )
        .step(1)
        .mark(false)
        .shown(shown)
        .on_release(Message::Call(Event::MicBits(bits, true)));
        menu = menu.push(container(depth.view(theme)).padding([4, 8]));
        let (rate, top, shown) = crate::settings::voice::rate_slider(&ctx.layout.voice);
        let sampling = controls::slider(
            backcord_iced_kit::i18n::tr("Sample rate"),
            rate,
            top,
            |value| Message::Call(Event::MicRate(value, false)),
        )
        .step(1)
        .mark(false)
        .shown(shown)
        .on_release(Message::Call(Event::MicRate(rate, true)));
        menu = menu.push(container(sampling.view(theme)).padding([4, 8]));
    }
    // Discord's voice state says muted or deafened, the call still sending
    // and playing.
    if ctx.state.discord_user.is_some() {
        let (mute, deaf) = backcord_core::discord::fake_voice();
        let (label, note, on) = if input {
            (
                backcord_iced_kit::i18n::tr("Fake Mute"),
                backcord_iced_kit::i18n::tr("Others see you muted; you can still talk."),
                mute,
            )
        } else {
            (
                backcord_iced_kit::i18n::tr("Fake Deafen"),
                backcord_iced_kit::i18n::tr("Others see you deafened; you can still hear."),
                deaf,
            )
        };
        menu = menu
            .push(separator(theme))
            .push(crate::call::popups::popup_row(
                ctx,
                label,
                Some(note.into()),
                None,
                Check::Box(on),
                Some(Message::Call(Event::Fake(input, !on))),
            ));
    }
    if input {
        menu = menu.push(separator(theme)).push(input_level(ctx));
        if ctx.state.discord_user.is_some() {
            let current = match ctx.layout.voice.noise_suppression {
                Suppressor::DeepFilterNet => 0,
                Suppressor::RNNoise => 1,
                Suppressor::Off => 2,
            };
            menu = menu.push(separator(theme)).push(
                column![
                    heading(theme, backcord_iced_kit::i18n::tr("NOISE SUPPRESSION"), 0.0),
                    controls::choices(
                        theme,
                        &[
                            backcord_iced_kit::i18n::tr("DeepFilterNet"),
                            backcord_iced_kit::i18n::tr("RNNoise"),
                            backcord_iced_kit::i18n::tr("Off")
                        ],
                        current,
                        |index| Message::Call(Event::Suppressor(match index {
                            0 => Suppressor::DeepFilterNet,
                            1 => Suppressor::RNNoise,
                            _ => Suppressor::Off,
                        })),
                    ),
                ]
                .spacing(2)
                .padding(Padding {
                    left: 8.0,
                    right: 8.0,
                    bottom: 4.0,
                    top: 0.0,
                }),
            );
        }
    }
    menu.push(separator(theme))
        .push(crate::call::popups::popup_row(
            ctx,
            backcord_iced_kit::i18n::tr("Voice Settings"),
            None,
            Some(Icon::Settings),
            Check::None,
            Some(Message::Settings(crate::settings::Event::Open(
                crate::settings::Section::Voice,
            ))),
        ))
        .into()
}

/// The microphone's level as a row of segments: muted, it still shows, in a
/// faded green, heard here and sent nowhere.
pub(super) fn input_level<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let voice = &ctx.state.voice;
    let muted = voice.muted;
    let (line, lit) = if muted {
        (theme.line, crate::style::faded(theme.live, 0.4))
    } else {
        (theme.line, theme.live)
    };
    // Read as it's drawn: no message, no view. Not kept by what's drawn, so
    // the microphone is let go of as the menu closes, drawn again or not.
    let meter = ctx.call.meter.as_ref().map(Rc::downgrade);
    let level = move || {
        let meter = meter.as_ref().and_then(std::rc::Weak::upgrade);
        meter.map_or(0.0, |meter| meter.level())
    };
    let segments = level_meter(level, line, lit).height(10);
    let note = if !backcord_core::meter::AVAILABLE {
        Some(backcord_iced_kit::i18n::tr(
            "The level meter isn't available on this system yet.",
        ))
    } else if ctx.call.meter.as_ref().is_some_and(|meter| meter.failed()) {
        Some(backcord_iced_kit::i18n::tr(
            "BACKCORD can't read this microphone. Check that it's connected, or choose another.",
        ))
    } else if muted {
        Some(backcord_iced_kit::i18n::tr(
            "Muted. Nothing you say is sent.",
        ))
    } else {
        None
    };
    // The mic test beside the heading, as Voice's settings have it: the
    // microphone played back as calls send it, widened and panned too.
    let testing = ctx.call.mic_test.is_some();
    let test = controls::action(
        theme,
        if testing {
            backcord_iced_kit::i18n::tr("Stop testing")
        } else {
            backcord_iced_kit::i18n::tr("Mic test")
        },
        if testing {
            controls::Kind::Primary
        } else {
            controls::Kind::Plain
        },
        Some(Message::Call(Event::MicTest)),
    )
    .small();
    let mut level = column![
        row![
            text(backcord_iced_kit::i18n::tr("INPUT LEVEL"))
                .size(12)
                .font(BOLD)
                .color(theme.muted)
                .width(Length::Fill),
            test,
        ]
        .align_y(Alignment::Center),
        segments
    ]
    .spacing(8)
    .padding([4, 8]);
    if let Some(note) = note {
        level = level.push(
            text(backcord_iced_kit::i18n::t(note))
                .size(14)
                .color(theme.muted),
        );
    }
    level.into()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use iced::{Size, window::RedrawRequest};

    use super::*;
    use crate::widgets::parts::rehearsal::Rehearsal;

    /// The microphone's level moves with nothing else of the window drawn,
    /// and a level that stays has nothing presented.
    #[test]
    fn the_microphones_level_draws_only_its_segments() {
        crate::tests::install_fonts();
        let level = Rc::new(Cell::new(0.0));
        let read = Rc::clone(&level);
        let meter = level_meter(move || read.get(), Color::BLACK, Color::WHITE).height(10);
        let mut window = Rehearsal::default();
        let meter: Element<'static, Message> = meter.into();
        let drawn = window.draws(meter, Size::new(240.0, 20.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
        let (new, next) = window.frame(drawn.now).expect("no whole frame");
        assert!(new.is_empty() && next.is_some(), "as it was");
        level.set(0.5);
        let (new, _) = window.frame(drawn.now).expect("no whole frame");
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].len(), SEGMENTS);
        let white = iced::Background::Color(Color::WHITE);
        let lit = |shape: &&Shape| matches!(shape, Shape::Quad(_, ink) if *ink == white);
        assert_eq!(new[0].iter().filter(lit).count(), SEGMENTS / 2);
    }
}
