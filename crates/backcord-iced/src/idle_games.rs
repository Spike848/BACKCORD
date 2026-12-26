//! Idle Games (`settings/pages/fun_extras_page.rs`): a garden whose plants
//! grow by the clock, relaxed fishing whose catches fill a collection, an
//! aquarium where they swim and a fireplace that burns the logs it's
//! given. All of it is kept in `fun_extras-idle.json` in the data folder, written
//! as it changes; time passes for it while BACKCORD is closed.

use std::{collections::BTreeMap, path::Path, time::Instant};

use backcord_core::backcord_discord::kept_file;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Length, Point, Rectangle, Size, Theme as IcedTheme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    widget::{column, container, row, text},
    window,
};
use serde::{Deserialize, Serialize};

use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Ctx,
    fonts::BOLD,
    fun_extras::Event,
    widgets::parts::{self, Painted},
};

type Renderer = iced::Renderer;

/// Where it's kept, in the data folder.
pub const FILE: &str = "mr3-idle.json";
/// The garden's plots.
pub const PLOTS: usize = 6;
const MINUTE: u64 = 60_000;
/// The longest a fish takes to bite, and the shortest.
const BITE_LEAST: u64 = 4_000;
const BITE_MOST: u64 = 30_000;
/// What a log adds to the fire, and the most it holds.
const LOG: u64 = 20 * MINUTE;
const FIRE_MOST: u64 = 180 * MINUTE;

/// A plant: its key, name, how long it takes to grow, what its seed costs
/// and what it sells for.
pub struct Plant {
    pub key: &'static str,
    pub name: &'static str,
    pub grows: u64,
    pub costs: u64,
    pub sells: u64,
    pub colour: u32,
}

pub const PLANTS: [Plant; 5] = [
    Plant {
        key: "sunflower",
        name: "Sunflower",
        grows: 5 * MINUTE,
        costs: 0,
        sells: 2,
        colour: 0xf5c518,
    },
    Plant {
        key: "tulip",
        name: "Tulip",
        grows: 20 * MINUTE,
        costs: 2,
        sells: 6,
        colour: 0xe84a6f,
    },
    Plant {
        key: "cactus",
        name: "Cactus",
        grows: 60 * MINUTE,
        costs: 5,
        sells: 15,
        colour: 0x4caf50,
    },
    Plant {
        key: "pumpkin",
        name: "Pumpkin",
        grows: 240 * MINUTE,
        costs: 12,
        sells: 45,
        colour: 0xf57c00,
    },
    Plant {
        key: "bonsai",
        name: "Bonsai",
        grows: 720 * MINUTE,
        costs: 30,
        sells: 130,
        colour: 0x2e7d32,
    },
];

pub fn plant(key: &str) -> Option<&'static Plant> {
    PLANTS.iter().find(|plant| plant.key == key)
}

/// A fish: its key, name, how often it bites against the others, colour
/// and size.
#[derive(Debug, PartialEq)]
pub struct Fish {
    pub key: &'static str,
    pub name: &'static str,
    pub weight: u32,
    pub colour: u32,
    pub size: f32,
}

pub const FISH: [Fish; 12] = [
    Fish {
        key: "minnow",
        name: "Minnow",
        weight: 300,
        colour: 0x9fb8c8,
        size: 0.6,
    },
    Fish {
        key: "goldfish",
        name: "Goldfish",
        weight: 200,
        colour: 0xf39c12,
        size: 0.7,
    },
    Fish {
        key: "perch",
        name: "Perch",
        weight: 160,
        colour: 0x7cb342,
        size: 0.85,
    },
    Fish {
        key: "carp",
        name: "Carp",
        weight: 120,
        colour: 0xb08d57,
        size: 1.0,
    },
    Fish {
        key: "trout",
        name: "Rainbow Trout",
        weight: 90,
        colour: 0xe57399,
        size: 0.95,
    },
    Fish {
        key: "pike",
        name: "Pike",
        weight: 60,
        colour: 0x558b2f,
        size: 1.2,
    },
    Fish {
        key: "catfish",
        name: "Catfish",
        weight: 50,
        colour: 0x6d5d4b,
        size: 1.15,
    },
    Fish {
        key: "salmon",
        name: "Salmon",
        weight: 40,
        colour: 0xff7f50,
        size: 1.1,
    },
    Fish {
        key: "koi",
        name: "Koi",
        weight: 30,
        colour: 0xff5722,
        size: 1.0,
    },
    Fish {
        key: "puffer",
        name: "Pufferfish",
        weight: 20,
        colour: 0xe6d36a,
        size: 0.8,
    },
    Fish {
        key: "swordfish",
        name: "Swordfish",
        weight: 15,
        colour: 0x3f6fb5,
        size: 1.4,
    },
    Fish {
        key: "golden_koi",
        name: "Golden Koi",
        weight: 5,
        colour: 0xffd700,
        size: 1.1,
    },
];

/// A plot planted: what, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plot {
    pub plant: String,
    pub planted: u64,
}

/// The line in the water: when it went in, and when a fish bites.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cast {
    pub at: u64,
    pub bite: u64,
}

