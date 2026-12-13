//! Black Glass's own blur on Windows: what's behind the window, taken
//! from the screen (`Desktop::take_behind`, with the window kept out of
//! screen captures so it isn't taken itself), made small, blurred with the
//! radius Glass blur asks for and drawn as the window's ground, under its
//! veil and the glass's tints. A frame is taken at most 30 times a second,
//! and blurred and drawn again only when it changed; none while the window
//! is minimized. Where the window can't be kept out of captures (before
//! Windows 10 2004), and while this account shares its screen in a call
//! (so the window shows in its own stream), Windows' Acrylic stands in,
//! its blur fixed. Elsewhere the window is opaque and none of this runs.

use std::time::Duration;

use iced::{
    ContentFit, Element, Length, Subscription,
    widget::{Space, container, image, stack},
};

use crate::app::{App, Message};

/// How Black Glass shows what's behind the window, as last set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurPath {
    /// Glass blur 0: the desktop sharp through the window.
    Sharp,
    /// BACKCORD's own blur, of what's behind taken from the screen.
    Own,
    /// Windows' Acrylic, its blur fixed: where the window can't be kept
    /// out of captures, or while this account shares its screen.
    Acrylic,
    /// Window Material's own backdrop, or no glass at all.
    Other,
}

impl BlurPath {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sharp => "none, the desktop sharp",
            Self::Own => "BACKCORD's own, of what's behind taken from the screen",
            Self::Acrylic => "Windows' Acrylic (fixed blur)",
            Self::Other => "not Black Glass's",
        }
    }
}

/// The path for Glass blur `blur`: sharp at 0; else BACKCORD's own blur
/// once the window is kept out of captures (`excluded`), else Acrylic.
/// While the account shares its screen the window isn't kept out, so it
/// shows in the stream: Acrylic then.
pub fn blur_path(blur: u8, sharing: bool, excluded: bool) -> BlurPath {
    if blur == 0 {
        BlurPath::Sharp
    } else if excluded && !sharing {
        BlurPath::Own
    } else {
        BlurPath::Acrylic
    }
}

/// Glass blur's radius at the window's size, in pixels: none at 0, then
/// 1 to 60 across 1 to 100.
pub fn blur_radius(blur: u8) -> f32 {
    match blur.min(100) {
        0 => 0.0,
        blur => 1.0 + 59.0 * f32::from(blur - 1) / 99.0,
    }
}

/// How many times smaller each way what's behind is taken: a quarter of
/// the radius, 2 to 8, so the blur is cheap and scaling it back up
/// smooths it.
pub fn blur_step(blur: u8) -> u32 {
    ((blur_radius(blur) / 4.0).round() as u32).clamp(2, 8)
}

/// The radius at the small size, at least 1.
pub fn small_radius(blur: u8) -> usize {
    ((blur_radius(blur) / blur_step(blur) as f32).round() as usize).max(1)
}

/// The small size of a `width` by `height` window taken `step` times
/// smaller, at least 1 by 1.
pub fn small_size(width: u32, height: u32, step: u32) -> (u32, u32) {
    let step = step.max(1);
    ((width / step).max(1), (height / step).max(1))
}

/// At most 30 frames a second.
const EVERY: Duration = Duration::from_millis(33);

/// What's behind the window, blurred, while BACKCORD's own blur is on.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    own(app).then(|| {
        Subscription::run_with(crate::mq10::glass_blur(&app.layout.prefs), taking)
            .map(|shown| Message::Mq10(crate::mq10::Event::Behind(shown)))
    })
}

/// BACKCORD's own blur is what shows behind the window now.
fn own(app: &App) -> bool {
    app.mq10.blur_path == Some(BlurPath::Own) && crate::mq10::glass_shown(app, &app.theme.id)
}

/// Takes what's behind the window, and blurs and yields it when it
/// changed.
fn taking(blur: &u8) -> impl iced::futures::Stream<Item = image::Handle> + Send + use<> {
    let blur = *blur;
    iced::futures::stream::unfold(Vec::new(), move |last: Vec<u8>| async move {
        let mut last = last;
        loop {
            tokio::time::sleep(EVERY).await;
            let kept = std::mem::take(&mut last);
            let made = tokio::task::spawn_blocking(move || {
                let taken = crate::desktop::desktop().take_behind(blur_step(blur));
                let Some(taken) = taken else {
                    return (kept, None);
                };
                if taken.rgba == kept {
                    return (kept, None);
                }
                let mut pixels = taken.rgba.clone();
                crate::backdrop::box_blur(
                    &mut pixels,
                    taken.width as usize,
                    taken.height as usize,
                    small_radius(blur),
                );
                let shown = image::Handle::from_rgba(taken.width, taken.height, pixels);
                (taken.rgba, Some(shown))
            })
            .await;
            let Ok((kept, shown)) = made else {
                continue;
            };
            last = kept;
            if let Some(shown) = shown {
                return Some((shown, last));
            }
        }
    })
}

/// The blurred desktop under the whole window, the veil over it, while
/// BACKCORD's own blur shows; nothing otherwise.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    if !own(app) {
        return None;
    }
    let shown = app.mq10.behind.clone()?;
    let veil = crate::mq10::clear_ground(app)?;
    Some(
        stack![
            image(shown)
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(ContentFit::Fill)
                .filter_method(image::FilterMethod::Linear),
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(veil.into()),
                    ..container::Style::default()
                }),
        ]
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_is_a_radius_from_none_to_sixty_pixels() {
        assert!(blur_radius(0).abs() < f32::EPSILON);
        assert!((blur_radius(1) - 1.0).abs() < 1e-4);
        assert!((blur_radius(100) - 60.0).abs() < 1e-4);
        assert!((blur_radius(30) - 18.28).abs() < 0.01);
        assert!((blur_radius(200) - 60.0).abs() < 1e-4, "past 100 is 100");
        let mut last = 0.0;
        for blur in 1..=100 {
            assert!(blur_radius(blur) > last);
            last = blur_radius(blur);
        }
    }

    #[test]
    fn what_is_behind_is_taken_small_and_blurred_at_its_size() {
        assert_eq!(blur_step(1), 2);
        assert_eq!(blur_step(30), 5);
        assert_eq!(blur_step(100), 8);
        // Scaled back up, the small radius comes to the slider's.
        for blur in [1, 10, 30, 50, 80, 100] {
            let at_size = small_radius(blur) as f32 * blur_step(blur) as f32;
            assert!(
                (at_size - blur_radius(blur)).abs() <= blur_step(blur) as f32,
                "{blur}"
            );
        }
        assert_eq!(small_size(1500, 900, 5), (300, 180));
        assert_eq!(small_size(3, 900, 8), (1, 112));
        assert_eq!(small_size(10, 10, 0), (10, 10));
    }

    #[test]
    fn acrylic_stands_in_where_the_window_cant_be_kept_out_of_captures() {
        assert_eq!(blur_path(0, false, false), BlurPath::Sharp);
        assert_eq!(blur_path(0, true, true), BlurPath::Sharp);
        assert_eq!(blur_path(30, false, true), BlurPath::Own);
        assert_eq!(blur_path(30, false, false), BlurPath::Acrylic);
        // Sharing its screen, the window shows in its own stream.
        assert_eq!(blur_path(80, true, true), BlurPath::Acrylic);
    }
}
