//! The stage's layout, with no window in it: which tiles there are and
//! in what order, where each goes at a size, which the corner shows, the
//! pixels a tile's frames are made at, and the words under a tile.

use backcord_core::voice::{self, Participant, SharePhase};
use iced::{Point, Rectangle, Size};

use crate::tile;

/// Between tiles, as Phoenix's; none full screen.
pub(super) const GAP: f32 = 8.0;

/// Round the stage's edge: room for a speaking tile's glow to fade out
/// before it, rather than be cut by it; none full screen.
pub(super) const INSET: f32 = backcord_iced_kit::style::GLOW_REACH;

/// Tiles' shape: 16:9, streams' and people's alike.
pub(super) const ASPECT: f32 = 0.5625;

/// The narrowest a tile of the grid gets before more people scroll.
pub(super) const NARROWEST: f32 = 160.0;

/// The corner picture's size.
pub const CORNER: Size = Size::new(320.0, 180.0);

/// The tile shown large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    Person(String),
    Stream(String),
    OwnScreen,
}

/// What the corner picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pip {
    None,
    Watched,
    Shared,
    Camera(usize),
}

/// What a tile shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    OwnScreen,
    Stream(usize),
    Person(usize),
}

/// The participants the stage's tiles are of, which a [`Slot`]'s and a
/// [`Pip::Camera`]'s index count in: on a Discord stage its speakers
/// alone, who come before its audience: the audience, with whoever is
/// invited and hasn't said yes, shows under the tiles. This account comes first, so in the audience it's before the
/// speakers: they're the run that starts at the first of them.
pub fn on_stage(voice: &voice::State) -> &[Participant] {
    if !voice.active() {
        return &[];
    }
    let people = &voice.participants;
    let first = people
        .iter()
        .position(|person| !person.listens())
        .unwrap_or(people.len());
    let speakers = people[first..]
        .iter()
        .take_while(|person| !person.listens())
        .count();
    &people[first..first + speakers]
}

/// The call's tiles.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub participants: &'a [Participant],
    pub sharing: bool,
    /// Those whose cameras this account doesn't show, by their
    /// [`Participant::person`].
    pub video_off: Option<&'a std::collections::BTreeSet<String>>,
    /// Disable Cameras: while it's on, those whose cameras show anyway;
    /// everyone else's camera is off.
    pub video_on: Option<&'a std::collections::BTreeSet<String>>,
    /// The grid without this account's own tile while it films, and
    /// without those whose camera doesn't show.
    pub hide_own: bool,
    pub hide_unfilmed: bool,
}

impl<'a> Stage<'a> {
    pub fn of(voice: &'a voice::State) -> Self {
        Self {
            participants: on_stage(voice),
            sharing: voice.sharing.is_some(),
            video_off: None,
            video_on: None,
            hide_own: false,
            hide_unfilmed: false,
        }
    }

