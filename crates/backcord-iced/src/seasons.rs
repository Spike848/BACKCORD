//! Auto Theme Switcher's seasonal looks: a few times of the year, each off
//! until turned on, with something drawn that falls or floats over the
//! window (snow, petals, fireflies, leaves, embers, glitter, all quads made
//! here) and, if chosen, a theme of its own. The theme is turned under the
//! same veil as the day's and the night's, and the one before comes back as
//! the season ends, unless another was chosen meanwhile. All of it is kept
//! in `seasons` in `layout.json`, by the season's key; with none on, nothing
//! looks at the date. See docs/themes.md.

use std::cell::Cell;

use backcord_core::theme as palette;
use backcord_iced_kit::i18n::tr;
use chrono::{Datelike as _, NaiveDate};
use iced::{Color, Element, Point, Rectangle, Size, Task};
use iced_wgpu::swap::Shape;

use crate::{
    app::{App, Message},
    ctx::Ctx,
    form,
    fun::unit,
    layout::Prefs,
    settings::Tweak,
};

/// A day of any year: its month and its day, so they come in order.
pub type Day = (u32, u32);

/// What falls or floats over the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motif {
    Snow,
    Petals,
    Fireflies,
    Leaves,
    Embers,
    Glitter,
}

/// A time of the year that can have a look of its own.
pub struct Season {
    /// What it's kept under.
    pub key: &'static str,
    name: &'static str,
    about: &'static str,
    pub motif: Motif,
    /// Its first and last day until others are written, as `DD/MM`.
    from: &'static str,
    to: &'static str,
}

/// Those there are, in the year's order.
pub static SEASONS: [Season; 6] = [
    Season {
        key: "winter",
        name: "Winter",
        about: "Snow falls over the window.",
        motif: Motif::Snow,
        from: "21/12",
        to: "20/03",
    },
    Season {
        key: "spring",
        name: "Spring",
        about: "Petals drift over the window.",
        motif: Motif::Petals,
        from: "21/03",
        to: "20/06",
    },
    Season {
        key: "summer",
        name: "Summer",
        about: "Fireflies glow over the window.",
        motif: Motif::Fireflies,
        from: "21/06",
        to: "22/09",
    },
    Season {
        key: "autumn",
        name: "Autumn",
        about: "Leaves fall over the window.",
        motif: Motif::Leaves,
        from: "23/09",
        to: "20/12",
    },
    Season {
        key: "halloween",
        name: "Halloween",
        about: "Embers rise over the window.",
        motif: Motif::Embers,
        from: "25/10",
        to: "31/10",
    },
    Season {
        key: "new_year",
        name: "New Year",
        about: "Golden glitter falls over the window.",
        motif: Motif::Glitter,
        from: "31/12",
        to: "01/01",
    },
];

/// The season's theme shown now and the one it took the place of, among the
/// seasons' own keys.
const NOW: &str = "now";
const BEFORE: &str = "before";

thread_local! {
    /// The day the look last followed: another one is looked at again.
    static SEEN: Cell<Day> = const { Cell::new((0, 0)) };
}

/// One of a season's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    On,
    From,
    To,
    Theme,
}

/// What `part` of `season` is kept under in `seasons`.
fn key(season: &Season, part: Part) -> String {
    let part = match part {
        Part::On => return season.key.to_owned(),
        Part::From => "from",
        Part::To => "to",
        Part::Theme => "theme",
    };
    format!("{}:{part}", season.key)
}

fn kept<'p>(prefs: &'p Prefs, season: &Season, part: Part) -> Option<&'p str> {
    prefs.seasons.get(&key(season, part)).map(String::as_str)
}

/// Keeps `text` as `part` of the season at `index`; nothing written has it
/// as it starts: off, on its usual days, in the theme in use.
pub fn keep(prefs: &mut Prefs, index: usize, part: Part, text: String) {
    let Some(season) = SEASONS.get(index) else {
        return;
    };
    if text.is_empty() {
        prefs.seasons.remove(&key(season, part));
    } else {
        prefs.seasons.insert(key(season, part), text);
    }
}

/// Whether `season` was turned on.
fn is_on(prefs: &Prefs, season: &Season) -> bool {
    kept(prefs, season, Part::On).is_some()
}

/// Whether any season can show: one is on, and so is the switcher.
fn any_on(prefs: &Prefs) -> bool {
    !prefs.seasons.is_empty()
        && Tweak::AutoTheme.on(prefs)
        && SEASONS.iter().any(|season| is_on(prefs, season))
}

