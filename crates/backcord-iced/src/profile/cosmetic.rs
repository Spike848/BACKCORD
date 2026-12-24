//! A profile's effect and frame: the effect lies over the card and plays
//! as the card opens, once its pictures came and while pictures play
//! ([`pictures::plays`]), each layer from its start for its duration and
//! again after its delay when it loops; one with no layer that loops
//! starts over once played out, for as long as the card is open. The frame's still layers lie round the card and past its
//! sides ([`Framed`]), on the floating card, the full profile, the card
//! docked beside a DM and the editor's preview, as Discord's client wears
//! it on each. Neither costs anything where the profile has none,
//! and the effect asks for no frame while it doesn't play: a tick falls due
//! only when a layer shows or goes, and the layers' own frames are their
//! pictures' ([`crate::animated::Animated`]).

use std::time::{Duration, Instant};

use backcord_core::{
    application::AppState,
    chat::{EffectLayer, ProfileEffect},
};
use iced::{
    Element, Length, Rectangle, Size, Task,
    widget::{Space, container, stack},
};

use super::{Event, Mode, Profiles, Shown};
use crate::{
    app::Message,
    widgets::{FrameAnchor, FrameKind, FrameLayer, Framed, Pic},
};

/// How far a frame reaches past the card's sides: the card's and the full
/// profile's.
const FRAME_SIDE: f32 = 12.0;
const FRAME_SIDE_LARGE: f32 = 16.0;
/// How much lower the full profile's top staple sits.
const FRAME_TOP_SHIFT: f32 = 8.0;

/// Whose effect plays on a card, by their id and its SKU, and from when.
type Began = (String, String, Instant);

/// How long after its card opens an effect begins, so the card is in place
/// under it.
const AFTER_CARD: Duration = Duration::from_millis(250);

/// The least time between an effect's ticks, in milliseconds: one whose
/// layers all last no time doesn't start over again and again.
const LEAST_TICK: u64 = 16;

/// How far into its effect a card is at `now`, in milliseconds; none before
/// it began.
fn into(since: Instant, now: Instant) -> Option<u64> {
    now.checked_duration_since(since)
        .map(|time| time.as_millis() as u64)
}

/// When the effect began to play on a card, by which card; ticks carry the
/// generation they were asked in, so an old one does nothing.
#[derive(Default)]
pub struct EffectClock {
    card: Option<Began>,
    panel: Option<Began>,
    /// The account's own card in its popover, from when it opened.
    pub(super) account: Option<Instant>,
    /// The effect it wears, by its SKU.
    pub(super) account_sku: Option<String>,
    /// The editor's choice of an effect: the effect its preview wears, from
    /// when it began to.
    pub(super) editor: Option<(String, Instant)>,
    /// A tick fell due with Reduce motion on, so none is asked for: with it
    /// off again they're asked for anew.
    pub(super) held: bool,
    generation: u64,
}

/// Whether a layer shows `time` milliseconds after the effect began.
pub(crate) fn layer_shown(layer: &EffectLayer, time: u64) -> bool {
    let Some(since) = time.checked_sub(u64::from(layer.start)) else {
        return false;
    };
    let duration = u64::from(layer.duration);
    let cycle = duration + u64::from(layer.loop_delay);
    (layer.looped || since <= duration)
        && (!layer.looped || layer.loop_delay == 0 || since % cycle.max(1) <= duration)
}

/// When the last layer that doesn't loop ends, and whether any loops.
fn end(effect: &ProfileEffect) -> (u64, bool) {
    let last = effect
        .layers
        .iter()
        .map(|layer| u64::from(layer.start) + u64::from(layer.duration))
        .max()
        .unwrap_or(0);
    (last, effect.layers.iter().any(|layer| layer.looped))
}

/// Where in the effect it is `time` milliseconds after it began: one
/// that has no looping layer starts again from its beginning once played
/// out, for as long as a card or a preview shows it.
pub(crate) fn cycle_time(effect: &ProfileEffect, time: u64) -> u64 {
    let (last, loops) = end(effect);
    if loops {
        time
    } else {
        time % (last + 1).max(1)
    }
}

/// The next time after `time` that a layer shows or goes, or the effect
/// ends; none when nothing more changes.
pub(crate) fn next_change(effect: &ProfileEffect, time: u64) -> Option<u64> {
    let mut times = Vec::new();
    for layer in &effect.layers {
        let start = u64::from(layer.start);
        let duration = u64::from(layer.duration);
        times.push(start);
        if !layer.looped {
            times.push(start + duration + 1);
        } else if layer.loop_delay > 0 && time >= start {
            let cycle = duration + u64::from(layer.loop_delay);
            let into = start + (time - start) / cycle * cycle;
            times.extend([into + duration + 1, into + cycle]);
        }
    }
    let (last, loops) = end(effect);
    if !loops {
        times.push(last + 1);
    }
    times.into_iter().filter(|&at| at > time).min()
}

