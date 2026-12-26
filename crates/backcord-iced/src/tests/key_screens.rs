//! A few key screens at 1000 by 680, in both languages and in every built-in
//! theme, held to rules rather than to a picture kept of them: no words past
//! the window or cut by what holds them, none over others, and all of them
//! readable on their ground.

use std::collections::HashMap;

use backcord_core::{
    application::{Action, DmScreen, Navigation},
    theme::BUILT_IN,
};
use backcord_iced_kit::i18n;
use iced::{Color, Rectangle, Settings, Size, widget::Id};
use iced_test::{Simulator, selector::Candidate};

use super::{drawn_in, preview};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
    theme::{READS, contrast},
};

const WINDOW: Size = Size::new(1000.0, 680.0);

/// WCAG's least for large text, as a page's title is.
const READS_LARGE: f32 = 3.0;
/// How much of the contrast its ink has a drawn letter keeps at least: a
/// stem's edge falls between two pixels and is paler than its ink, the
/// Terminal theme's thin letters most of all.
const DRAWN: f32 = 0.88;

/// Some words in view: what they say, where they are, and how much of that
/// what holds them leaves in sight.
#[derive(Debug)]
struct Words {
    said: String,
    bounds: Rectangle,
    seen: Rectangle,
}

/// The preview in a window of [`WINDOW`]'s size.
fn window() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    app.shell.frame = WINDOW;
    crate::window_bar::fit_window(&mut app);
    let _ = app.sync();
    (app, folder)
}

fn shown(app: &App) -> Simulator<'_, Message> {
    Simulator::with_size(Settings::default(), app.shell.frame, app.view())
}

/// The words in view, over the last dim (a settings card's): those that
/// read, as a badge's count or an icon's letter doesn't.
fn words(ui: &mut Simulator<'_, Message>) -> Vec<Words> {
    let dimmed = Id::new(crate::controls::DIMMED);
    let mut found = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Text {
                content,
                bounds,
                visible_bounds: Some(seen),
                ..
            } if content.chars().filter(|c| c.is_alphanumeric()).count() > 2 => {
                found.push(Words {
                    said: content.to_owned(),
                    bounds,
                    seen,
                });
            }
            Candidate::Container { id: Some(id), .. } if *id == dimmed => found.clear(),
            _ => {}
        }
        None::<()>
    });
    found
}

/// What breaks the rules of layout among the words `app` shows.
fn misplaced(app: &App, screen: &str) -> Vec<String> {
    let found = words(&mut shown(app));
    assert!(!found.is_empty(), "{screen} says something");
    let mut wrong = Vec::new();
    for (index, one) in found.iter().enumerate() {
        let Words {
            said,
            bounds,
            seen: in_sight,
        } = one;
        if bounds.x < -0.5 || bounds.x + bounds.width > WINDOW.width + 0.5 {
            wrong.push(format!("{screen}: {said:?} is past the window: {bounds:?}"));
        } else if bounds.width < 1.0 {
            wrong.push(format!("{screen}: {said:?} has no room: {bounds:?}"));
        } else if in_sight.width + 1.0 < bounds.width && !said.ends_with('…') {
            // Only across: a page scrolls its words out of sight down.
            wrong.push(format!(
                "{screen}: {said:?} is cut to {} of {}",
                in_sight.width, bounds.width
            ));
        }
        for other in &found[index + 1..] {
            // More than their lines' own spacing, which may touch.
            let over = in_sight
                .intersection(&other.seen)
                .is_some_and(|over| over.width > 6.0 && over.height > 6.0);
            if over {
                wrong.push(format!("{screen}: {said:?} lies over {:?}", other.said));
            }
        }
    }
    wrong
}

/// Shows each key screen in turn, by its name.
fn each_screen(app: &mut App, mut look: impl FnMut(&App, &str)) {
    look(app, "a channel");
    let direct = Action::Navigate(Navigation::DirectMessages);
    app.client.dispatch(direct);
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    look(app, "a DM");
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    look(app, "Friends");
    for (section, name) in [
        (Section::Messages, "Settings' Chat"),
        (Section::Notifications, "Settings' Notifications"),
        (Section::Accessibility, "Settings' Accessibility"),
        (Section::Appearance, "Settings' Themes"),
        (Section::Help, "Settings' Help"),
    ] {
        let _ = app.update(Message::Settings(Event::Open(section)));
        let _ = app.sync();
        look(app, name);
    }
    super::settings_search::gather(app);
    let _ = app.update(Message::Settings(Event::Ask("overlay".into())));
    look(app, "Help's answers");
}