/// A day written `DD/MM`; none when it's in no year.
fn day(text: &str) -> Option<Day> {
    let (day, month) = text.trim().split_once('/')?;
    let (day, month) = (day.trim().parse().ok()?, month.trim().parse().ok()?);
    // A leap year, which has them all.
    NaiveDate::from_ymd_opt(2024, month, day).map(|_| (month, day))
}

/// The first and the last day of `season`, as chosen; none while one written
/// isn't a day.
fn days(prefs: &Prefs, season: &Season) -> Option<(Day, Day)> {
    let of = |part, starts| day(kept(prefs, season, part).unwrap_or(starts));
    Some((of(Part::From, season.from)?, of(Part::To, season.to)?))
}

/// How many days from `from` to `to`, past the year's end if need be.
fn long((from, to): (Day, Day)) -> u32 {
    let at = |(month, day): Day| {
        NaiveDate::from_ymd_opt(2024, month, day).map_or(0, |date| date.ordinal())
    };
    (at(to) + 366 - at(from)) % 366
}

/// Whether `today` is in `from` to `to`, both in it; a season that ends
/// before it starts goes past the year's end.
fn within((from, to): (Day, Day), today: Day) -> bool {
    if from <= to {
        (from..=to).contains(&today)
    } else {
        today >= from || today <= to
    }
}

/// The season `today` is in, of those on: the shortest, so a few days'
/// feast shows over the season it falls in.
fn at(prefs: &Prefs, today: Day) -> Option<&'static Season> {
    if !any_on(prefs) {
        return None;
    }
    SEASONS
        .iter()
        .filter(|season| is_on(prefs, season))
        .filter_map(|season| Some((season, days(prefs, season)?)))
        .filter(|(_, days)| within(*days, today))
        .min_by_key(|(_, days)| long(*days))
        .map(|(season, _)| season)
}

fn today() -> Day {
    let now = chrono::Local::now();
    (now.month(), now.day())
}

/// What falls over the window today, if anything does.
pub fn motif(prefs: &Prefs) -> Option<Motif> {
    // Asked at every view: the clock only with a season on.
    any_on(prefs)
        .then(|| at(prefs, today()))
        .flatten()
        .map(|season| season.motif)
}

/// Whether a season's theme shows, which the day's and the night's wait for.
pub fn holds(prefs: &Prefs) -> bool {
    prefs.seasons.contains_key(NOW)
}

/// The day the window's clock waits for the end of, while a season is on.
pub fn waits(prefs: &Prefs) -> Option<Day> {
    any_on(prefs).then(|| SEEN.get())
}

/// Whether `seen` is over.
pub fn turned(seen: Day) -> bool {
    today() != seen
}

/// Turns the window to the theme of the season it is, or back to the one
/// before as it ends.
pub fn follow(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if prefs.seasons.is_empty() || app.sysplus.safe {
        return Task::none();
    }
    let today = today();
    SEEN.set(today);
    // A day still being written turns nothing.
    let unwritten = |season: &Season| is_on(prefs, season) && days(prefs, season).is_none();
    if any_on(prefs) && SEASONS.iter().any(unwritten) {
        return Task::none();
    }
    let wanted = at(prefs, today)
        .and_then(|season| kept(prefs, season, Part::Theme))
        .filter(|id| app.themes.has(id))
        .map(str::to_owned);
    if prefs.seasons.get(NOW) == wanted.as_ref() {
        return Task::none();
    }
    // One chosen by hand meanwhile stays, and is what comes back.
    let shows = prefs
        .seasons
        .get(NOW)
        .is_some_and(|now| now == app.themes.chosen_id());
    let before = prefs.seasons.get(BEFORE).filter(|_| shows).cloned();
    let seasons = &mut app.layout.prefs.seasons;
    seasons.remove(NOW);
    seasons.remove(BEFORE);
    let turn = match wanted {
        Some(id) => {
            let before = before.unwrap_or_else(|| app.themes.chosen_id().to_owned());
            seasons.insert(NOW.to_owned(), id.clone());
            seasons.insert(BEFORE.to_owned(), before);
            Some(id)
        }
        // The day's or the night's, if they turn too.
        None => shows
            .then(|| {
                let minute = backcord_core::clock::local_minute();
                crate::settings::auto_theme(&app.layout.prefs, minute)
                    .map(str::to_owned)
                    .or(before)
            })
            .flatten(),
    };
    crate::layout::store(app.client.root(), "seasons", &app.layout.prefs.seasons);
    match turn {
        Some(id) if id != app.themes.chosen_id() => app.turn_theme_softly(&id),
        _ => Task::none(),
    }
}