    /// Those whose streams take tiles of their own: everyone else who
    /// shares, a stream being always its own tile beside its streamer's, as
    /// Discord's.
    pub fn streams(&self) -> impl Iterator<Item = usize> + '_ {
        self.participants
            .iter()
            .enumerate()
            .filter(|(_, person)| person.streaming && !person.local)
            .map(|(index, _)| index)
    }

    /// The tiles before the participants'.
    pub fn before(&self) -> usize {
        usize::from(self.sharing) + self.streams().count()
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.participants.iter().position(|person| person.id == id)
    }

    pub fn slots(&self) -> Vec<Slot> {
        self.sharing
            .then_some(Slot::OwnScreen)
            .into_iter()
            .chain(self.streams().map(Slot::Stream))
            .chain(self.people().into_iter().map(Slot::Person))
            .collect()
    }

    /// The participants with a tile of their own, in order: without those
    /// the grid hides, unless that would leave the stage with none.
    pub fn people(&self) -> Vec<usize> {
        let all = 0..self.participants.len();
        let kept: Vec<usize> = all
            .clone()
            .filter(|index| {
                let person = &self.participants[*index];
                let filmed = self.filmed(person);
                !(self.hide_own && person.local && filmed) && !(self.hide_unfilmed && !filmed)
            })
            .collect();
        if kept.is_empty() && self.before() == 0 {
            all.collect()
        } else {
            kept
        }
    }

    /// The place of participant `index`'s tile, while it has one.
    fn person_slot(&self, index: usize) -> Option<usize> {
        let at = self.people().iter().position(|each| *each == index)?;
        Some(self.before() + at)
    }

    /// Where `focus` is: every stream of another has a tile of its own.
    pub fn slot(&self, focus: &Focus) -> Option<usize> {
        match focus {
            Focus::OwnScreen => self.sharing.then_some(0),
            Focus::Person(id) => self.person_slot(self.index(id)?),
            Focus::Stream(id) => {
                let person = self.index(id)?;
                let stream = self.streams().position(|stream| stream == person)?;
                Some(usize::from(self.sharing) + stream)
            }
        }
    }

    /// What the tile at `slot` shows, to show it large.
    pub fn focus_at(&self, slot: usize) -> Option<Focus> {
        let sharing = usize::from(self.sharing);
        if slot < sharing {
            return Some(Focus::OwnScreen);
        }
        let before = self.before();
        if slot < before {
            let person = self.streams().nth(slot - sharing)?;
            return Some(Focus::Stream(self.participants[person].id.clone()));
        }
        let person = &self.participants[*self.people().get(slot - before)?];
        let id = person.id.clone();
        Some(
            if person.local && person.streaming && person.video.is_none() && self.sharing {
                Focus::OwnScreen
            } else {
                Focus::Person(id)
            },
        )
    }

    /// Without this account's own tile while it films (Show My Own Camera
    /// off), and without those whose camera doesn't show (Show Non-Video
    /// Participants off).
    pub fn hiding(mut self, own: bool, unfilmed: bool) -> Self {
        self.hide_own = own;
        self.hide_unfilmed = unfilmed;
        self
    }

    /// Without the cameras of `people`, as this account turned them off.
    pub fn video_off(mut self, people: &'a std::collections::BTreeSet<String>) -> Self {
        self.video_off = Some(people);
        self
    }

    /// Disable Cameras: only `people`'s cameras show, but this account's own.
    pub fn video_on(mut self, people: &'a std::collections::BTreeSet<String>) -> Self {
        self.video_on = Some(people);
        self
    }

    /// Whether `person`'s camera shows: it's on, and not turned off here.
    pub fn filmed(&self, person: &Participant) -> bool {
        person.video.is_some()
            && !self
                .video_off
                .is_some_and(|people| people.contains(&person.person))
            && (person.local
                || !self
                    .video_on
                    .is_some_and(|people| !people.contains(&person.person)))
    }

    /// The corner shows what's large if it moves, else the stream watched,
    /// this account's own, or someone else's camera.
    pub fn pip(&self, focus: Option<&Focus>, watching: Option<&str>) -> Pip {
        match focus {
            Some(Focus::OwnScreen) if self.sharing => return Pip::Shared,
            Some(Focus::Stream(id)) if watching == Some(id.as_str()) => return Pip::Watched,
            Some(Focus::Person(id)) => {
                if let Some(person) = self.index(id)
                    && self.filmed(&self.participants[person])
                {
                    return Pip::Camera(person);
                }
            }
            _ => {}
        }
        if watching.is_some() {
            Pip::Watched
        } else if self.sharing {
            Pip::Shared
        } else {
            self.participants
                .iter()
                .position(|person| !person.local && self.filmed(person))
                .map_or(Pip::None, Pip::Camera)
        }
    }

    /// The tile the corner shows, which a click on it shows large.
    pub fn pip_slot(&self, pip: Pip, watching: Option<&str>) -> Option<usize> {
        match pip {
            Pip::None => None,
            Pip::Watched => self.slot(&Focus::Stream(watching?.to_owned())),
            Pip::Shared => self.slot(&Focus::OwnScreen),
            Pip::Camera(person) => self.person_slot(person),
        }
    }
}

/// The rows of `others` tiles under what's large, in `span`: a tile's
/// width, how many go to a row, and how tall the rows are together.
pub(super) fn strip(others: usize, span: f32, gap: f32) -> (f32, usize, f32) {
    if others == 0 {
        return (0.0, 1, 0.0);
    }
    let width = ((span - (others as f32 - 1.0) * gap) / others as f32).clamp(160.0, 256.0);
    let columns = ((span + gap) / (width + gap))
        .floor()
        .min(others as f32)
        .max(1.0) as usize;
    let rows = others.div_ceil(columns) as f32;
    (width, columns, rows * width * ASPECT + (rows - 1.0) * gap)
}

/// On whole pixels: a frame made at a tile's size is then copied in one to
/// one, and the tile's round corners take the renderer's fast path.
pub(super) fn whole(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    let (left, top) = (x.round(), y.round());
    Rectangle::new(
        Point::new(left, top),
        Size::new((x + width).round() - left, (y + height).round() - top),
    )
}