#[test]
fn key_screens_keep_their_words_in_place() {
    let mut wrong = Vec::new();
    let (mut app, _folder) = window();
    each_screen(&mut app, |app, name| wrong.extend(misplaced(app, name)));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn key_screens_keep_their_words_in_place_in_italian() {
    let _italian = i18n::italian_here();
    let mut wrong = Vec::new();
    let (mut app, _folder) = window();
    each_screen(&mut app, |app, name| wrong.extend(misplaced(app, name)));
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A drawn window: its width in pixels, how many of them a unit of the
/// layout takes, and their RGBA.
struct Drawn {
    width: usize,
    scale: f32,
    rgba: Vec<u8>,
    /// What shows through a see-through window here.
    behind: Color,
}

impl Drawn {
    fn of(app: &App, ui: &mut Simulator<'_, Message>) -> Self {
        // What just opened comes in from nothing at its first frame.
        let _ = drawn_in(ui, &app.theme());
        std::thread::sleep(std::time::Duration::from_millis(600));
        let (width, _, rgba) = drawn_in(ui, &app.theme());
        Self {
            width: width as usize,
            scale: width as f32 / WINDOW.width,
            rgba,
            behind: if app.theme.dark {
                Color::BLACK
            } else {
                Color::WHITE
            },
        }
    }

    /// The contrast between the ground of `area` and the letters on it, the
    /// colour there furthest from it; none with nothing drawn there. The
    /// ground is its commonest colour or, over a wallpaper, where hardly two
    /// points are alike and the ink itself is the commonest, the middle one
    /// by lightness: letters cover less than half of their line.
    fn contrast(&self, area: Rectangle) -> Option<f32> {
        let at = |value: f32| (value.max(0.0) * self.scale) as usize;
        let across = at(area.x)..at(area.x + area.width).min(self.width);
        let height = self.rgba.len() / 4 / self.width;
        let mut counts: HashMap<[u8; 4], usize> = HashMap::new();
        for y in at(area.y)..at(area.y + area.height).min(height) {
            for x in across.clone() {
                let from = (y * self.width + x) * 4;
                let pixel = [0, 1, 2, 3].map(|part| self.rgba[from + part]);
                *counts.entry(pixel).or_default() += 1;
            }
        }
        let color = |[r, g, b, a]: [u8; 4]| {
            let through = 1.0 - f32::from(a) / 255.0;
            let over = |part: u8, behind: f32| {
                let part = f32::from(part) / 255.0;
                (part * (1.0 - through) + behind * through).clamp(0.0, 1.0)
            };
            Color::from_rgb(
                over(r, self.behind.r),
                over(g, self.behind.g),
                over(b, self.behind.b),
            )
        };
        let all: usize = counts.values().sum();
        let (commonest, count) = counts.iter().max_by_key(|(_, count)| **count)?;
        let ground = if count * 3 >= all {
            color(*commonest)
        } else {
            let mut by_light: Vec<(f32, Color, usize)> = counts
                .iter()
                .map(|(pixel, count)| {
                    let color = color(*pixel);
                    (contrast(color, Color::BLACK), color, *count)
                })
                .collect();
            by_light.sort_by(|one, other| one.0.total_cmp(&other.0));
            let mut before = 0;
            by_light
                .into_iter()
                .find(|(_, _, count)| {
                    before += count;
                    before * 2 >= all
                })?
                .1
        };
        counts
            .into_iter()
            // One or two alone may be a neighbour's edge.
            .filter(|(_, count)| *count > 2)
            .map(|(pixel, _)| contrast(color(pixel), ground))
            .reduce(f32::max)
    }
}

/// The words of `found` too pale to read in `theme`.
fn pale(app: &App, theme: &str, wanted: impl Fn(&Words) -> bool) -> Vec<String> {
    // An era theme's wallpaper is made on a thread: here, there at once.
    crate::theme_kits::make_now(app.client.root(), &app.theme.id);
    let mut ui = shown(app);
    let found: Vec<Words> = words(&mut ui)
        .into_iter()
        .filter(|one| wanted(one))
        .collect();
    assert!(!found.is_empty(), "{theme}: there are words to read");
    let picture = Drawn::of(app, &mut ui);
    let titles: Vec<&str> = crate::settings::pages()
        .map(|(_, title, _)| title)
        .collect();
    found
        .iter()
        // Whole in sight, so its letters are what's measured.
        .filter(|one| one.seen.height + 1.0 > one.bounds.height)
        .filter_map(|one| {
            // A page's title is 24 px, its name in the column 16.
            let large = titles.contains(&one.said.as_str()) && one.bounds.height > 28.0;
            let least = if large { READS_LARGE } else { READS } * DRAWN;
            let found = picture.contrast(one.seen)?;
            (found < least).then(|| format!("{theme}: {:?} at {found:.2}:1", one.said))
        })
        .collect()
}

#[test]
fn a_channels_words_read_in_every_theme() {
    let (mut app, _folder) = window();
    // Beside it, those who are offline are dimmed on purpose.
    app.roster.hidden = true;
    let _ = app.sync();
    let mut wrong = Vec::new();
    for theme in &BUILT_IN {
        assert!(app.choose_theme(theme.id), "{}", theme.id);
        // So are the muted channels in the list before it.
        let chat = crate::conversation::navigation(&app.layout);
        wrong.extend(pale(&app, theme.id, |one| one.bounds.x >= chat));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_settings_pages_words_read_in_every_theme() {
    let (mut app, _folder) = window();
    let _ = app.update(Message::Settings(Event::Open(Section::Accessibility)));
    let mut wrong = Vec::new();
    for theme in &BUILT_IN {
        assert!(app.choose_theme(theme.id), "{}", theme.id);
        // A button with nothing to reset is off, and pale as those are.
        wrong.extend(pale(&app, theme.id, |one| !one.said.starts_with("Reset")));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