/// Everything kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub plots: Vec<Option<Plot>>,
    pub coins: u64,
    pub harvested: u64,
    /// The fish caught, by kind.
    pub caught: BTreeMap<String, u32>,
    pub cast: Option<Cast>,
    /// When the fire goes out, in Unix milliseconds.
    pub fire_until: u64,
    /// The dice's state.
    pub dice: u64,
}

/// What reeling in found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reel {
    /// Nothing cast.
    Idle,
    /// Not yet bitten: the line stays in.
    Waiting,
    Caught(&'static Fish),
}

impl Progress {
    /// Read from `root`'s file; a new one when there's none, or when it's
    /// broken, which is set aside.
    pub fn read(root: &Path) -> Self {
        let mut progress: Self = kept_file::read(&root.join(FILE));
        progress.plots.resize(PLOTS, None);
        seen_now(root, &progress);
        progress
    }

    /// Writes it to `root`'s file, unless that one couldn't be read; off the
    /// window's thread, but for the tests'.
    pub fn keep(&self, root: &Path) {
        seen_now(root, self);
        match serde_json::to_vec(self) {
            Ok(bytes) => {
                let file = root.join(FILE);
                let kept = if cfg!(test) {
                    kept_file::write(&file, bytes)
                } else {
                    kept_file::write_soon(&file, bytes)
                };
                if let Err(error) = kept {
                    tracing::warn!(%error, "Idle Games: could not keep the progress");
                }
            }
            Err(error) => tracing::warn!(%error, "Idle Games: could not write the progress"),
        }
    }

    /// Takes out what only a clock put back leaves ahead of `now`: a fish
    /// that would bite in a year, a plant not planted yet, a fire that
    /// holds more than it can. Whether there was any.
    pub fn settle(&mut self, now: u64) -> bool {
        let mut settled = false;
        let mut at_most = |kept: &mut u64, most: u64| {
            if *kept > most {
                *kept = most;
                settled = true;
            }
        };
        if let Some(cast) = &mut self.cast {
            at_most(&mut cast.at, now);
            at_most(&mut cast.bite, now + BITE_MOST);
        }
        for plot in self.plots.iter_mut().flatten() {
            at_most(&mut plot.planted, now);
        }
        at_most(&mut self.fire_until, now + FIRE_MOST);
        settled
    }

    /// The next number from the dice, below `below`.
    fn roll(&mut self, below: u64, now: u64) -> u64 {
        if self.dice == 0 {
            self.dice = now | 1;
        }
        // xorshift64
        let mut x = self.dice;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.dice = x;
        x % below.max(1)
    }

    /// How far plot `index` has grown, from 0 to 1.
    pub fn grown(&self, index: usize, now: u64) -> Option<f32> {
        let plot = self.plots.get(index)?.as_ref()?;
        let plant = plant(&plot.plant)?;
        let took = now.saturating_sub(plot.planted) as f32;
        Some((took / plant.grows as f32).clamp(0.0, 1.0))
    }

    /// Plants `key` in an empty plot, if its seed can be paid for.
    pub fn sow(&mut self, index: usize, key: &str, now: u64) -> bool {
        let Some(plant) = plant(key) else {
            return false;
        };
        let Some(slot) = self.plots.get_mut(index) else {
            return false;
        };
        if slot.is_some() || self.coins < plant.costs {
            return false;
        }
        self.coins -= plant.costs;
        *slot = Some(Plot {
            plant: key.to_owned(),
            planted: now,
        });
        true
    }

    /// Picks plot `index` if it's grown: what it sold for.
    pub fn harvest(&mut self, index: usize, now: u64) -> Option<u64> {
        if self.grown(index, now)? < 1.0 {
            return None;
        }
        let plot = self.plots.get_mut(index)?.take()?;
        let sells = plant(&plot.plant)?.sells;
        self.coins += sells;
        self.harvested += 1;
        Some(sells)
    }

    /// Picks every grown plot: what they sold for.
    pub fn harvest_all(&mut self, now: u64) -> u64 {
        (0..self.plots.len())
            .filter_map(|index| self.harvest(index, now))
            .sum()
    }

    /// Puts the line in, unless it's in.
    pub fn cast(&mut self, now: u64) {
        if self.cast.is_none() {
            let bite = now + BITE_LEAST + self.roll(BITE_MOST - BITE_LEAST, now);
            self.cast = Some(Cast { at: now, bite });
        }
    }

    /// Whether a fish is on the line.
    pub fn biting(&self, now: u64) -> bool {
        self.cast.is_some_and(|cast| now >= cast.bite)
    }

    /// Reels in: a fish once one bit, chosen by how often each bites.
    pub fn reel(&mut self, now: u64) -> Reel {
        let Some(cast) = self.cast else {
            return Reel::Idle;
        };
        if now < cast.bite {
            return Reel::Waiting;
        }
        self.cast = None;
        let total: u64 = FISH.iter().map(|fish| u64::from(fish.weight)).sum();
        let mut pick = self.roll(total, now);
        let mut caught = &FISH[0];
        for fish in &FISH {
            let weight = u64::from(fish.weight);
            if pick < weight {
                caught = fish;
                break;
            }
            pick -= weight;
        }
        *self.caught.entry(caught.key.to_owned()).or_default() += 1;
        Reel::Caught(caught)
    }

