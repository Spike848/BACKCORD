//! Side by side: two streams watched, or more, filling the stage beside each
//! other, or one over another where it's narrow, with everyone else in rows
//! beneath. A bar between two is dragged to give one more of the room, and
//! a double click on it makes them equal. Chosen in a watched stream's menu
//! while the call lasts; the shares are kept, by how many streams there are.

use backcord_core::voice;
use iced::{
    Element, Length, Point, Rectangle, Size,
    widget::{Space, container, pin, stack},
};

use super::{
    Slot,
    layout::{ASPECT, GAP, INSET, NARROWEST, strip, whole},
    on_stage, place_videos, stage_foot, stage_size, staged,
};
use crate::{
    app::{App, Message},
    call::Event,
    video::Held,
    widgets::Splitter,
};

/// How wide a bar between two streams is, in the gap between them.
const BAR: f32 = 2.0;
/// The least the streams in a row are tall, however many others are beneath:
/// then it all scrolls.
const LOWEST_ROW: f32 = 160.0;

/// Whether the streams are side by side, and the drag going on.
#[derive(Default)]
pub struct Side {
    pub on: bool,
    /// Grows as the shares change by themselves, for the tiles to glide
    /// there: a drag moves them at once.
    pub turn: u32,
    held: Option<HeldBar>,
    /// The bar whose drag ended by itself, the button still down on it: it
    /// moves nothing more until that comes up.
    spent: Option<usize>,
    /// Shares a drag ended so left are still to be kept.
    owed: bool,
}

/// A bar held.
struct HeldBar {
    bar: usize,
    /// How many tiles there were as it was taken.
    tiles: usize,
    /// The shares it was taken at.
    from: Vec<f32>,
    /// Keeps the videos at the size they had until it's let go.
    _videos: Held,
}

impl Side {
    /// The bar held is let go wherever it is, as the tiles change under it.
    pub fn release(&mut self) {
        if let Some(held) = self.held.take() {
            self.spent = Some(held.bar);
            self.owed = true;
        }
    }

    /// The call ended.
    pub fn over(&mut self) {
        self.release();
        self.on = false;
    }
}

#[derive(Clone, Debug)]
pub enum Drag {
    /// The bar after this stream, and how far it is from where it was taken.
    By(usize, f32),
    Done,
    Equal,
}

/// Where everything goes side by side.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub tiles: Vec<Rectangle>,
    /// The bars between the streams.
    pub bars: Vec<Rectangle>,
    /// The streams are over each other.
    pub column: bool,
    /// How tall it all is.
    pub content: f32,
    /// Each stream's share of the room there is along them, which add up
    /// to 1.
    pub shares: Vec<f32>,
    along: f32,
    least: f32,
}

/// `shares` for `count` streams, adding up to 1 with none under `least`:
/// those under it take from the others by what they have to spare. Equal
/// for shares of another number, or that make no sense, and where there's
/// no room for more than the least.
fn fitted(shares: &[f32], count: usize, least: f32) -> Vec<f32> {
    let sum: f32 = shares.iter().sum();
    let sound = shares
        .iter()
        .all(|share| share.is_finite() && *share >= 0.0);
    if shares.len() != count || !sound || !sum.is_normal() || least * count as f32 >= 1.0 {
        return vec![1.0 / count.max(1) as f32; count];
    }
    let shares = shares.iter().map(|share| share / sum);
    let short: f32 = shares.clone().map(|share| (least - share).max(0.0)).sum();
    let spare: f32 = shares.clone().map(|share| (share - least).max(0.0)).sum();
    shares
        .map(|share| least + (share - least).max(0.0) * (1.0 - short / spare))
        .collect()
}

/// The `shares` with the bar after the stream at `bar` moved `by` of the
/// whole room: what one gets the other gives, neither under `least`.
fn moved(shares: &[f32], bar: usize, by: f32, least: f32) -> Vec<f32> {
    let mut shares = shares.to_vec();
    if let [Some(before), Some(after)] = [shares.get(bar).copied(), shares.get(bar + 1).copied()] {
        let both = before + after;
        let wide = (before + by).min(both - least).max(least.min(both / 2.0));
        shares[bar] = wide;
        shares[bar + 1] = both - wide;
    }
    shares
}