/// Where each tile goes on a stage of `size`, by place, with `focused`
/// large and the others in rows beneath it, and how tall the tiles are
/// together. Full screen, the large one fills the stage alone.
pub fn tiles(
    count: usize,
    focused: Option<usize>,
    size: Size,
    full: bool,
) -> (Vec<Rectangle>, f32) {
    if count == 0 {
        return (Vec::new(), size.height);
    }
    let (gap, inset) = if full { (0.0, 0.0) } else { (GAP, INSET) };
    let (width, height) = (size.width, size.height);
    let span = width - 2.0 * inset;
    let focusing = focused.is_some_and(|focused| focused < count);
    // As Phoenix's grid: every tile, streams too, the same 16:9 size, in
    // the columns that make them largest within both the width and the
    // height, filling the stage, centred. Tiles stay at least 160 px wide:
    // more people than fit so scroll, in as many columns as fit.
    let fitted = |columns: usize| {
        let rows = count.div_ceil(columns) as f32;
        let columns = columns as f32;
        ((span - (columns - 1.0) * gap) / columns)
            .min((height - 2.0 * inset - (rows - 1.0) * gap) / rows / ASPECT)
    };
    let fewest = ((span + gap) / (NARROWEST + gap))
        .floor()
        .min(count as f32)
        .max(1.0) as usize;
    // The fewest columns of the largest tiles.
    let best_fit = (1..=count).fold(1, |best, columns| {
        if fitted(columns) > fitted(best) + 0.01 {
            columns
        } else {
            best
        }
    });
    let many_fits = fitted(best_fit) >= NARROWEST;
    let others = count - 1;
    let (strip_width, strip_columns, strip_height) = strip(others, span, gap);
    let under_focus = if full || others == 0 {
        0.0
    } else {
        gap + strip_height
    };
    let focus_width = if full {
        width
    } else {
        span.min((height - 2.0 * inset - under_focus).max(160.0) / ASPECT)
    };
    let focus_height = if full { height } else { focus_width * ASPECT };
    let focus_top = if full {
        0.0
    } else {
        inset.max((height - focus_height - under_focus) / 2.0)
    };
    let columns = if focusing {
        strip_columns
    } else if count <= 4 || many_fits {
        best_fit
    } else {
        fewest
    };
    let tile_width = if focusing {
        strip_width
    } else if count <= 4 {
        fitted(columns).max(160.0)
    } else if many_fits {
        fitted(columns)
    } else {
        (span - (columns as f32 - 1.0) * gap) / columns as f32
    };
    let tile_height = tile_width * ASPECT;
    let placed = if focusing { others } else { count };
    let rows = placed.div_ceil(columns.max(1));
    let grid_height = rows as f32 * tile_height + (rows as f32 - 1.0).max(0.0) * gap;
    let first_row = if focusing {
        focus_top + focus_height + gap
    } else {
        inset.max((height - grid_height) / 2.0)
    };
    let content = if focusing {
        height.max(focus_top + focus_height + under_focus + inset)
    } else {
        height.max(grid_height + 2.0 * inset)
    };
    let rects = (0..count)
        .map(|slot| {
            if focusing && Some(slot) == focused {
                return whole(
                    (width - focus_width) / 2.0,
                    focus_top,
                    focus_width,
                    focus_height,
                );
            }
            // Full screen shows the large one alone.
            if focusing && full {
                return Rectangle::new(Point::new(0.0, height), Size::ZERO);
            }
            let place = if focusing && focused.is_some_and(|focused| slot > focused) {
                slot - 1
            } else {
                slot
            };
            // The last row, when it isn't full, is centred under the others.
            let (row, column) = (place / columns.max(1), place % columns.max(1));
            let in_row = (placed - row * columns.max(1)).min(columns.max(1));
            let row_width = in_row as f32 * (tile_width + gap) - gap;
            let x = (width - row_width) / 2.0 + column as f32 * (tile_width + gap);
            let y = first_row + row as f32 * (tile_height + gap);
            whole(x, y, tile_width, tile_height)
        })
        .collect();
    (rects, content)
}

/// How wide the avatar of a tile `tall` high is, and how far over the
/// tile's middle it's kept, twice: in the middle as Phoenix's, 44% of the
/// tile's height up to 160 px, clear of the name at its foot; on a small
/// tile, where it wouldn't be, smaller and a little higher.
pub(super) fn face(tall: f32) -> (f32, f32) {
    let (side, lift) = if tall < tile::SMALL {
        ((tall * 0.45).min(tall - 60.0), 10.0)
    } else {
        ((tall * 0.44).min(160.0), 0.0)
    };
    (side.max(16.0).round(), lift)
}