/// The seasons in Auto Theme Switcher's dialog, each with its switch, its
/// days and its theme; `set` keeps a part of one, `drop` opens the themes
/// of one and `open` is whose are.
pub fn options<'a>(
    cx: Ctx<'a>,
    open: Option<usize>,
    drop: impl Fn(usize) -> Message,
    set: impl Fn(usize, Part, String) -> Message + Copy + 'a,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let mut themes = vec![(String::new(), tr("The theme I use").to_owned())];
    themes.extend(
        palette::BUILT_IN
            .iter()
            .map(|built_in| (built_in.id.to_owned(), built_in.name.to_owned())),
    );
    themes.extend(
        cx.themes
            .custom
            .iter()
            .map(|custom| (custom.id.clone(), custom.name.clone())),
    );
    let mut options = vec![
        form::heading(theme, tr("SEASONAL LOOKS")),
        form::note(
            theme,
            tr(
                "They come and go by the date while this plugin is on. Where two meet, the shorter one shows.",
            ),
        ),
    ];
    for (index, season) in SEASONS.iter().enumerate() {
        let on = is_on(prefs, season);
        let next = if on { String::new() } else { "1".to_owned() };
        options.push(
            form::switch(tr(season.name), on, Some(set(index, Part::On, next)))
                .description(tr(season.about))
                .view(cx.look),
        );
        if !on {
            continue;
        }
        let date = |part: Part, label: &'static str, starts: &'static str| {
            let written = kept(prefs, season, part).unwrap_or_default();
            form::group([
                form::note(theme, tr(label)),
                form::field(theme, key(season, part), starts, written)
                    .padding([8.0, 10.0])
                    .on_input(move |typed| set(index, part, typed))
                    .into(),
            ])
        };
        options.push(form::halves(
            date(Part::From, "First day", season.from),
            date(Part::To, "Last day", season.to),
        ));
        if days(prefs, season).is_none() {
            options.push(form::error(theme, tr("Write each day as DD/MM, such as 25/12.")).into());
        }
        let own = kept(prefs, season, Part::Theme).unwrap_or_default();
        let ids: Vec<String> = themes.iter().map(|(id, _)| id.clone()).collect();
        options.push(form::group([
            form::note(theme, tr("Theme")),
            form::dropdown(
                themes.iter().map(|(_, name)| name.clone()).collect(),
                Some(ids.iter().position(|id| id == own).unwrap_or(0)),
                open == Some(index),
                drop(index),
                move |at| set(index, Part::Theme, ids.get(at).cloned().unwrap_or_default()),
            )
            .view(cx.look),
        ]));
    }
    options
}

impl Motif {
    /// How many there are of it over a window.
    fn count(self) -> usize {
        match self {
            // Snowfall's own flakes (`fun.rs`).
            Motif::Snow => 0,
            Motif::Petals => 36,
            Motif::Fireflies => 24,
            Motif::Leaves => 30,
            Motif::Embers => 40,
            Motif::Glitter => 60,
        }
    }

    /// Its pieces over `bounds`, `seconds` in, on a `dark` theme or a light
    /// one: always as many, so each frame takes the last one's place.
    pub fn shapes(self, bounds: Rectangle, seconds: f64, dark: bool) -> Vec<Shape> {
        (0..self.count())
            .flat_map(|n| self.piece(n, bounds, seconds, dark))
            .collect()
    }