/// Where `count` tiles go on a stage of `size`, those of `streams` side by
/// side by their `shares` and the others in rows beneath.
pub fn places(count: usize, streams: &[usize], shares: &[f32], size: Size) -> Placed {
    let span = size.width - 2.0 * INSET;
    let others = count.saturating_sub(streams.len());
    let (strip_width, strip_columns, strip_height) = strip(others, span, GAP);
    let under = if others > 0 { GAP + strip_height } else { 0.0 };
    let many = streams.len() as f32;
    let gaps = (many - 1.0).max(0.0) * GAP;
    let column = size.width < size.height || span - gaps < many * NARROWEST;
    let lowest = NARROWEST * ASPECT;
    let tall = size.height - 2.0 * INSET - under;
    let tall = if column {
        tall.max(many * lowest + gaps)
    } else {
        tall.max(LOWEST_ROW)
    };
    let along = ((if column { tall } else { span }) - gaps).max(1.0);
    let least = (if column { lowest } else { NARROWEST }) / along;
    let shares = fitted(shares, streams.len(), least);
    // Each the largest 16:9 in its part of the room.
    let shapes: Vec<Size> = shares
        .iter()
        .map(|share| {
            let length = share * along;
            let wide = if column {
                span.min(length / ASPECT)
            } else {
                length.min(tall / ASPECT)
            };
            Size::new(wide, wide * ASPECT)
        })
        .collect();
    // A row is as tall as its tallest, and all is centred with the rest.
    let used = if column {
        tall
    } else {
        shapes.iter().map(|shape| shape.height).fold(0.0, f32::max)
    };
    let top = INSET.max((size.height - used - under) / 2.0);
    let mut tiles = vec![Rectangle::default(); count];
    let mut bars = Vec::new();
    let mut at = if column { top } else { INSET };
    for (index, (slot, share)) in streams.iter().zip(&shares).enumerate() {
        let length = share * along;
        let shape = shapes[index];
        let (x, y) = if column {
            (
                (size.width - shape.width) / 2.0,
                at + (length - shape.height) / 2.0,
            )
        } else {
            (
                at + (length - shape.width) / 2.0,
                top + (used - shape.height) / 2.0,
            )
        };
        if let Some(tile) = tiles.get_mut(*slot) {
            *tile = whole(x, y, shape.width, shape.height);
        }
        at += length + GAP;
        if index + 1 < streams.len() {
            let bar = at - (GAP + BAR) / 2.0;
            bars.push(if column {
                Rectangle::new(Point::new(INSET, bar.round()), Size::new(span, BAR))
            } else {
                Rectangle::new(Point::new(bar.round(), top), Size::new(BAR, used))
            });
        }
    }
    let first = top + used + GAP;
    let strip_tall = strip_width * ASPECT;
    let rest = (0..count).filter(|slot| !streams.contains(slot));
    for (place, slot) in rest.enumerate() {
        // The last row, when it isn't full, is centred under the others.
        let (row, column) = (place / strip_columns, place % strip_columns);
        let in_row = (others - row * strip_columns).min(strip_columns);
        let row_width = in_row as f32 * (strip_width + GAP) - GAP;
        tiles[slot] = whole(
            (size.width - row_width) / 2.0 + column as f32 * (strip_width + GAP),
            first + row as f32 * (strip_tall + GAP),
            strip_width,
            strip_tall,
        );
    }
    Placed {
        tiles,
        bars,
        column,
        content: size.height.max(top + used + under + INSET),
        shares,
        along,
        least,
    }
}

/// The places among `slots` of the streams watched.
fn watched(voice: &voice::State, slots: &[Slot]) -> Vec<usize> {
    let people = on_stage(voice);
    slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| {
            matches!(slot, Slot::Stream(index) if people
                .get(*index)
                .is_some_and(|person| watches(voice, &person.id)))
        })
        .map(|(place, _)| place)
        .collect()
}

fn watches(voice: &voice::State, user: &str) -> bool {
    voice.watching.iter().any(|watching| watching.user == user)
}

/// Two streams or more are watched, so they can go side by side.
pub fn offered(app: &App) -> bool {
    let voice = &app.client.state().voice;
    voice.watching.len() > 1 && watched(voice, &staged(app).slots()).len() > 1
}

/// The streams are side by side now: chosen, with two at least and no tile
/// large.
pub fn shown(app: &App) -> bool {
    app.call.side.on && app.call.focus.is_none() && offered(app)
}