/// The effect a profile wears, when the profile switches show effects and
/// the core has fetched it.
pub(super) fn worn_effect<'a>(state: &'a AppState, shown: &Shown) -> Option<&'a ProfileEffect> {
    let sku = state
        .cosmetics
        .effect(shown.look.profile().effect.as_deref())?;
    state
        .profile_effects
        .iter()
        .find(|effect| effect.sku == sku)
        .map(|effect| &**effect)
}

/// The effect's pictures to ask for: its still, and its layers while
/// pictures play.
pub(super) fn effect_pictures(state: &AppState, shown: &Shown, plays: bool) -> Vec<String> {
    let Some(effect) = worn_effect(state, shown) else {
        return Vec::new();
    };
    let mut urls: Vec<String> = effect.still.iter().cloned().collect();
    if plays {
        urls.extend(effect.layers.iter().map(|layer| layer.src.clone()));
    }
    urls
}

/// The frame's pictures to ask for.
pub(super) fn frame_pictures(state: &AppState, shown: &Shown) -> Vec<String> {
    let profile = shown.look.profile();
    state
        .cosmetics
        .frame(Some(&profile.frame))
        .into_iter()
        .flat_map(|frame| frame.iter())
        .map(|layer| layer.src.clone())
        .collect()
}

impl Profiles {
    /// The cards' effects play from their opening, each once a layer of it
    /// came; another person's, or another effect, from its own start.
    /// Whether one began now.
    pub(super) fn follow_card_effects(&mut self, state: &AppState) -> bool {
        let now = Instant::now();
        let clock = &mut self.effect;
        let mut began = false;
        for (shown, slot) in [
            (self.shown.as_ref(), &mut clock.card),
            (self.panel.as_ref(), &mut clock.panel),
        ] {
            let worn = shown.and_then(|shown| Some((shown, worn_effect(state, shown)?)));
            let Some((shown, effect)) = worn else {
                *slot = None;
                continue;
            };
            let user = &shown.look.profile().id;
            if slot
                .as_ref()
                .is_some_and(|(whose, sku, _)| whose == user && *sku == effect.sku)
            {
                continue;
            }
            *slot = effect
                .layers
                .iter()
                .any(|layer| state.pictures.contains_key(&layer.src))
                .then(|| (user.clone(), effect.sku.clone(), now + AFTER_CARD));
            began |= slot.is_some();
        }
        began
    }

    /// While the editor's choice of an effect is open its preview plays the
    /// effect it wears, each from its start, and again as another is
    /// chosen or comes. Whether one began now.
    pub(super) fn follow_editor_effect(&mut self, state: &AppState) -> bool {
        let worn = self
            .editor
            .get()
            .and_then(|editor| editor.effect_choice())
            .and_then(|shown| worn_effect(state, shown))
            .map(|effect| effect.sku.clone());
        if worn.as_ref() == self.effect.editor.as_ref().map(|(sku, _)| sku) {
            return false;
        }
        self.effect.editor = worn.map(|sku| (sku, Instant::now()));
        self.effect.editor.is_some()
    }

    /// An effect began (a card, the account's popover or the editor's
    /// preview opened): the next time one of its layers shows or goes is
    /// asked for.
    pub(super) fn time_effects(&mut self, state: &AppState) -> Task<Message> {
        self.effect.generation += 1;
        let generation = self.effect.generation;
        self.effect_tick(generation, state)
    }

    /// The layers of the effects the cards shown wear (the card, the one
    /// beside a DM, the account's own), while pictures hold still and none
    /// is asked for: fetched to the disk cache ahead, behind every picture
    /// shown and not into memory, so an effect plays at once rather than
    /// after its pictures download.
    pub(crate) fn effect_layers_ahead(&self, state: &AppState) -> Vec<String> {
        [
            self.shown.as_ref(),
            self.panel.as_ref(),
            self.account.as_ref().map(|(_, shown)| shown),
        ]
        .into_iter()
        .flatten()
        .filter_map(|shown| worn_effect(state, shown))
        .flat_map(|effect| effect.layers.iter().map(|layer| layer.src.clone()))
        .collect()
    }

    /// A card opened or grew to the full profile: its effect starts over.
    pub(super) fn restart_effect(&mut self) {
        self.effect.card = None;
        self.effect.generation += 1;
    }