/// The pixels a tile of `bounds` shows at in a window of `scale` pixels
/// to the unit, while any of it is in the stage's `height` scrolled
/// `scrolled` down.
pub fn shown_at(bounds: Rectangle, scrolled: f32, height: f32, scale: f32) -> Option<(u32, u32)> {
    let pixels = |side: f32| ((side * scale).round() as u32).max(2);
    let top = bounds.y - scrolled;
    (bounds.width > 0.0 && top < height && top + bounds.height > 0.0)
        .then(|| (pixels(bounds.width), pixels(bounds.height)))
}

/// What's wrong with someone, as their tile notes it: their problem, or
/// a lost connection; nothing while all is well.
pub fn problem(person: &Participant) -> Option<&str> {
    if let Some(problem) = &person.problem {
        Some(problem)
    } else if !person.connected {
        Some(backcord_iced_kit::i18n::tr("Connection lost"))
    } else {
        None
    }
}

/// The light the ring and the lists show them speaking by: of someone
/// unmuted and connected.
pub fn light(person: &Participant) -> Option<&voice::Light> {
    (!person.muted && person.connected).then_some(&person.speaking)
}

/// Fake Mute Detector: someone else heard speaking while they show as
/// muted or deafened, so their client still sends their voice. What's made
/// from it is made again as they speak and stop.
pub fn fake_muted(person: &Participant) -> bool {
    !person.local && person.connected && (person.muted || person.deafened) && person.speaking.told()
}