/// Where `slots` go side by side in `size`, while they do.
pub fn placed(app: &App, slots: &[Slot], size: Size) -> Option<Placed> {
    if !shown(app) {
        return None;
    }
    let streams = watched(&app.client.state().voice, slots);
    let shares = app
        .layout
        .voice
        .stream_shares
        .get(&streams.len())
        .map_or(&[][..], Vec::as_slice);
    Some(places(slots.len(), &streams, shares, size))
}

/// What the tiles glide by as it changes: which streams are side by side,
/// and the shares changed by themselves.
pub fn arranged(app: &App, slots: &[Slot]) -> Option<(u32, Vec<usize>)> {
    shown(app).then(|| {
        (
            app.call.side.turn,
            watched(&app.client.state().voice, slots),
        )
    })
}

/// The bars, each where it goes on the stage: a layer of their own, empty
/// while there are none, so each keeps its state as tiles come and go.
pub fn bars<'a>(app: &'a App, slots: &[Slot], size: Size) -> Element<'a, Message> {
    let mut layer = stack![Space::new().width(Length::Fill).height(Length::Fill)]
        .width(Length::Fill)
        .height(Length::Fill);
    let Some(placed) = placed(app, slots, size) else {
        return layer.into();
    };
    let theme = &app.theme;
    for (index, bar) in placed.bars.iter().enumerate() {
        let splitter = Splitter::new(
            iced::Color::TRANSPARENT,
            theme.line,
            theme.faint,
            move |by| Message::Call(Event::Side(Drag::By(index, by))),
            Message::Call(Event::Side(Drag::Done)),
            Message::Call(Event::Side(Drag::Equal)),
        )
        .across(placed.column);
        let sized = container(splitter).width(bar.width).height(bar.height);
        layer = layer.push(pin(sized).x(bar.x).y(bar.y));
    }
    layer.into()
}

/// A drag ends as the tiles it was between change in number, or the bar
/// goes, and what it left is kept. `stage` says whether the stage shows.
pub fn settle(app: &mut App, stage: bool) {
    let side = &app.call.side;
    if side.held.is_none() && side.spent.is_none() && !side.owed {
        return;
    }
    let slots = staged(app).slots();
    let bars = if stage && shown(app) {
        watched(&app.client.state().voice, &slots)
            .len()
            .saturating_sub(1)
    } else {
        0
    };
    let side = &mut app.call.side;
    if side
        .held
        .as_ref()
        .is_some_and(|held| held.bar >= bars || held.tiles != slots.len())
    {
        side.release();
    }
    // A bar that's gone never says it was let go.
    side.spent = side.spent.filter(|bar| *bar < bars);
    if std::mem::take(&mut side.owed) {
        store(app);
    }
}

/// Side by side turned on, with no tile large, or off.
pub fn turn(app: &mut App, on: bool) {
    app.call.side.on = on;
    app.call.side.release();
    if on {
        app.call.focus = None;
        app.call.full = false;
    }
    place_videos(app);
}

/// A bar moved, let go, or clicked twice.
pub fn drag(app: &mut App, drag: Drag) {
    let slots = staged(app).slots();
    let mut size = stage_size(app);
    size.height -= stage_foot(app, slots.len());
    let Some(now) = placed(app, &slots, size) else {
        app.call.side.release();
        return;
    };
    let count = now.shares.len();
    match drag {
        Drag::By(bar, by) => {
            if app.call.side.spent == Some(bar) {
                return;
            }
            app.call.side.spent = None;
            let videos = &app.video;
            let held = app.call.side.held.get_or_insert_with(|| HeldBar {
                bar,
                tiles: slots.len(),
                from: now.shares,
                _videos: videos.hold(),
            });
            let shares = moved(&held.from, bar, by / now.along, now.least);
            app.layout.voice.stream_shares.insert(count, shares);
        }
        Drag::Done => {
            app.call.side.spent = None;
            // A click alone moved nothing.
            if app.call.side.held.take().is_some() {
                keep(app);
            }
        }
        Drag::Equal => {
            app.call.side.held = None;
            app.call.side.spent = None;
            app.call.side.turn = app.call.side.turn.wrapping_add(1);
            app.layout.voice.stream_shares.remove(&count);
            keep(app);
        }
    }
}

fn keep(app: &mut App) {
    store(app);
    place_videos(app);
}