    /// A layer of a playing effect shows or goes now: the view takes it,
    /// and the next such time is asked for.
    pub(super) fn effect_tick(&self, generation: u64, state: &AppState) -> Task<Message> {
        let clock = &self.effect;
        if generation != clock.generation {
            return Task::none();
        }
        let now = Instant::now();
        let at = |began: &Option<Began>| began.as_ref().map(|(_, _, since)| *since);
        let next = [
            (self.shown.as_ref(), at(&clock.card)),
            (self.panel.as_ref(), at(&clock.panel)),
            (self.account.as_ref().map(|(_, shown)| shown), clock.account),
            (
                self.editor.get().and_then(|editor| editor.effect_choice()),
                clock.editor.as_ref().map(|(_, since)| *since),
            ),
        ]
        .into_iter()
        .filter_map(|(shown, since)| {
            let effect = worn_effect(state, shown?)?;
            let since = since?;
            let Some(time) = into(since, now) else {
                return Some(since.duration_since(now).as_millis() as u64 + 1);
            };
            let time = cycle_time(effect, time);
            next_change(effect, time).map(|at| at - time)
        })
        .min();
        match next {
            Some(wait) => crate::after(
                Duration::from_millis(wait.max(LEAST_TICK)),
                Message::Profile(Event::EffectTick(generation)),
            ),
            None => Task::none(),
        }
    }
}

/// The card `card`, `width` wide, with its effect over it and its frame
/// round it, as `mode` shows them.
pub(super) fn dressed<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    mode: Mode,
    width: f32,
    card: Element<'a, Message>,
) -> Element<'a, Message> {
    let began = match mode {
        Mode::Docked => &ctx.profiles.effect.panel,
        Mode::Card | Mode::Side => &ctx.profiles.effect.card,
    };
    let since = began.as_ref().map(|(_, _, since)| *since);
    dressed_since(ctx, shown, mode, width, card, since)
}

/// [`dressed`], its effect playing `since` then, again and again.
pub(super) fn dressed_since<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    mode: Mode,
    width: f32,
    card: Element<'a, Message>,
    since: Option<Instant>,
) -> Element<'a, Message> {
    // An effect and a frame come after the card does: it's wrapped the same
    // without them, or the card would start over as they come, scrolled back
    // to its top and its message box no longer written in.
    let effect = effect_view(ctx, shown, width, since).unwrap_or_else(|| Space::new().into());
    let card = stack![card, effect];
    let layers = frame_art(ctx, shown, mode, width);
    let (side, shift) = if mode.large() {
        (FRAME_SIDE_LARGE, FRAME_TOP_SHIFT)
    } else {
        (FRAME_SIDE, 0.0)
    };
    Framed::new(card, layers, side, shift).into()
}

/// The room the card docked beside a DM leaves round it in its panel,
/// `outer` wide: `inset` on each side where it wears no frame; with one,
/// the frame's 12 px past each side and how far its staples reach above
/// and below the card, so the whole frame lies inside the panel, past
/// neither the timeline nor the header.
pub(super) fn docked_room(
    ctx: crate::ctx::Ctx<'_>,
    shown: &Shown,
    outer: f32,
    inset: f32,
) -> iced::Padding {
    let side = FRAME_SIDE.max(inset);
    let width = outer - 2.0 * side;
    let layers = frame_art(ctx, shown, Mode::Docked, width);
    if layers.is_empty() {
        return iced::Padding::new(inset);
    }
    let across = width + 2.0 * FRAME_SIDE;
    iced::Padding {
        top: inset.max(backcord_iced_kit::widgets::frame_room_above(&layers, across).ceil()),
        bottom: inset.max(backcord_iced_kit::widgets::frame_room_below(&layers, across).ceil()),
        left: side,
        right: side,
    }
}

