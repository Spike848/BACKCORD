//! Themes' speaking lights in profile colours: the ring and glow of those
//! speaking, in a voice channel's list and on the call's tiles, in each
//! one's profile colours rather than green; and the plain colour of a
//! tile, which they fall back on. And how what they light follows them
//! ([`follow`]): each reads its person's light as it's drawn ([`lamp`],
//! [`drawn`]), and a light that turns has only the windows that drew it drawn
//! again, with no message, so no view is built or laid out. Where only parts
//! of a window read lights (`widgets::parts`), as rings and glows do, they
//! alone are.

use std::{
    cell::Cell,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use backcord_core::voice::{self, Asks, Light};
use backcord_iced_kit::{style::hex, tile::Lamp};
use iced::{
    Color, Task,
    futures::{Stream, stream},
    window,
};
use iced_runtime::pictures::{self, Ask, Phase};

use crate::ctx::Ctx;

/// The windows that drew a light since they were last asked for a redraw, and
/// how each is asked: for its parts alone while nothing else in it read one.
static WINDOWS: Mutex<Vec<(window::Id, Ask)>> = Mutex::new(Vec::new());

/// `window` draws a light, and follows it by `ask`.
fn note(window: window::Id, ask: Ask) {
    let mut windows = WINDOWS.lock().unwrap_or_else(PoisonError::into_inner);
    match windows.iter_mut().find(|(other, _)| *other == window) {
        Some((_, asks)) if ask == Ask::Whole => *asks = ask,
        Some(_) => {}
        None => windows.push((window, ask)),
    }
}

/// No window can be seen: none is asked for a redraw. One that comes back
/// is drawn whole anyway.
static UNSEEN: AtomicBool = AtomicBool::new(false);

pub fn set_unseen(unseen: bool) {
    UNSEEN.store(unseen, Ordering::Relaxed);
}

/// Whether `light` is lit, for what is being drawn, which is drawn again
/// with its whole window once that changes. The window is noted before the light is read, so no
/// change passes between the two.
pub fn drawn(light: &Light) -> bool {
    if let Some((window, Phase::Draw)) = pictures::window() {
        note(window, Ask::Whole);
    }
    light.drawn()
}

/// Whether `light` is lit, for what is laid out by it: asked at each redraw
/// the window hears of, before it's drawn, which comes again once it changes.
pub fn followed(light: &Light) -> bool {
    if let Some((window, _)) = pictures::window() {
        note(window, Ask::Whole);
    }
    light.drawn()
}

/// A ring's lamp, lit while `light` is. What is painted again alone reads it
/// then too, outside of any drawing: its window is the one that drew it.
pub fn lamp(light: &Light) -> Lamp {
    let light = light.clone();
    let drew = Cell::new(None);
    Lamp::told(move |alone| {
        if !alone {
            return drawn(&light);
        }
        if let Some((window, Phase::Draw)) = pictures::window() {
            drew.set(Some(window));
        }
        if let Some(window) = drew.get() {
            note(window, Ask::Pictures);
        }
        light.drawn()
    })
}

/// What each change of the lights asks for, as they come.
fn changes() -> impl Stream<Item = Asks> + Send + 'static {
    stream::unfold(voice::turns(), |mut turns| async move {
        loop {
            turns.changed().await.ok()?;
            // Voice State Export's file says who speaks, drawn or not.
            crate::small_tools::voice_turned();
            let asks = voice::changed();
            if asks != Asks::Nothing {
                return Some((asks, turns));
            }
        }
    })
}

/// Follows who speaks in the call: a redraw of the windows that show it, and
/// `view`, a message, only where something was made from it.
pub fn follow<M: Send + 'static>(view: fn() -> M) -> Task<M> {
    Task::run(changes(), |asks| asks).then(move |asks| match asks {
        Asks::View => Task::done(view()),
        Asks::Redraw if !UNSEEN.load(Ordering::Relaxed) => {
            let windows =
                std::mem::take(&mut *WINDOWS.lock().unwrap_or_else(PoisonError::into_inner));
            Task::batch(windows.into_iter().map(|(window, ask)| {
                iced_runtime::task::effect(iced_runtime::Action::Window(
                    iced_runtime::window::Action::Run(
                        window,
                        Box::new(move |_| pictures::ask(ask)),
                    ),
                ))
            }))
        }
        Asks::Redraw | Asks::Nothing => Task::none(),
    })
}