fn store(app: &App) {
    crate::layout::store(
        app.client.root(),
        "stream_shares",
        &app.layout.voice.stream_shares,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Size = Size::new(1500.0, 800.0);

    fn whole_of(shares: &[f32]) -> bool {
        (shares.iter().sum::<f32>() - 1.0).abs() < 0.001
    }

    #[test]
    fn two_streams_share_the_row_and_the_others_go_beneath() {
        let placed = places(5, &[0, 1], &[], WIDE);
        let [left, right] = [placed.tiles[0], placed.tiles[1]];
        assert!(!placed.column);
        assert_eq!((left.y, left.height), (right.y, right.height));
        assert!(left.x + left.width < right.x);
        assert!((left.height / left.width - ASPECT).abs() < 0.01, "16:9");
        for other in &placed.tiles[2..] {
            assert!(other.y >= left.y + left.height, "beneath");
            assert!(other.width < left.width);
        }
        assert_eq!(placed.content, WIDE.height, "all in sight");
        let bar = placed.bars[0];
        assert!(bar.x >= left.x + left.width && bar.x + bar.width <= right.x);
        // With the first one's stream not watched, the same with others.
        let later = places(5, &[1, 2, 4], &[], WIDE);
        assert_eq!(later.bars.len(), 2);
        assert!(later.tiles[0].y > later.tiles[1].y);
        assert!(whole_of(&later.shares));
    }

    #[test]
    fn many_others_beneath_never_make_the_streams_small() {
        let placed = places(22, &[0, 1], &[], WIDE);
        assert!(!placed.column);
        assert!(placed.tiles[..2].iter().all(|tile| tile.height >= 159.0));
        let last = placed.tiles[21];
        assert!(last.y >= placed.tiles[0].y + placed.tiles[0].height);
        assert!(last.y + last.height <= placed.content, "it scrolls to them");
        // In a low window too.
        let low = places(22, &[0, 1], &[], Size::new(900.0, 300.0));
        assert!(low.tiles[..2].iter().all(|tile| tile.height >= 159.0));
        assert!(low.content > 300.0);
    }

    #[test]
    fn a_narrow_stage_puts_them_over_each_other() {
        let placed = places(2, &[0, 1], &[], Size::new(500.0, 800.0));
        assert!(placed.column);
        assert!(placed.tiles[0].y + placed.tiles[0].height <= placed.tiles[1].y);
        assert_eq!(placed.tiles[0].x, placed.tiles[1].x);
        assert!(placed.bars[0].width > placed.bars[0].height);
        // Too low for four of them, they scroll at the least size.
        let four = places(4, &[0, 1, 2, 3], &[], Size::new(420.0, 300.0));
        assert!(four.content > 300.0);
        assert!(four.tiles.iter().all(|tile| tile.width >= NARROWEST - 1.0));
    }

    #[test]
    fn shares_add_up_to_one_and_none_is_too_small_after_any_drag() {
        let mut shares = Vec::new();
        for (bar, by) in [
            (0, 0.2),
            (1, 5.0),
            (0, -9.0),
            (1, -0.1),
            (7, 0.3),
            (0, 0.05),
        ] {
            let placed = places(6, &[0, 1, 2], &shares, WIDE);
            shares = moved(&placed.shares, bar, by, placed.least);
            assert!(whole_of(&shares), "{shares:?}");
            assert!(shares.iter().all(|share| *share >= placed.least - 0.001));
            let placed = places(6, &[0, 1, 2], &shares, WIDE);
            assert!(
                placed.tiles[..3]
                    .iter()
                    .all(|tile| tile.width >= NARROWEST - 1.0)
            );
        }
        // The same shares in a smaller window keep to the least there.
        let small = places(3, &[0, 1, 2], &[0.9, 0.05, 0.05], Size::new(700.0, 500.0));
        assert!(whole_of(&small.shares));
        assert!(small.tiles.iter().all(|tile| tile.width >= NARROWEST - 1.0));
    }

    #[test]
    fn shares_that_make_no_sense_are_equal() {
        for bad in [
            &[] as &[f32],
            &[1.0],
            &[0.0, 0.0],
            &[f32::NAN, 1.0],
            &[-1.0, 2.0],
            &[f32::MAX, f32::MAX],
        ] {
            assert_eq!(fitted(bad, 2, 0.1), [0.5, 0.5], "{bad:?}");
        }
        assert_eq!(fitted(&[0.9, 0.1], 2, 0.6), [0.5, 0.5], "no room");
        assert!(fitted(&[], 0, 0.1).is_empty());
    }
}