/// The effect over a card `width` wide: its still at rest, its layers
/// showing `since` it began to play while pictures play.
fn effect_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    width: f32,
    since: Option<Instant>,
) -> Option<Element<'a, Message>> {
    let effect = worn_effect(ctx.state, shown).filter(|effect| !effect.layers.is_empty())?;
    let pictures = &ctx.state.pictures;
    let time = since
        .and_then(|since| into(since, Instant::now()))
        .map(|time| cycle_time(effect, time));
    let playing = ctx.plays && time.is_some();
    // About to play, it's bare: its still would flash before its first frame.
    if ctx.plays && since.is_some() && !playing {
        return None;
    }
    let tall = |url: &str| {
        let picture = pictures.get(url)?;
        (picture.width > 0).then(|| (width * picture.height as f32 / picture.width as f32).round())
    };
    let mut layers = stack![Space::new().width(Length::Fill).height(Length::Fill)];
    if playing {
        let time = time.unwrap_or_default();
        for layer in effect
            .layers
            .iter()
            .filter(|layer| layer_shown(layer, time))
        {
            let Some(height) = tall(&layer.src) else {
                continue;
            };
            let at = Rectangle::new(
                iced::Point::new(layer.x as f32, layer.y as f32),
                Size::new(width, height),
            );
            let size = Size::new(width, (at.y + height).max(1.0));
            if let Some(moving) = ctx.moving(&layer.src, size, at, false) {
                layers = layers.push(moving.forever());
            } else if let Some(still) = ctx.picture(&layer.src, width as u32, height as u32, false)
            {
                layers = layers.push(Pic::new(still, size).at(at));
            }
        }
    } else {
        let url = effect.still.as_deref()?;
        let height = tall(url)?;
        let still = ctx.picture(url, width as u32, height as u32, false)?;
        layers = layers.push(Pic::new(still, Size::new(width, height)));
    }
    Some(
        container(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .into(),
    )
}

/// The editor's tile of the effect worn, `size` big; none without one.
pub(super) fn effect_tile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    size: Size,
) -> Option<Element<'a, Message>> {
    shown.look.profile().effect.as_ref()?;
    let still = worn_effect(ctx.state, shown).and_then(|effect| effect.still.as_deref());
    Some(effect_thumbnail(ctx, still, size))
}

/// An effect's `still` covering a little card `size` big from its top, as
/// Discord's tiles show it (a light panel, the name's and bio's bars at the
/// lower left): the card alone until the picture comes.
pub(super) fn effect_thumbnail<'a>(
    ctx: crate::ctx::Ctx<'a>,
    still: Option<&str>,
    size: Size,
) -> Element<'a, Message> {
    let bar = |x: f32, y: f32, width: f32, height: f32, radius: f32, colour: u32| {
        crate::controls::placed(
            container(Space::new())
                .width(size.width * width)
                .height(size.height * height)
                .style(move |_| crate::style::rounded(crate::style::hex(colour), radius)),
            size.width * x,
            size.height * y,
        )
    };
    let mut tile = stack![
        Space::new().width(size.width).height(size.height),
        bar(0.2, 0.12, 0.6, 0.38, 2.0, 0x8f8f93),
        bar(0.19, 0.81, 0.28, 0.06, 1.0, 0x4d4e63),
        bar(0.19, 0.9, 0.26, 0.07, 1.0, 0x414255),
    ];
    let still = still.and_then(|url| {
        let picture = ctx.state.pictures.get(url)?;
        let height = (size.width * picture.height as f32 / picture.width.max(1) as f32).round();
        let handle = ctx.picture(url, size.width as u32, height as u32, false)?;
        Some(Pic::new(handle, Size::new(size.width, height)))
    });
    if let Some(still) = still {
        tile = tile.push(container(still).height(size.height).clip(true));
    }
    tile.into()
}

/// How far the frame worn round a card `width` wide reaches above it, so
/// what holds the card leaves room for it; none until its pictures came.
pub(super) fn frame_room_above(
    ctx: crate::ctx::Ctx<'_>,
    shown: &Shown,
    mode: Mode,
    width: f32,
) -> f32 {
    let side = if mode.large() {
        FRAME_SIDE_LARGE
    } else {
        FRAME_SIDE
    };
    backcord_iced_kit::widgets::frame_room_above(
        &frame_art(ctx, shown, mode, width),
        width + 2.0 * side,
    )
}

/// The editor's tile of the frame worn, `size` big; none without one.
pub(super) fn frame_tile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    size: Size,
) -> Option<Element<'a, Message>> {
    let frame = &shown.look.profile().frame;
    (!frame.is_empty()).then(|| frame_thumbnail(ctx, frame, size))
}

/// A frame round a small blank card, in a tile `size` big: the card alone
/// until its pictures come.
pub(super) fn frame_thumbnail<'a>(
    ctx: crate::ctx::Ctx<'a>,
    frame: &[backcord_core::chat::ProfileFrameLayer],
    size: Size,
) -> Element<'a, Message> {
    let width = (size.width * 0.5).round();
    let ground = ctx.look.theme.panel;
    let card: Element<'a, Message> = container(Space::new())
        .width(width)
        .height((size.height * 0.62).round())
        .style(move |_: &iced::Theme| crate::style::rounded(ground, 6))
        .into();
    let layers = layers_art(ctx, frame, false, width);
    let card = if layers.is_empty() {
        card
    } else {
        Framed::contained(card, layers, FRAME_SIDE).into()
    };
    container(card).center(Length::Fill).into()
}