/// The colours of someone's speaking ring, top and foot, while Speaking
/// lights in profile colours is on: their profile theme's two, else their
/// profile's own colour, else their avatar's (as their tile's plain
/// ground), each lit as neon (`dominant_colour::neon`); none (the usual
/// green) while it's off or nothing of theirs has a colour yet. Read from
/// what is kept (the profiles fetched, each avatar's colour worked out
/// once), so a ring works nothing out again.
pub fn colours(cx: Ctx<'_>, user: &str, avatar: Option<&str>) -> Option<(Color, Color)> {
    if cx.layout.prefs.avatar_glow != Some(true) {
        return None;
    }
    let lit = |colour| hex(backcord_core::dominant_colour::neon(colour));
    if let Some(&[top, foot]) = cx.state.profile_themes.get(user) {
        return Some((lit(top), lit(foot)));
    }
    let plain = match cx.state.profile_accents.get(user) {
        Some(&accent) => accent,
        None => {
            let [r, g, b, _] = cx.avatar_ground(avatar?)?.into_rgba8();
            u32::from_be_bytes([0, r, g, b])
        }
    };
    let plain = lit(plain);
    Some((plain, plain))
}

/// The plain colour of someone's tile, as Phoenix's: their profile's own
/// colour when it has one, else their avatar's ([`avatar_ground`]).
pub fn ground(cx: Ctx<'_>, user: &str, avatar: Option<&str>) -> Color {
    cx.state
        .profile_accents
        .get(user)
        .copied()
        .map(hex)
        .unwrap_or_else(|| avatar_ground(cx, avatar))
}

/// The ground of someone's tile showing their avatar, as Discord's Phoenix
/// client draws it: the colour most of their avatar is, worked out once
/// per avatar, in the tile's own shape; the theme's raised ground until
/// the avatar has come, and for someone without one.
pub fn avatar_ground(cx: Ctx<'_>, avatar: Option<&str>) -> Color {
    avatar
        .and_then(|url| cx.avatar_ground(url))
        .unwrap_or(cx.look.theme.raised)
}

#[cfg(test)]
mod tests {
    use backcord_iced_kit::{
        tile::{Glow, Ring},
        widgets::parts::rehearsal::Rehearsal,
    };
    use iced::{Element, Size, widget::column};

    use super::*;

    /// How `window` is asked for a redraw as the lights it drew change.
    fn asked(window: window::Id) -> Option<Ask> {
        let windows = WINDOWS.lock().unwrap_or_else(PoisonError::into_inner);
        windows
            .iter()
            .find(|(other, _)| *other == window)
            .map(|(_, ask)| *ask)
    }

    fn forgets(window: window::Id) {
        let mut windows = WINDOWS.lock().unwrap_or_else(PoisonError::into_inner);
        windows.retain(|(other, _)| *other != window);
    }

    /// A window whose rings and glows alone read the lights has them alone
    /// painted as one turns, time after time; one that draws a light in any
    /// other way is drawn whole.
    #[test]
    fn a_light_only_rings_read_asks_for_them_alone() {
        crate::tests::install_fonts();
        let light = Light::from(false);
        let view = |foot: Color| -> Element<'static, ()> {
            let ring = Ring::new(2.0, 11.0, Some((Color::WHITE, foot))).lamp(lamp(&light));
            let glow = Glow::round((Color::WHITE, foot), 22.0, 11.0, lamp(&light));
            column![ring, glow].into()
        };
        let size = Size::new(60.0, 60.0);
        let mut window = Rehearsal::default();
        let drawn = window.draws(view(Color::WHITE), size, None);
        assert_eq!(asked(window.id()), Some(Ask::Pictures));
        for on in [true, false] {
            forgets(window.id());
            voice::turn([(&light, on)]);
            let (new, _) = window.frame(drawn.now).expect("no whole frame");
            assert_eq!(new.len(), 2, "the ring and its glow");
            assert_eq!(asked(window.id()), Some(Ask::Pictures), "of the next");
        }
        // One in two colours too.
        forgets(window.id());
        let _ = window.draws(view(Color::BLACK), size, None);
        assert_eq!(asked(window.id()), Some(Ask::Pictures));
        // A border in a container's style isn't a part: the window is drawn
        // whole for it, whatever else follows the light.
        let own = light.clone();
        let edged = iced::widget::container(view(Color::BLACK)).style(move |_| {
            let color = if super::drawn(&own) {
                Color::WHITE
            } else {
                Color::BLACK
            };
            iced::widget::container::Style {
                text_color: Some(color),
                ..Default::default()
            }
        });
        let edged: Element<'static, ()> = edged.into();
        let _ = window.draws(edged, size, None);
        assert_eq!(asked(window.id()), Some(Ask::Whole));
        forgets(window.id());
    }
}