    /// Adds a log to the fire.
    pub fn add_log(&mut self, now: u64) {
        self.fire_until = (self.fire_until.max(now) + LOG).min(now + FIRE_MOST);
    }

    /// How strong the fire burns, from 0 (embers) to 1.
    pub fn fire(&self, now: u64) -> f32 {
        let left = self.fire_until.saturating_sub(now) as f32;
        if left <= 0.0 {
            return 0.0;
        }
        (0.25 + left / (60 * MINUTE) as f32).min(1.0)
    }

    /// The kinds caught, of all there are.
    pub fn kinds(&self) -> usize {
        self.caught.values().filter(|count| **count > 0).count()
    }
}

/// The data folder, as the window first said it.
static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The progress last read or kept, by its data folder: what the dialog's
/// summary shows, read from the file only when there's none. The window
/// has one folder; the tests, side by side, each have their own, which
/// don't push each other's out.
static SEEN: std::sync::Mutex<Option<std::collections::HashMap<std::path::PathBuf, Progress>>> =
    std::sync::Mutex::new(None);

/// Notes `progress` as the one of `root`'s file.
fn seen_now(root: &Path, progress: &Progress) {
    let mut seen = SEEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = seen.get_or_insert_with(std::collections::HashMap::new);
    match seen.get_mut(root) {
        Some(kept) => kept.clone_from(progress),
        None => {
            seen.insert(root.to_owned(), progress.clone());
        }
    }
}

/// `with` the progress of `root`'s file, as last read or kept.
fn seen<R>(root: &Path, with: impl FnOnce(&Progress) -> R) -> R {
    {
        let seen = SEEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(progress) = seen.as_ref().and_then(|seen| seen.get(root)) {
            return with(progress);
        }
    }
    // Read once, which notes it.
    with(&Progress::read(root))
}

/// Tells where the data folder is, for [`summary`].
pub fn set_root(root: &Path) {
    ROOT.get_or_init(|| root.to_owned());
}

/// What the plug-in's dialog says of the progress.
pub fn summary() -> String {
    let Some(root) = ROOT.get() else {
        return String::new();
    };
    seen(root, |progress| {
        let now = backcord_core::clock::now_ms();
        let growing = progress.plots.iter().flatten().count();
        let ready = (0..PLOTS)
            .filter(|index| progress.grown(*index, now) == Some(1.0))
            .count();
        t(format!(
            "{} coins, {growing} plants growing ({ready} ready), {} of {} fish caught",
            progress.coins,
            progress.kinds(),
            FISH.len()
        ))
    })
}

/// The game shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Garden,
    Fishing,
    Aquarium,
    Fireplace,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Garden, Tab::Fishing, Tab::Aquarium, Tab::Fireplace];

    fn name(self) -> &'static str {
        match self {
            Tab::Garden => "Garden",
            Tab::Fishing => "Fishing",
            Tab::Aquarium => "Aquarium",
            Tab::Fireplace => "Fireplace",
        }
    }
}

fn hex(colour: u32) -> Color {
    crate::style::hex(colour)
}

fn minutes(ms: u64) -> String {
    let minutes = ms.div_ceil(MINUTE);
    if minutes >= 60 {
        t(format!("{} h {} min", minutes / 60, minutes % 60))
    } else {
        t(format!("{minutes} min"))
    }
}