    fn piece(self, n: usize, bounds: Rectangle, seconds: f64, dark: bool) -> Vec<Shape> {
        let size = bounds.size();
        let part = |salt: u32| unit(n, salt);
        // How far round something goes that turns `speed` radians a second.
        let round = |speed: f32, salt: u32| {
            (seconds * f64::from(speed) + f64::from(part(salt)) * std::f64::consts::TAU).sin()
                as f32
        };
        let quad = |at: Point, wide: Size, corners: [f32; 4], ink: Color| {
            Shape::Quad(
                iced::advanced::renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(
                            bounds.x + at.x - wide.width / 2.0,
                            bounds.y + at.y - wide.height / 2.0,
                        ),
                        wide,
                    ),
                    border: iced::Border::default().rounded(crate::style::corners(corners)),
                    // Between the pixels too, or a slow one goes in steps.
                    snap: false,
                    ..Default::default()
                },
                ink.into(),
            )
        };
        let ink = |rgb: [u8; 3], a: f32| Color::from_rgba8(rgb[0], rgb[1], rgb[2], a);
        match self {
            Motif::Snow => Vec::new(),
            Motif::Petals => {
                let long = 6.0 + part(1) * 5.0;
                let at = fallen(
                    n,
                    seconds,
                    size,
                    16.0 + part(2) * 16.0,
                    34.0 * round(0.5, 3),
                );
                // Turning as it falls: seen flat, then nearly on its edge.
                let turn = 0.35 + 0.65 * round(1.1 + part(4), 5).abs();
                let rgb = match (dark, n.is_multiple_of(2)) {
                    (true, true) => [0xf7, 0xb9, 0xd0],
                    (true, false) => [0xfb, 0xd9, 0xe5],
                    (false, true) => [0xe2, 0x86, 0xab],
                    (false, false) => [0xee, 0xa6, 0xc2],
                };
                let wide = Size::new(long * turn, long * 0.8);
                vec![quad(at, wide, [long, 1.0, long, 1.0], ink(rgb, 0.75))]
            }
            Motif::Leaves => {
                let long = 9.0 + part(1) * 7.0;
                let at = fallen(
                    n,
                    seconds,
                    size,
                    26.0 + part(2) * 22.0,
                    46.0 * round(0.6, 3),
                );
                let spin = round(1.3 + part(4), 5);
                let turn = 0.3 + 0.7 * spin.abs();
                let rgb = [
                    [0xd9, 0x7b, 0x2b],
                    [0xc9, 0x9a, 0x2e],
                    [0x9c, 0x62, 0x34],
                    [0xe0, 0xa0, 0x3e],
                ][n % 4];
                let corners = if spin > 0.0 {
                    [long, 1.0, long, 1.0]
                } else {
                    [1.0, long, 1.0, long]
                };
                let wide = Size::new(long * turn, long * 0.72);
                vec![quad(at, wide, corners, ink(rgb, 0.8))]
            }
            Motif::Fireflies => {
                let at = Point::new(
                    part(1) * size.width + 60.0 * round(0.11 + part(2) * 0.12, 3),
                    part(4) * size.height + 44.0 * round(0.13 + part(5) * 0.14, 6),
                );
                let glow = round(0.7 + part(7) * 0.6, 8).max(0.0);
                let rgb = if dark {
                    [0xee, 0xf0, 0x8c]
                } else {
                    [0xc7, 0x93, 0x1e]
                };
                let one = |radius: f32, a: f32| {
                    let wide = Size::new(radius * 2.0, radius * 2.0);
                    quad(at, wide, [radius; 4], ink(rgb, a * glow))
                };
                vec![one(7.0, 0.12), one(3.6, 0.22), one(1.5, 0.95)]
            }
            Motif::Embers => {
                let radius = 1.0 + part(1) * 1.8;
                let fallen = fallen(
                    n,
                    seconds,
                    size,
                    24.0 + part(2) * 34.0,
                    20.0 * round(0.9, 3),
                );
                // Up from the foot, going out on the way.
                let at = Point::new(fallen.x, size.height - fallen.y);
                let left = (at.y / size.height.max(1.0)).clamp(0.0, 1.0);
                let flicker = 0.7 + 0.3 * round(5.0 + part(4) * 3.0, 5);
                let rgb = if n.is_multiple_of(3) {
                    [0xa8, 0x6c, 0xe8]
                } else {
                    [0xff, 0x9a, 0x2e]
                };
                let wide = Size::new(radius * 2.0, radius * 2.0);
                vec![quad(at, wide, [radius; 4], ink(rgb, 0.9 * left * flicker))]
            }
            Motif::Glitter => {
                let radius = 0.8 + part(1) * 1.6;
                let at = fallen(
                    n,
                    seconds,
                    size,
                    14.0 + part(2) * 20.0,
                    10.0 * round(0.7, 3),
                );
                let shine = 0.25 + 0.75 * round(2.0 + part(4) * 2.5, 5).max(0.0);
                let rgb = match (dark, n.is_multiple_of(3)) {
                    (true, true) => [0xff, 0xf3, 0xcf],
                    (true, false) => [0xf5, 0xcb, 0x5c],
                    (false, _) => [0xc2, 0x8f, 0x1c],
                };
                let wide = Size::new(radius * 2.0, radius * 2.0);
                vec![quad(at, wide, [radius; 4], ink(rgb, 0.9 * shine))]
            }
        }
    }
}