/// The frame's layers at the width it's drawn, `side` past each of the
/// card's sides; the full profile leaves out the staple at the foot,
/// as Discord's does.
fn frame_art(ctx: crate::ctx::Ctx<'_>, shown: &Shown, mode: Mode, width: f32) -> Vec<FrameLayer> {
    let state = ctx.state;
    let profile = shown.look.profile();
    let Some(frame) = state.cosmetics.frame(Some(&profile.frame)) else {
        return Vec::new();
    };
    layers_art(ctx, frame, mode.large(), width)
}

/// A frame's layers at the width it's drawn, those whose pictures came.
fn layers_art(
    ctx: crate::ctx::Ctx<'_>,
    frame: &[backcord_core::chat::ProfileFrameLayer],
    large: bool,
    width: f32,
) -> Vec<FrameLayer> {
    let state = ctx.state;
    let side = if large { FRAME_SIDE_LARGE } else { FRAME_SIDE };
    let across = width + 2.0 * side;
    frame
        .iter()
        .filter_map(|layer| {
            let kind = match layer.kind.as_str() {
                "staple" => FrameKind::Staple,
                "rail" => FrameKind::Rail,
                "border" => FrameKind::Border,
                _ => return None,
            };
            let anchor = match layer.anchor.as_str() {
                "bottom" => FrameAnchor::Bottom,
                "center" => FrameAnchor::Center,
                _ => FrameAnchor::Top,
            };
            if large && kind == FrameKind::Staple && anchor == FrameAnchor::Bottom {
                return None;
            }
            let picture = state.pictures.get(&layer.src)?;
            if picture.width == 0 {
                return None;
            }
            let height = (across * picture.height as f32 / picture.width as f32).round();
            // The picture as decoded, which is about as wide as a card draws
            // it, scaled as it's drawn: a copy fitted to the size would be
            // made on the fitter's thread and missing meanwhile, so the frame
            // would blink, and the room above the card jump, as the window
            // scrolls or changes scale.
            let handle = ctx.fit(picture, picture.width, picture.height, false)?;
            Some(FrameLayer {
                picture: handle,
                height,
                kind,
                anchor,
                front: layer.front,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(start: u32, duration: u32, looped: bool, loop_delay: u32) -> EffectLayer {
        EffectLayer {
            src: String::new(),
            x: 0,
            y: 0,
            start,
            duration,
            looped,
            loop_delay,
        }
    }

    #[test]
    fn layers_show_from_their_start_for_their_duration_and_again_when_they_loop() {
        let once = layer(100, 500, false, 0);
        assert!(!layer_shown(&once, 50));
        assert!(layer_shown(&once, 100) && layer_shown(&once, 600));
        assert!(!layer_shown(&once, 601));
        let again = layer(0, 400, true, 600);
        assert!(layer_shown(&again, 300));
        assert!(!layer_shown(&again, 700), "in its delay");
        assert!(layer_shown(&again, 1100), "the next round");
        let always = layer(0, 400, true, 0);
        assert!(layer_shown(&always, 5000));
    }

    #[test]
    fn ticks_fall_only_when_a_layer_shows_or_goes_and_it_starts_over() {
        let effect = ProfileEffect {
            sku: "1".into(),
            still: None,
            layers: vec![layer(100, 500, false, 0), layer(200, 300, false, 0)],
        };
        assert_eq!(next_change(&effect, 0), Some(100));
        assert_eq!(next_change(&effect, 100), Some(200));
        assert_eq!(next_change(&effect, 200), Some(501));
        assert_eq!(next_change(&effect, 501), Some(601));
        // Played out, it starts over while its card is open.
        assert_eq!(cycle_time(&effect, 600), 600);
        assert_eq!(cycle_time(&effect, 601), 0);
        assert_eq!(cycle_time(&effect, 701), 100);
        // A layer that loops forever with no delay asks for nothing more
        // once it shows.
        let looping = ProfileEffect {
            layers: vec![layer(0, 400, true, 0)],
            ..effect
        };
        let now = Instant::now();
        assert_eq!(into(now + AFTER_CARD, now), None, "the card comes in first");
        assert_eq!(into(now, now + AFTER_CARD), Some(250));
        assert_eq!(next_change(&looping, 10), None);
        assert_eq!(cycle_time(&looping, 100_000), 100_000);
    }
}