/// The dialog's games.
pub fn view<'a>(
    ctx: Ctx<'a>,
    progress: &'a Progress,
    tab: Tab,
    said: &'a str,
) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let now = backcord_core::clock::now_ms();
    let message = |event: Event| Message::FunExtras(event);
    let mut tabs = row![].spacing(8);
    for each in Tab::ALL {
        tabs = tabs.push(action(
            theme,
            tr(each.name()),
            if each == tab {
                Kind::Primary
            } else {
                Kind::Plain
            },
            Some(message(Event::IdleTab(each))),
        ));
    }
    let mut body: Vec<Element<'a, Message>> = vec![tabs.into()];
    let small = |words: String| -> Element<'a, Message> {
        text(words).size(13).color(theme.secondary).into()
    };
    match tab {
        Tab::Garden => {
            body.push(small(t(format!(
                "Coins: {}   Harvested: {}",
                progress.coins, progress.harvested
            ))));
            let mut grid = column![].spacing(8);
            for line in 0..PLOTS / 3 {
                let mut cells = row![].spacing(8);
                for index in line * 3..line * 3 + 3 {
                    cells = cells.push(plot_view(ctx, progress, index, now));
                }
                grid = grid.push(cells);
            }
            body.push(grid.into());
            body.push(
                action(
                    theme,
                    tr("Harvest All"),
                    Kind::Primary,
                    Some(message(Event::HarvestAll)),
                )
                .into(),
            );
        }
        Tab::Fishing => {
            let biting = progress.biting(now);
            body.push(scene(
                Scenery::Pond {
                    cast: progress.cast.is_some(),
                    biting,
                },
                ctx.plays,
            ));
            let (words, button) = match progress.cast {
                None => (
                    tr("The line is out of the water."),
                    (tr("Cast"), Event::Cast),
                ),
                Some(_) if biting => (tr("A fish is biting!"), (tr("Reel In"), Event::Reel)),
                Some(_) => (tr("Waiting for a bite…"), (tr("Reel In"), Event::Reel)),
            };
            body.push(
                row![
                    text(words).size(15).width(Length::Fill),
                    action(theme, button.0, Kind::Primary, Some(message(button.1)))
                ]
                .align_y(Alignment::Center)
                .into(),
            );
            body.push(
                text(t(format!(
                    "COLLECTION: {} OF {}",
                    progress.kinds(),
                    FISH.len()
                )))
                .size(12)
                .font(BOLD)
                .color(theme.secondary)
                .into(),
            );
            let mut list = column![].spacing(4);
            for fish in &FISH {
                let count = progress.caught.get(fish.key).copied().unwrap_or(0);
                list = list.push(
                    row![
                        container(text(""))
                            .width(10)
                            .height(10)
                            .style(move |_| container::Style {
                                background: Some(if count > 0 {
                                    hex(fish.colour).into()
                                } else {
                                    Color::from_rgba(0.5, 0.5, 0.5, 0.3).into()
                                }),
                                border: iced::Border::default().rounded(5.0),
                                ..Default::default()
                            }),
                        text(if count > 0 { tr(fish.name) } else { "???" })
                            .size(14)
                            .width(Length::Fill),
                        text(if count > 0 {
                            format!("× {count}")
                        } else {
                            String::new()
                        })
                        .size(13)
                        .color(theme.secondary),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
            body.push(
                container(crate::widgets::scroll_view(list))
                    .max_height(220)
                    .into(),
            );
        }
        Tab::Aquarium => {
            let swimming: Vec<(Color, f32)> = FISH
                .iter()
                .filter(|fish| progress.caught.get(fish.key).copied().unwrap_or(0) > 0)
                .flat_map(|fish| {
                    let count = progress.caught.get(fish.key).copied().unwrap_or(0);
                    std::iter::repeat_n((hex(fish.colour), fish.size), count.min(3) as usize)
                })
                .take(24)
                .collect();
            if swimming.is_empty() {
                body.push(small(
                    tr("The aquarium is empty: the fish you catch swim here.").to_owned(),
                ));
            }
            body.push(scene(Scenery::Tank(swimming), ctx.plays));
        }
        Tab::Fireplace => {
            let strength = progress.fire(now);
            body.push(scene(Scenery::Fire(strength), ctx.plays));
            let left = progress.fire_until.saturating_sub(now);
            body.push(
                row![
                    text(if left > 0 {
                        t(format!("It burns for {} more.", minutes(left)))
                    } else {
                        tr("Only embers are left.").to_owned()
                    })
                    .size(15)
                    .width(Length::Fill),
                    action(
                        theme,
                        tr("Add a Log"),
                        Kind::Primary,
                        Some(message(Event::AddLog)),
                    )
                ]
                .align_y(Alignment::Center)
                .into(),
            );
        }
    }
    if !said.is_empty() {
        body.push(small(said.to_owned()));
    }
    body
}

fn plot_view<'a>(
    ctx: Ctx<'a>,
    progress: &'a Progress,
    index: usize,
    now: u64,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut cell = column![].spacing(6).padding(10).width(Length::Fill);
    match progress.plots.get(index).cloned().flatten() {
        Some(plot) => {
            let grown = progress.grown(index, now).unwrap_or(0.0);
            let plant = plant(&plot.plant);
            let name = plant.map_or("?", |plant| plant.name);
            let colour = plant.map_or(theme.accent, |plant| hex(plant.colour));
            cell = cell.push(scene(Scenery::Sprout { grown, colour }, false));
            cell = cell.push(text(tr(name)).size(14).font(BOLD));
            if grown >= 1.0 {
                cell = cell.push(action(
                    theme,
                    tr("Harvest"),
                    Kind::Primary,
                    Some(Message::FunExtras(Event::Harvest(index))),
                ));
            } else {
                let left =
                    plant.map_or(0, |plant| (plot.planted + plant.grows).saturating_sub(now));
                cell = cell.push(
                    text(t(format!(
                        "{}% · {}",
                        (grown * 100.0) as u32,
                        minutes(left)
                    )))
                    .size(12)
                    .color(theme.secondary),
                );
            }
        }
        None => {
            cell = cell.push(text(tr("Empty plot")).size(13).color(theme.secondary));
            let mut seeds = column![].spacing(4);
            for plant in &PLANTS {
                let label = if plant.costs == 0 {
                    t(format!("{} (free)", tr(plant.name)))
                } else {
                    t(format!("{} ({} coins)", tr(plant.name), plant.costs))
                };
                seeds = seeds.push(action(
                    theme,
                    label,
                    Kind::Plain,
                    (progress.coins >= plant.costs)
                        .then_some(Message::FunExtras(Event::Plant(index, plant.key))),
                ));
            }
            cell = cell.push(seeds);
        }
    }
    let ground = theme.raised;
    container(cell)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: iced::Border::default().rounded(8.0),
            ..Default::default()
        })
        .into()
}