/// Where piece `n` is, falling `speed` pixels a second in a window `size`
/// large and `sway` off its line. Exact however long it has fallen, as
/// Snowfall's (`fun::flake`).
fn fallen(n: usize, seconds: f64, size: Size, speed: f32, sway: f32) -> Point {
    const PAST: f32 = 20.0;
    let height = size.height + PAST * 2.0;
    let start = f64::from(unit(n, 11) * height);
    let down = (start + seconds * f64::from(speed)) % f64::from(height);
    Point::new(unit(n, 12) * size.width + sway, down as f32 - PAST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(key: &str) -> usize {
        SEASONS
            .iter()
            .position(|season| season.key == key)
            .expect("a season")
    }

    fn with(on: &[&str]) -> Prefs {
        let mut prefs = Prefs {
            auto_theme: Some(true),
            ..Prefs::default()
        };
        for key in on {
            keep(&mut prefs, index(key), Part::On, "1".into());
        }
        prefs
    }

    fn found(prefs: &Prefs, today: Day) -> Option<&'static str> {
        at(prefs, today).map(|season| season.key)
    }

    #[test]
    fn no_season_shows_until_its_turned_on_with_the_switcher() {
        let mut prefs = Prefs::default();
        for month in 1..=12 {
            assert_eq!(found(&prefs, (month, 1)), None);
        }
        assert_eq!(waits(&prefs), None, "nothing looks at the clock");
        keep(&mut prefs, index("winter"), Part::On, "1".into());
        assert_eq!(found(&prefs, (1, 10)), None, "the switcher is off");
        assert_eq!(waits(&prefs), None);
        prefs.auto_theme = Some(true);
        assert_eq!(found(&prefs, (1, 10)), Some("winter"));
        assert!(waits(&prefs).is_some());
    }

    #[test]
    fn a_season_goes_past_the_years_end_and_has_its_first_and_last_day() {
        let prefs = with(&["winter"]);
        for (today, shows) in [
            ((12, 20), false),
            ((12, 21), true),
            ((12, 31), true),
            ((1, 1), true),
            ((3, 20), true),
            ((3, 21), false),
            ((7, 1), false),
        ] {
            assert_eq!(found(&prefs, today).is_some(), shows, "{today:?}");
        }
    }

    #[test]
    fn the_shorter_of_two_shows() {
        let prefs = with(&["winter", "autumn", "halloween", "new_year"]);
        assert_eq!(found(&prefs, (10, 24)), Some("autumn"));
        assert_eq!(found(&prefs, (10, 31)), Some("halloween"));
        assert_eq!(found(&prefs, (12, 31)), Some("new_year"));
        assert_eq!(found(&prefs, (1, 2)), Some("winter"));
    }

    #[test]
    fn days_are_the_persons_own_and_one_that_isnt_a_day_shows_nothing() {
        let mut prefs = with(&["summer"]);
        let summer = index("summer");
        keep(&mut prefs, summer, Part::From, "1/8".into());
        keep(&mut prefs, summer, Part::To, " 15 / 08 ".into());
        assert_eq!(found(&prefs, (7, 31)), None);
        assert_eq!(found(&prefs, (8, 15)), Some("summer"));
        for wrong in ["31/02", "8", "15/13", "Aug"] {
            keep(&mut prefs, summer, Part::To, wrong.into());
            assert_eq!(found(&prefs, (8, 15)), None, "{wrong}");
        }
        // Emptied, the days are the usual ones.
        keep(&mut prefs, summer, Part::From, String::new());
        keep(&mut prefs, summer, Part::To, String::new());
        assert_eq!(found(&prefs, (7, 1)), Some("summer"));
        assert_eq!(day("29/02"), Some((2, 29)), "in the years that have it");
    }

    #[test]
    fn what_falls_is_always_as_many_and_stays_over_the_window() {
        let bounds = Rectangle::new(Point::new(5.0, 7.0), Size::new(800.0, 600.0));
        for season in &SEASONS {
            let motif = season.motif;
            let count = motif.shapes(bounds, 0.0, true).len();
            assert_eq!(count == 0, motif == Motif::Snow, "{motif:?}");
            // A month in too.
            for seconds in [0.5, 7.0, 2_592_000.0] {
                let shapes = motif.shapes(bounds, seconds, false);
                assert_eq!(shapes.len(), count, "{motif:?}");
                for shape in shapes {
                    let Shape::Quad(quad, _) = shape else {
                        panic!("{motif:?} draws quads alone");
                    };
                    let around = bounds.expand(80.0);
                    assert!(around.contains(quad.bounds.center()), "{motif:?}");
                    assert!(quad.bounds.width > 0.0 && quad.bounds.width < 20.0);
                }
            }
        }
    }
}