/// What this account's sharing is doing, in words.
pub fn share_status(voice: &voice::State) -> &'static str {
    match voice.sharing.as_ref().map(|sharing| sharing.phase) {
        Some(SharePhase::Choosing) => backcord_iced_kit::i18n::tr("Choose what to share"),
        Some(SharePhase::Starting) => backcord_iced_kit::i18n::tr("Starting your stream..."),
        Some(SharePhase::Live) => backcord_iced_kit::i18n::tr("Live"),
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tiles_sit_side_by_side_and_one_large_puts_the_other_under_it() {
        let stage = Size::new(1500.0, 800.0);
        let (grid, _) = tiles(2, None, stage, false);
        assert_eq!(grid[0].y, grid[1].y);
        assert!(grid[0].x + grid[0].width <= grid[1].x);
        let (focused, _) = tiles(2, Some(1), stage, false);
        assert!(focused[1].width > focused[0].width);
        assert!(focused[0].y > focused[1].y + focused[1].height);
        let (full, _) = tiles(2, Some(1), stage, true);
        assert_eq!(full[1], Rectangle::new(Point::ORIGIN, stage));
        assert_eq!(shown_at(full[0], 0.0, stage.height, 1.0), None, "alone");
    }

    #[test]
    fn nine_tiles_are_phoenixs_even_grid_of_three_columns() {
        let stage = Size::new(880.0, 640.0);
        let (grid, content) = tiles(9, None, stage, false);
        assert_eq!(content, stage.height, "all in sight");
        let first = grid[0];
        assert!(
            grid.iter()
                .all(|tile| (tile.width - first.width).abs() <= 1.0
                    && (tile.height - first.height).abs() <= 1.0),
            "one size: {grid:?}"
        );
        assert_eq!(grid.iter().filter(|tile| tile.y == first.y).count(), 3);
        assert!((first.height / first.width - ASPECT).abs() < 0.01);
        assert!((grid[1].x - first.x - first.width - GAP).abs() <= 1.0);
        assert!((first.x - INSET).abs() <= 1.0, "as wide as the stage");
        assert!(
            (first.x - (stage.width - grid[2].x - grid[2].width)).abs() <= 1.0,
            "centred"
        );
        // A wide stage puts them side by side, as large as its height
        // lets them.
        let (wide, _) = tiles(4, None, Size::new(1600.0, 400.0), false);
        assert!(wide.iter().all(|tile| tile.y == wide[0].y), "{wide:?}");
    }

    #[test]
    fn a_last_row_that_isnt_full_is_centred() {
        let stage = Size::new(880.0, 640.0);
        let centred = |row: &[Rectangle]| {
            let (first, last) = (row[0], row[row.len() - 1]);
            assert!(row.iter().all(|tile| tile.y == first.y), "one row: {row:?}");
            (first.x - (stage.width - last.x - last.width)).abs() <= 1.0
        };
        let (grid, _) = tiles(8, None, stage, false);
        assert!(centred(&grid[..3]) && centred(&grid[3..6]) && centred(&grid[6..]));
        assert!(grid[6].x > grid[0].x + 1.0, "in from the full rows' edge");
        // Under a large tile, the rest's last row too.
        let (strip, _) = tiles(7, Some(0), stage, false);
        let last: Vec<Rectangle> = strip
            .iter()
            .copied()
            .filter(|tile| tile.y == strip[6].y)
            .collect();
        assert!(centred(&last));
    }

    #[test]
    fn an_avatar_is_in_its_tiles_middle_clear_of_the_name() {
        // As measured on Phoenix's: 80 px in a tile 181 high.
        assert_eq!(face(181.0), (80.0, 0.0));
        assert_eq!(face(900.0), (160.0, 0.0));
        for tall in 160..900 {
            let tall = tall as f32;
            let (side, lift) = face(tall);
            let foot = (tall - lift + side) / 2.0;
            assert!(foot <= tile::chip_top(tall), "{side} in {tall}");
        }
        let (side, _) = face(90.0);
        assert_eq!(side, 30.0, "the smallest tile's");
    }

    #[test]
    fn many_tiles_scroll_and_only_those_in_sight_are_made() {
        let stage = Size::new(600.0, 300.0);
        let (grid, content) = tiles(12, None, stage, false);
        assert!(content > stage.height, "taller than the stage");
        let last = *grid.last().unwrap();
        assert_eq!(shown_at(last, 0.0, stage.height, 1.0), None, "below");
        assert!(shown_at(last, content - stage.height, stage.height, 1.0).is_some());
        assert_eq!(
            shown_at(grid[0], content - stage.height, stage.height, 1.0),
            None,
            "scrolled away"
        );
    }

    #[test]
    fn a_tile_below_the_stage_has_no_frames_made() {
        let below = Rectangle::new(Point::new(0.0, 600.0), Size::new(300.0, 168.0));
        assert_eq!(shown_at(below, 0.0, 598.0, 1.0), None);
        let half = Rectangle::new(Point::new(0.0, 500.0), Size::new(300.4, 168.6));
        assert_eq!(shown_at(half, 0.0, 598.0, 1.0), Some((300, 169)));
        // In the window's pixels: twice as many on a display at 200%.
        assert_eq!(shown_at(half, 0.0, 598.0, 2.0), Some((601, 337)));
    }

    fn person(id: &str, local: bool, streaming: bool, filming: bool) -> Participant {
        Participant {
            id: id.into(),
            user: id.into(),
            person: id.into(),
            local,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: false.into(),
            connected: true,
            problem: None,
            streaming,
            video: filming.then(backcord_core::picture::Feed::new),
            avatar: None,
            decoration: None,
            audience: false,
            requested_to_speak: None,
        }
    }

    #[test]
    fn on_a_stage_heard_from_the_audience_tiles_index_its_speakers() {
        let mut listener = person("me", true, false, false);
        listener.audience = true;
        let mut crowd = person("cy", false, false, false);
        crowd.audience = true;
        let voice = voice::State {
            phase: voice::Phase::Connected,
            participants: vec![
                listener,
                person("ana", false, true, false),
                person("bo", false, false, false),
                crowd,
            ],
            ..voice::State::default()
        };
        let speakers = on_stage(&voice);
        let stage = Stage::of(&voice);
        let named: Vec<&str> = stage
            .slots()
            .into_iter()
            .map(|slot| match slot {
                Slot::OwnScreen => "own",
                Slot::Stream(index) | Slot::Person(index) => speakers[index].id.as_str(),
            })
            .collect();
        assert_eq!(named, ["ana", "ana", "bo"]);
        assert!(on_stage(&voice::State::default()).is_empty());
    }

    #[test]
    fn a_stream_is_always_its_own_tile() {
        let people = [
            person("me", true, true, true),
            person("ana", false, true, false),
            person("bo", false, true, true),
            person("cy", false, false, true),
        ];
        let stage = Stage {
            participants: &people,
            sharing: true,
            video_off: None,
            video_on: None,
            hide_own: false,
            hide_unfilmed: false,
        };
        assert_eq!(stage.streams().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(stage.before(), 3);
        assert_eq!(
            stage.slots(),
            [
                Slot::OwnScreen,
                Slot::Stream(1),
                Slot::Stream(2),
                Slot::Person(0),
                Slot::Person(1),
                Slot::Person(2),
                Slot::Person(3)
            ]
        );
        assert_eq!(stage.slot(&Focus::OwnScreen), Some(0));
        assert_eq!(
            stage.slot(&Focus::Stream("ana".into())),
            Some(1),
            "beside her tile"
        );
        assert_eq!(stage.slot(&Focus::Stream("bo".into())), Some(2));
        assert_eq!(stage.slot(&Focus::Person("ana".into())), Some(4));
        assert_eq!(stage.slot(&Focus::Stream("cy".into())), None);
        assert_eq!(stage.slot(&Focus::Person("cy".into())), Some(6));
        for slot in 0..7 {
            let focus = stage.focus_at(slot).unwrap();
            assert_eq!(stage.slot(&focus), Some(slot), "{focus:?}");
        }
        assert_eq!(stage.focus_at(7), None);
    }

    #[test]
    fn the_corner_shows_what_is_large_or_else_a_stream_or_a_camera() {
        let people = [
            person("me", true, false, true),
            person("ana", false, true, false),
            person("cy", false, false, true),
        ];
        let stage = Stage {
            participants: &people,
            sharing: false,
            video_off: None,
            video_on: None,
            hide_own: false,
            hide_unfilmed: false,
        };
        let cy = Focus::Person("cy".into());
        assert_eq!(stage.pip(Some(&cy), Some("ana")), Pip::Camera(2));
        assert_eq!(stage.pip(None, Some("ana")), Pip::Watched);
        assert_eq!(
            stage.pip_slot(Pip::Watched, Some("ana")),
            Some(0),
            "her stream's tile"
        );
        assert_eq!(
            stage.pip(None, None),
            Pip::Camera(2),
            "not this account's own"
        );
        let sharing = Stage {
            sharing: true,
            ..stage
        };
        assert_eq!(
            sharing.pip(Some(&Focus::OwnScreen), Some("ana")),
            Pip::Shared
        );
        assert_eq!(sharing.pip_slot(Pip::Shared, None), Some(0));
        // A camera this account turned off isn't the corner's.
        let off = std::collections::BTreeSet::from(["cy".to_owned()]);
        let stage = stage.video_off(&off);
        assert!(!stage.filmed(&people[2]));
        assert_eq!(stage.pip(Some(&cy), None), Pip::None);
    }

    #[test]
    fn the_grid_hides_your_own_camera_and_those_without_one() {
        let people = [
            person("me", true, false, true),
            person("ana", false, true, false),
            person("bo", false, false, false),
            person("cy", false, false, true),
        ];
        let all = Stage {
            participants: &people,
            sharing: false,
            video_off: None,
            video_on: None,
            hide_own: false,
            hide_unfilmed: false,
        };
        // Show My Own Camera off: this account's tile goes while it films.
        let own = all.hiding(true, false);
        assert_eq!(own.people(), [1, 2, 3]);
        assert_eq!(own.slot(&Focus::Person("me".into())), None);
        assert_eq!(own.slot(&Focus::Person("cy".into())), Some(3));
        assert_eq!(own.pip_slot(Pip::Camera(3), None), Some(3));
        // Show Non-Video Participants off: only cameras, Ana's stream
        // keeping its own tile.
        let filmed = all.hiding(false, true);
        assert_eq!(
            filmed.slots(),
            [Slot::Stream(1), Slot::Person(0), Slot::Person(3)]
        );
        assert_eq!(filmed.slot(&Focus::Stream("ana".into())), Some(0));
        assert_eq!(filmed.slot(&Focus::Person("bo".into())), None);
        for slot in 0..3 {
            let focus = filmed.focus_at(slot).unwrap();
            assert_eq!(filmed.slot(&focus), Some(slot), "{focus:?}");
        }
        // Both: Cy alone; a camera turned off here counts as none.
        let off = std::collections::BTreeSet::from(["cy".to_owned()]);
        let both = all.hiding(true, true);
        assert_eq!(both.people(), [3]);
        // With nothing left the grid shows everyone rather than nothing.
        let none = [
            person("me", true, false, false),
            person("bo", false, false, false),
        ];
        let empty = Stage {
            participants: &none,
            ..both
        };
        assert_eq!(empty.people(), [0, 1]);
        let alone = both.video_off(&off);
        assert!(alone.people().is_empty());
        assert_eq!(alone.slots(), [Slot::Stream(1)], "Ana's stream stays");
    }
}