// The pictures.

/// What a picture shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Scenery {
    /// A plot's plant, `grown` of the way, in its colour.
    Sprout { grown: f32, colour: Color },
    /// The pond, with the float in or not, and bobbing when a fish bites.
    Pond { cast: bool, biting: bool },
    /// The aquarium's fish: colour and size.
    Tank(Vec<(Color, f32)>),
    /// The fire, from 0 to 1.
    Fire(f32),
}

/// A shape drawn: where, how round, what colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub area: Rectangle,
    pub round: f32,
    pub colour: Color,
}

fn shape(x: f32, y: f32, w: f32, h: f32, round: f32, colour: Color) -> Shape {
    Shape {
        area: Rectangle::new(Point::new(x, y), Size::new(w, h)),
        round,
        colour,
    }
}

fn wave(n: f32, salt: f32) -> f32 {
    ((n * 12.9898 + salt * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

/// `scenery`'s shapes `seconds` in, over `size`, from its top left.
#[allow(clippy::too_many_lines, reason = "four small pictures")]
pub fn shapes(scenery: &Scenery, seconds: f32, size: Size) -> Vec<Shape> {
    let (w, h) = (size.width, size.height);
    let mut out = Vec::new();
    match scenery {
        Scenery::Sprout { grown, colour } => {
            out.push(shape(0.0, h * 0.8, w, h * 0.2, 4.0, hex(0x6d4c41)));
            let stem = h * 0.7 * grown.max(0.08);
            out.push(shape(
                w / 2.0 - 2.0,
                h * 0.8 - stem,
                4.0,
                stem,
                2.0,
                hex(0x43a047),
            ));
            if *grown > 0.3 {
                let leaf = 6.0 + 6.0 * grown;
                out.push(shape(
                    w / 2.0 - leaf - 1.0,
                    h * 0.8 - stem * 0.5,
                    leaf,
                    leaf * 0.5,
                    leaf * 0.25,
                    hex(0x66bb6a),
                ));
                out.push(shape(
                    w / 2.0 + 1.0,
                    h * 0.8 - stem * 0.65,
                    leaf,
                    leaf * 0.5,
                    leaf * 0.25,
                    hex(0x66bb6a),
                ));
            }
            if *grown >= 1.0 {
                let bloom = 16.0;
                out.push(shape(
                    w / 2.0 - bloom / 2.0,
                    h * 0.8 - stem - bloom / 2.0,
                    bloom,
                    bloom,
                    bloom / 2.0,
                    *colour,
                ));
            } else if *grown > 0.7 {
                out.push(shape(
                    w / 2.0 - 4.0,
                    h * 0.8 - stem - 4.0,
                    8.0,
                    8.0,
                    4.0,
                    *colour,
                ));
            }
        }
        Scenery::Pond { cast, biting } => {
            out.push(shape(0.0, 0.0, w, h * 0.35, 0.0, hex(0x87ceeb)));
            out.push(shape(0.0, h * 0.35, w, h * 0.65, 0.0, hex(0x1e6091)));
            for n in 0..8 {
                let n = n as f32;
                let x = ((wave(n, 1.0) * w + seconds * 12.0 * (0.5 + wave(n, 2.0))) % (w + 60.0))
                    - 30.0;
                let y = h * (0.42 + 0.5 * wave(n, 3.0));
                out.push(shape(
                    x,
                    y,
                    30.0,
                    2.0,
                    1.0,
                    Color::from_rgba(1.0, 1.0, 1.0, 0.25),
                ));
            }
            // The rod's line from the top left.
            if *cast {
                let bob = if *biting {
                    (seconds * 14.0).sin() * 5.0 + 3.0
                } else {
                    (seconds * 2.0).sin() * 1.5
                };
                let at = Point::new(w * 0.62, h * 0.35 + bob);
                let steps = 14;
                for step in 0..steps {
                    let f = step as f32 / steps as f32;
                    let x = w * 0.08 + (at.x - w * 0.08) * f;
                    let y = h * 0.05 + (at.y - h * 0.05) * f + (f * (1.0 - f)) * 30.0;
                    out.push(shape(
                        x,
                        y,
                        3.0,
                        1.0,
                        0.5,
                        Color::from_rgba(0.1, 0.1, 0.1, 0.6),
                    ));
                }
                out.push(shape(
                    at.x - 6.0,
                    at.y - 6.0,
                    12.0,
                    12.0,
                    6.0,
                    hex(0xe53935),
                ));
                out.push(shape(at.x - 6.0, at.y, 12.0, 6.0, 3.0, Color::WHITE));
                if *biting {
                    let ring = 10.0 + (seconds * 3.0).fract() * 30.0;
                    out.push(Shape {
                        colour: Color::from_rgba(1.0, 1.0, 1.0, 0.35),
                        ..shape(at.x - ring, at.y + 2.0, ring * 2.0, 4.0, 2.0, Color::WHITE)
                    });
                }
            }
        }
        Scenery::Tank(fish) => {
            out.push(shape(0.0, 0.0, w, h, 8.0, hex(0x0b4f6c)));
            out.push(shape(0.0, h * 0.85, w, h * 0.15, 8.0, hex(0xd8c38f)));
            for n in 0..5 {
                let n = n as f32;
                let x = w * (0.1 + 0.2 * n);
                let sway = (seconds * 0.8 + n).sin() * 3.0;
                out.push(shape(x + sway, h * 0.45, 6.0, h * 0.4, 3.0, hex(0x2e7d32)));
            }
            for (index, (colour, size)) in fish.iter().enumerate() {
                let n = index as f32;
                let speed = 18.0 + 25.0 * wave(n, 4.0);
                let span = w + 80.0;
                let mut x = (wave(n, 5.0) * span + seconds * speed) % (2.0 * span);
                let right = x < span;
                if !right {
                    x = 2.0 * span - x;
                }
                let x = x - 40.0;
                let y = h * (0.15 + 0.6 * wave(n, 6.0)) + (seconds * 1.3 + n).sin() * 6.0;
                let body = 26.0 * size;
                out.push(shape(x, y, body, body * 0.55, body * 0.27, *colour));
                let tail = if right { x - body * 0.3 } else { x + body };
                out.push(shape(
                    tail,
                    y + body * 0.1,
                    body * 0.3,
                    body * 0.35,
                    body * 0.1,
                    *colour,
                ));
                let eye = if right {
                    x + body * 0.75
                } else {
                    x + body * 0.15
                };
                out.push(shape(eye, y + body * 0.15, 3.0, 3.0, 1.5, Color::BLACK));
            }
            for n in 0..10 {
                let n = n as f32;
                let rise = (seconds * (20.0 + 20.0 * wave(n, 7.0)) + wave(n, 8.0) * h) % h;
                let x = w * wave(n, 9.0) + (seconds + n).sin() * 4.0;
                out.push(shape(
                    x,
                    h - rise,
                    5.0,
                    5.0,
                    2.5,
                    Color::from_rgba(1.0, 1.0, 1.0, 0.4),
                ));
            }
        }
        Scenery::Fire(strength) => {
            out.push(shape(0.0, 0.0, w, h, 6.0, hex(0x3e2723)));
            let opening =
                Rectangle::new(Point::new(w * 0.2, h * 0.2), Size::new(w * 0.6, h * 0.75));
            out.push(shape(
                opening.x,
                opening.y,
                opening.width,
                opening.height,
                30.0,
                hex(0x120a06),
            ));
            for row in 0..4 {
                for col in 0..2 {
                    let x = if col == 0 { 4.0 } else { w * 0.82 };
                    let y = 8.0 + row as f32 * (h / 4.0);
                    out.push(shape(x, y, w * 0.16, h / 4.0 - 6.0, 2.0, hex(0x8d3b2a)));
                }
            }
            let floor = opening.y + opening.height - 14.0;
            out.push(shape(w * 0.3, floor, w * 0.4, 10.0, 5.0, hex(0x5d4037)));
            out.push(shape(
                w * 0.35,
                floor - 8.0,
                w * 0.3,
                10.0,
                5.0,
                hex(0x6d4c41),
            ));
            let embers = 6;
            for n in 0..embers {
                let n = n as f32;
                let glow = 0.5 + 0.5 * (seconds * 2.0 + n).sin();
                out.push(shape(
                    w * (0.32 + 0.06 * n),
                    floor + 2.0,
                    6.0,
                    4.0,
                    2.0,
                    Color::from_rgba(1.0, 0.35, 0.05, 0.4 + 0.5 * glow),
                ));
            }
            if *strength > 0.0 {
                let tallest = opening.height * 0.7 * strength;
                for n in 0..9 {
                    let n = n as f32;
                    let flicker =
                        0.7 + 0.3 * (seconds * (6.0 + wave(n, 10.0) * 5.0) + n * 2.0).sin();
                    let tall = tallest * (0.4 + 0.6 * wave(n, 11.0)) * flicker;
                    let width = 12.0 + 10.0 * wave(n, 12.0);
                    let x = w * 0.5 + (n - 4.0) * 7.0 - width / 2.0;
                    let colour = match n as u32 % 3 {
                        0 => Color::from_rgba(1.0, 0.3, 0.0, 0.8),
                        1 => Color::from_rgba(1.0, 0.6, 0.0, 0.8),
                        _ => Color::from_rgba(1.0, 0.85, 0.3, 0.7),
                    };
                    out.push(shape(
                        x,
                        floor - 6.0 - tall,
                        width,
                        tall,
                        width / 2.0,
                        colour,
                    ));
                }
                for n in 0..6 {
                    let n = n as f32;
                    let rise = (seconds * 40.0 * (0.6 + wave(n, 13.0)) + wave(n, 14.0) * tallest)
                        % (tallest + 30.0);
                    let x =
                        w * 0.5 + (wave(n, 15.0) - 0.5) * w * 0.3 + (seconds * 3.0 + n).sin() * 5.0;
                    out.push(shape(
                        x,
                        floor - rise,
                        3.0,
                        3.0,
                        1.5,
                        Color::from_rgba(1.0, 0.7, 0.2, 0.8),
                    ));
                }
            }
        }
    }
    out
}

/// One of the games' pictures, moving while moving pictures play.
fn scene<'a>(scenery: Scenery, moving: bool) -> Element<'a, Message> {
    let height = match scenery {
        Scenery::Sprout { .. } => 60.0,
        _ => 200.0,
    };
    let moving = moving && !matches!(scenery, Scenery::Sprout { .. });
    Element::new(Scene {
        scenery,
        moving,
        height,
    })
}

struct Scene {
    scenery: Scenery,
    moving: bool,
    height: f32,
}

struct Clock {
    start: Instant,
    seconds: f32,
    key: parts::Key,
}

/// `scenery` over `bounds`, `seconds` in, as the window draws it: as many
/// shapes at any time.
fn drawn(scenery: &Scenery, seconds: f32, bounds: Rectangle) -> Vec<iced_wgpu::swap::Shape> {
    let quad = |shape: Shape| {
        let quad = renderer::Quad {
            bounds: Rectangle::new(
                Point::new(bounds.x + shape.area.x, bounds.y + shape.area.y),
                shape.area.size(),
            ),
            border: iced::Border::default().rounded(shape.round),
            // Between the pixels too: the fish swim slowly.
            snap: false,
            ..Default::default()
        };
        iced_wgpu::swap::Shape::Quad(quad, shape.colour.into())
    };
    let shapes = shapes(scenery, seconds, bounds.size());
    shapes.into_iter().map(quad).collect()
}

impl Widget<Message, IcedTheme, Renderer> for Scene {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Clock>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Clock {
            start: Instant::now(),
            seconds: 0.0,
            key: parts::Key::default(),
        })
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(self.height), Size::ZERO))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Scrolled out of view it rests; the scroll that brings it back
        // draws a frame, which starts it again.
        if !self.moving || !layout.bounds().intersects(viewport) {
            return;
        }
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let clock = tree.state.downcast_mut::<Clock>();
            clock.seconds = now.saturating_duration_since(clock.start).as_secs_f32();
            parts::asks(&clock.key, shell, *now, crate::video::next_frame(*now));
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &IcedTheme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        // A layer's clip replaces the one around it, so it keeps to what
        // the page shows.
        let Some(shown) = bounds.intersection(viewport) else {
            return;
        };
        let clock = tree.state.downcast_ref::<Clock>();
        let shapes = drawn(&self.scenery, clock.seconds, bounds);
        renderer.with_layer(shown, |renderer| {
            parts::draw(&clock.key, renderer, shapes, || {
                let (scenery, start) = (self.scenery.clone(), clock.start);
                std::rc::Rc::new(move |now: Instant| {
                    let seconds = now.saturating_duration_since(start).as_secs_f32();
                    Painted {
                        shapes: drawn(&scenery, seconds, bounds),
                        due: parts::due(now, crate::video::next_frame(now)),
                    }
                })
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 60 * MINUTE;

    #[test]
    fn the_pictures_move_with_no_whole_frame() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        let fish = vec![(Color::WHITE, 1.0), (Color::BLACK, 0.6)];
        for scenery in [
            Scenery::Pond {
                cast: true,
                biting: true,
            },
            Scenery::Tank(fish),
            Scenery::Fire(0.5),
        ] {
            let mut window = Rehearsal::default();
            let picture = scene(scenery.clone(), true);
            let drawn = window.draws(picture, Size::new(400.0, 200.0), None);
            assert_eq!(drawn.whole, window::RedrawRequest::Wait, "{scenery:?}");
            // Seconds apart too: as many shapes wherever each is.
            for frame in 1..=20 {
                let now = drawn.now + std::time::Duration::from_millis(770) * frame;
                let (new, next) = window.frame(now).expect("no whole frame");
                assert_eq!(new.len(), 1, "{scenery:?}");
                assert!(next.is_some(), "it goes on");
            }
        }
    }

    #[test]
    fn the_garden_grows_by_the_clock_and_sells() {
        let mut progress = Progress::default();
        progress.plots.resize(PLOTS, None);
        let now = 1_000_000;
        assert!(!progress.sow(0, "tulip", now), "no coins for a tulip");
        assert!(progress.sow(0, "sunflower", now));
        assert!(!progress.sow(0, "sunflower", now), "the plot is taken");
        assert_eq!(progress.grown(0, now), Some(0.0));
        assert_eq!(progress.harvest(0, now + MINUTE), None, "not grown");
        assert!((progress.grown(0, now + 150_000).unwrap() - 0.5).abs() < 0.01);
        assert_eq!(progress.harvest_all(now + HOUR), 2);
        assert_eq!(progress.coins, 2);
        assert!(progress.plots[0].is_none());
        assert!(progress.sow(1, "tulip", now));
        assert_eq!(progress.coins, 0);
    }

    #[test]
    fn fishing_waits_for_a_bite_then_fills_the_collection() {
        let mut progress = Progress::default();
        let now = 5_000_000;
        assert_eq!(progress.reel(now), Reel::Idle);
        progress.cast(now);
        let bite = progress.cast.unwrap().bite;
        assert!((now + BITE_LEAST..now + BITE_MOST).contains(&bite));
        assert_eq!(progress.reel(now + 1), Reel::Waiting);
        assert!(progress.cast.is_some(), "the line stays in");
        assert!(progress.biting(bite));
        let Reel::Caught(fish) = progress.reel(bite) else {
            panic!("a fish");
        };
        assert_eq!(progress.caught.get(fish.key), Some(&1));
        assert!(progress.cast.is_none());
        // Many casts find many kinds, the common ones most.
        let mut at = bite;
        for _ in 0..2000 {
            progress.cast(at);
            at += BITE_MOST;
            progress.reel(at);
        }
        assert!(progress.kinds() >= 8, "{:?}", progress.caught);
        assert!(progress.caught["minnow"] > progress.caught.get("swordfish").copied().unwrap_or(0));
    }

    #[test]
    fn the_fire_burns_its_logs_down() {
        let mut progress = Progress::default();
        let now = 9_000_000;
        assert_eq!(progress.fire(now), 0.0);
        progress.add_log(now);
        assert!(progress.fire(now) > 0.25);
        assert_eq!(progress.fire(now + LOG), 0.0);
        for _ in 0..50 {
            progress.add_log(now);
        }
        assert_eq!(progress.fire_until, now + FIRE_MOST, "it holds so much");
        assert_eq!(progress.fire(now), 1.0);
    }

    /// Played with the clock a year ahead, which is then put right: the
    /// line bites, the plant grows and the fire goes out all the same.
    #[test]
    fn a_clock_put_back_leaves_nothing_stuck() {
        let now = 9_000_000;
        let ahead = now + 365 * 24 * HOUR;
        let mut progress = Progress::default();
        progress.plots.resize(PLOTS, None);
        progress.sow(0, "sunflower", ahead);
        progress.cast(ahead);
        progress.add_log(ahead);
        assert!(progress.settle(now));
        assert!(!progress.settle(now), "once");
        assert!(progress.biting(now + BITE_MOST));
        assert_eq!(progress.harvest(0, now + 5 * MINUTE), Some(2));
        assert_eq!(progress.fire(now + FIRE_MOST), 0.0);
        // What's as it should be stays.
        progress.cast(now);
        let cast = progress.cast;
        assert!(!progress.settle(now + 1));
        assert_eq!(progress.cast, cast);
    }

    #[test]
    fn progress_is_kept_and_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let mut progress = Progress::read(folder.path());
        assert_eq!(progress.plots.len(), PLOTS);
        progress.sow(2, "sunflower", 10);
        progress.coins = 7;
        progress.keep(folder.path());
        let read = Progress::read(folder.path());
        assert_eq!(read, progress);
        std::fs::write(folder.path().join(FILE), b"not json").unwrap();
        assert_eq!(
            Progress::read(folder.path()).coins,
            0,
            "a broken file starts over"
        );
        assert_eq!(
            std::fs::read(folder.path().join("mr3-idle.json.broken")).unwrap(),
            b"not json",
            "and is set aside"
        );
    }

    #[test]
    fn progress_that_couldnt_be_read_is_not_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        // A folder in the file's place is an error, not no file.
        std::fs::create_dir(&file).unwrap();
        let progress = Progress::read(folder.path());
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, br#"{"coins": 5}"#).unwrap();
        progress.keep(folder.path());
        assert_eq!(Progress::read(folder.path()).coins, 5);
    }

    /// The dialog's summary reads the progress last kept, not the file
    /// again on each draw.
    #[test]
    fn the_summary_reads_the_progress_last_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut progress = Progress::read(folder.path());
        progress.coins = 9;
        progress.keep(folder.path());
        std::fs::remove_file(folder.path().join(FILE)).unwrap();
        assert_eq!(seen(folder.path(), |seen| seen.coins), 9);
    }

    #[test]
    fn the_pictures_stay_in_their_area() {
        let size = Size::new(400.0, 200.0);
        for scenery in [
            Scenery::Sprout {
                grown: 1.0,
                colour: Color::WHITE,
            },
            Scenery::Pond {
                cast: true,
                biting: true,
            },
            Scenery::Tank(vec![(Color::WHITE, 1.4); 12]),
            Scenery::Fire(1.0),
        ] {
            for seconds in [0.0, 3.3, 120.0] {
                for drawn in shapes(&scenery, seconds, size) {
                    let area = drawn.area;
                    assert!(
                        area.x >= -80.0 && area.x + area.width <= size.width + 80.0,
                        "{scenery:?} {area:?}"
                    );
                    assert!(
                        area.y >= -10.0 && area.y + area.height <= size.height + 10.0,
                        "{scenery:?} {area:?}"
                    );
                }
            }
        }
    }
}
