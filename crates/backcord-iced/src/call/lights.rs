//! Themes' speaking lights in profile colours: the ring and glow of those
//! speaking, in a voice channel's list and on the call's tiles, in each
//! one's profile colours rather than green; and the plain colour of a
//! tile, which they fall back on. And how what they light follows them
//! ([`follow`]): each reads its person's light as it's drawn ([`lamp`],
//! [`drawn`]), and a light that turns has only the windows that drew it drawn
//! again, with no message, so no view is built or laid out.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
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

/// The windows that drew a light since they were last asked for a redraw.
static WINDOWS: Mutex<Vec<window::Id>> = Mutex::new(Vec::new());

/// No window can be seen: none is asked for a redraw. One that comes back
/// is drawn whole anyway.
static UNSEEN: AtomicBool = AtomicBool::new(false);

pub fn set_unseen(unseen: bool) {
    UNSEEN.store(unseen, Ordering::Relaxed);
}

/// Whether `light` is lit, for what is being drawn, which is drawn again
/// once that changes. The window is noted before the light is read, so no
/// change passes between the two.
pub fn drawn(light: &Light) -> bool {
    if let Some((window, Phase::Draw)) = pictures::window() {
        let mut windows = WINDOWS.lock().unwrap_or_else(PoisonError::into_inner);
        if !windows.contains(&window) {
            windows.push(window);
        }
    }
    light.drawn()
}

/// A ring's lamp, lit while `light` is.
pub fn lamp(light: &Light) -> Lamp {
    let light = light.clone();
    Lamp::new(move || drawn(&light))
}

/// What each change of the lights asks for, as they come.
fn changes() -> impl Stream<Item = Asks> + Send + 'static {
    stream::unfold(voice::turns(), |mut turns| async move {
        loop {
            turns.changed().await.ok()?;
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
            Task::batch(windows.into_iter().map(|window| {
                iced_runtime::task::effect(iced_runtime::Action::Window(
                    iced_runtime::window::Action::Run(
                        window,
                        Box::new(|_| pictures::ask(Ask::Whole)),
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
