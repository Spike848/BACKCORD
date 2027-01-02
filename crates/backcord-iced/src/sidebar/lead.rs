//! What tops a server's list besides its rows: the Boost Goal bar and how
//! far it's filled, and the banner folding away as the list scrolls.

use std::time::{Duration, Instant};

use backcord_core::application::LEVEL_BOOSTS;
use iced::{
    Alignment, Border, Color, Element, Length, Padding, Rectangle, Size,
    advanced::{Renderer as _, Shell, layout, renderer},
    widget::{container, row, text},
    window,
};

use crate::{
    app::Message,
    elide::elide,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    widgets::{At, Hooks, Inner, Renderer, Stateless, Wrap, gradient_quad, motion},
};

use super::Event;

/// The Boost Goal bar's height, and the room over and under it.
const BAR: f32 = 24.0;
const OVER: f32 = 6.0;
const UNDER: f32 = 6.0;
/// The line after it, with the room under it before the rows.
pub(super) const LINE: f32 = 16.0;
/// Its row's height, but for the gap after it.
pub(super) const GOAL: f32 = OVER + BAR + UNDER;
/// What the bar's row is known by to the pointer.
const GOAL_ID: &str = "boost-goal";
/// How long the bar takes to fill as its server opens.
const FILL: Duration = Duration::from_millis(600);

/// How many boosts a server has, and how many its next level takes: none
/// once it has the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoostGoal {
    pub boosts: u32,
    pub goal: Option<u32>,
}

impl BoostGoal {
    pub fn of(boosts: u32) -> Self {
        Self {
            boosts,
            goal: LEVEL_BOOSTS.into_iter().find(|need| *need > boosts),
        }
    }

    /// The part of the goal reached, all of it with none left.
    pub fn share(self) -> f32 {
        self.goal
            .map_or(1.0, |goal| self.boosts as f32 / goal as f32)
    }

    /// "7/14 Boosts", or "31 Boosts" with no goal left.
    fn said(self) -> String {
        backcord_iced_kit::i18n::t(match self.goal {
            Some(goal) => format!("{}/{goal} Boosts", self.boosts),
            None => format!("{} Boosts", self.boosts),
        })
    }
}

impl<'a> super::View<'a> {
    /// The Boost Goal bar, which opens the server's Server Boosts page.
    pub(super) fn goal_row(self, goal: BoostGoal) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // Lit too while its page shows.
        let pointed =
            self.cx.pointed.side.as_deref() == Some(GOAL_ID) || self.cx.state.boosts_page.is_some();
        let label = backcord_iced_kit::i18n::tr("Boost Goal");
        let counted = goal.said();
        let said = format!("{label}: {counted}");
        let face = row![
            container(elide(label).size(12).font(BOLD).color(theme.text)).width(Length::Fill),
            text(counted)
                .size(12)
                .font(MEDIUM)
                .color(theme.text)
                .wrapping(text::Wrapping::None),
            self.cx.look.glyph(Icon::ChevronRight, 12, theme.text),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let face: Element<'a, Message> = container(face)
            .padding([0, 10])
            .width(Length::Fill)
            .height(BAR)
            .align_y(Alignment::Center)
            .into();
        let filling = Filling {
            share: goal.share(),
            opened: self.s.opened,
            track: if pointed {
                theme.hover
            } else {
                Color::TRANSPARENT
            },
            line: if pointed { theme.muted } else { theme.outline },
            fades: fades(theme.dark),
        };
        let message = Message::Side(Event::Boosts);
        let bar = self.row_presses(
            GOAL_ID.into(),
            Wrap::new(face, filling).into(),
            Some(message.clone()),
            None,
        );
        container(
            self.keyed(said, false, Some(message))
                .round(BAR / 2.0, -1.0)
                .wrap(bar),
        )
        .padding(Padding {
            top: OVER,
            bottom: UNDER,
            ..Padding::ZERO
        })
        .into()
    }

    /// `banner`, as tall as the list scrolled leaves it.
    pub(super) fn folded_banner(
        self,
        banner: impl Into<Element<'a, Message>>,
        full: f32,
    ) -> Element<'a, Message> {
        let height = folded(full, self.s.viewport().offset);
        Wrap::new(banner, Folded { full, height }).into()
    }
}

/// The fill's two ends, from its start: deep under a dark theme's light
/// words, pale under a light one's dark ones.
fn fades(dark: bool) -> [Color; 2] {
    if dark {
        [
            Color::from_rgb8(0x56, 0x2a, 0x86),
            Color::from_rgb8(0xc9, 0x3b, 0xa0),
        ]
    } else {
        [
            Color::from_rgb8(0xd6, 0xb4, 0xf2),
            Color::from_rgb8(0xf6, 0x9a, 0xd8),
        ]
    }
}

/// A line `tall` high filled with `ink` as far as `share` over `track`,
/// which grows from nothing since `opened`, as the bar does.
pub fn boost_line<'a>(
    share: f32,
    opened: Instant,
    track: Color,
    ink: Color,
    tall: f32,
) -> Element<'a, Message> {
    let room = iced::widget::Space::new().width(Length::Fill).height(tall);
    Wrap::new(
        room,
        Filling {
            share,
            opened,
            track,
            line: Color::TRANSPARENT,
            fades: [ink, ink],
        },
    )
    .into()
}

/// How long the bar takes to fill now: at once without Phoenix
/// animations, or with Reduce motion.
fn fill_time() -> Duration {
    if motion::phoenix() && !motion::reduce_motion() {
        motion::lasts(FILL)
    } else {
        Duration::ZERO
    }
}

/// How wide the fill is in a bar `width` across: nothing for none, else
/// at least `least`, a whole round end.
fn filled(width: f32, share: f32, least: f32) -> f32 {
    if share <= 0.0 {
        0.0
    } else {
        (width * share).max(least).min(width)
    }
}

/// The bar under its words: its track, its fill and its outline. The fill
/// grows from nothing once as its server opens, and from where it is when
/// the server is boosted.
struct Filling {
    share: f32,
    /// When the server opened: a bar scrolled away and back doesn't grow
    /// again.
    opened: Instant,
    track: Color,
    line: Color,
    fades: [Color; 2],
}

/// The share it grows from and to since when, none once it's there, and
/// which opening that was for.
#[derive(Default)]
struct FillingState {
    opened: Option<Instant>,
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl FillingState {
    fn at(&self, now: Instant) -> f32 {
        self.since.map_or(self.to, |since| {
            self.from + (self.to - self.from) * motion::shown(since, now, fill_time())
        })
    }
}

impl Filling {
    /// Takes in the share at `now`: whether the fill still grows.
    fn take(&self, state: &mut FillingState, now: Instant) -> bool {
        if state.opened != Some(self.opened) {
            *state = FillingState {
                opened: Some(self.opened),
                from: 0.0,
                to: self.share,
                since: Some(self.opened),
            };
        } else if state.to != self.share {
            state.from = state.at(now);
            state.to = self.share;
            state.since = Some(now);
        }
        if state
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= fill_time())
        {
            state.since = None;
        }
        state.since.is_some()
    }

    /// The share drawn at `now`.
    fn shown(&self, state: &FillingState, now: Instant) -> f32 {
        if state.opened == Some(self.opened) {
            state.at(now)
        } else {
            self.share * motion::shown(self.opened, now, fill_time())
        }
    }
}

impl<M> Hooks<M> for Filling {
    type State = FillingState;

    fn update(
        &mut self,
        state: &mut FillingState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && self.take(state, motion::frame_time(*now))
        {
            shell.request_redraw();
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &FillingState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let bounds = at.bounds;
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    color: self.line,
                    width: 1.0,
                    radius: (bounds.height / 2.0).into(),
                },
                ..Default::default()
            },
            self.track,
        );
        // Inside the outline.
        let height = bounds.height - 2.0;
        let width = filled(
            bounds.width - 2.0,
            self.shown(state, motion::draw_time()),
            height,
        );
        if width > 0.0 {
            let [from, to] = self.fades;
            gradient_quad(
                renderer,
                Rectangle {
                    x: bounds.x + 1.0,
                    y: bounds.y + 1.0,
                    width,
                    height,
                },
                height / 2.0,
                90.0,
                &[(0.0, from), (1.0, to)],
            );
        }
        child(renderer);
    }
}

/// How tall the banner is, `full` at the list's top, with the list
/// scrolled by `offset`: its foot goes up with the rows under it, as far
/// as the header's.
fn folded(full: f32, offset: f32) -> f32 {
    (full - offset.max(0.0)).max(super::HEADER.min(full))
}

/// The banner, laid out `full` tall and cut off at `height`.
struct Folded {
    full: f32,
    height: f32,
}

impl<M> Hooks<M> for Folded {
    type State = Stateless;
    const NESTS: bool = true;

    fn size(&self, _: Size<Length>) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        let width = limits.max().width;
        let child = child(&layout::Limits::new(
            Size::ZERO,
            Size::new(width, self.full),
        ));
        layout::Node::with_children(Size::new(width, self.height), vec![child])
    }

    fn draw(
        &self,
        _: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if self.height >= self.full {
            child(renderer);
        } else if let Some(shown) = at.bounds.intersection(&at.viewport) {
            renderer.with_layer(shown, |renderer| child(renderer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::{SideHeader, SideRow, lead_rows};

    #[test]
    fn a_goal_is_the_next_levels_need_until_the_last_is_reached() {
        let at = |boosts| {
            let goal = BoostGoal::of(boosts);
            (goal.goal, goal.share(), goal.said())
        };
        assert_eq!(at(0), (Some(2), 0.0, "0/2 Boosts".into()));
        assert_eq!(at(1), (Some(2), 0.5, "1/2 Boosts".into()));
        // Exactly a level: on its way to the next one.
        assert_eq!(at(7), (Some(14), 0.5, "7/14 Boosts".into()));
        assert_eq!(at(14), (None, 1.0, "14 Boosts".into()));
        assert_eq!(at(52), (None, 1.0, "52 Boosts".into()));
    }

    #[test]
    fn the_fill_is_none_a_round_end_or_the_whole_bar() {
        assert_eq!(filled(200.0, 0.0, 22.0), 0.0);
        assert_eq!(filled(200.0, 0.01, 22.0), 22.0);
        assert_eq!(filled(200.0, 0.5, 22.0), 100.0);
        assert_eq!(filled(200.0, 1.0, 22.0), 200.0);
    }

    #[test]
    fn the_fill_grows_once_as_the_server_opens() {
        let opened = Instant::now();
        let bar = |share| Filling {
            share,
            opened,
            track: Color::TRANSPARENT,
            line: Color::TRANSPARENT,
            fades: fades(true),
        };
        let mut state = FillingState::default();
        assert!(!bar(0.5).take(&mut state, opened), "at once");
        assert_eq!(bar(0.5).shown(&state, opened), 0.5);
        motion::set_phoenix(true);
        let mut state = FillingState::default();
        assert!(bar(0.5).take(&mut state, opened));
        assert_eq!(bar(0.5).shown(&state, opened), 0.0);
        let half = opened + FILL / 2;
        assert!((bar(0.5).shown(&state, half) - 0.375).abs() < 1e-3);
        // Boosted half way, it goes on from where it is.
        assert!(bar(1.0).take(&mut state, half));
        assert!((bar(1.0).shown(&state, half) - 0.375).abs() < 1e-3);
        assert!(!bar(1.0).take(&mut state, half + FILL), "then it rests");
        assert_eq!(bar(1.0).shown(&state, half + FILL), 1.0);
        // Scrolled away and back, it's as it was.
        let mut again = FillingState::default();
        assert!(!bar(1.0).take(&mut again, half + FILL));
        motion::set_reduce_motion(true);
        assert!(!bar(0.5).take(&mut FillingState::default(), opened));
        motion::set_reduce_motion(false);
        motion::set_phoenix(false);
    }

    #[test]
    fn the_banner_folds_with_the_rows_as_far_as_the_header() {
        let full = super::super::HEADER + super::super::BANNER;
        assert_eq!(folded(full, 0.0), full);
        assert_eq!(folded(full, 30.0), full - 30.0);
        assert_eq!(folded(full, 5000.0), super::super::HEADER);
    }

    #[test]
    fn a_servers_top_has_no_gap_for_what_it_lacks() {
        let height = |head: &SideHeader| {
            let rows = lead_rows(head);
            rows.iter().map(SideRow::height).sum::<f32>()
        };
        let bare = SideHeader {
            server: Some("discord:10".into()),
            ..Default::default()
        };
        assert!(lead_rows(&bare).is_empty(), "nor a line over the channels");
        let plain = SideHeader {
            members: true,
            ..bare.clone()
        };
        assert!(!lead_rows(&plain).contains(&SideRow::Banner));
        let banner = SideHeader {
            banner: Some("https://cdn.example/banner.png".into()),
            ..plain.clone()
        };
        assert_eq!(lead_rows(&banner).first(), Some(&SideRow::Banner));
        // As far under the banner as Discord's.
        assert_eq!(
            height(&banner) - height(&plain),
            super::super::BANNER + super::super::UNDER_BANNER
        );
        // The bar, then a line, the rows, and a line before the channels.
        let boosted = SideHeader {
            goal: Some(BoostGoal::of(7)),
            member_count: Some(1234),
            ..plain
        };
        assert_eq!(
            lead_rows(&boosted),
            [
                SideRow::Goal(BoostGoal::of(7)),
                SideRow::LeadLine,
                SideRow::Members {
                    label: "Members: 1,234".into()
                },
                SideRow::LeadEnd,
            ]
        );
        // With nothing under the bar, its own line is all there is.
        let bar = SideHeader {
            goal: Some(BoostGoal::of(7)),
            ..bare
        };
        assert_eq!(
            lead_rows(&bar),
            [SideRow::Goal(BoostGoal::of(7)), SideRow::LeadLine]
        );
    }

    #[test]
    fn a_live_stage_shows_first_at_a_servers_top() {
        let head = SideHeader {
            server: Some("discord:10".into()),
            live: Some(("discord:10:14".into(), "Town news".into())),
            events: Some(1),
            ..Default::default()
        };
        let rows = lead_rows(&head);
        assert_eq!(
            rows[1],
            SideRow::LiveStage {
                room: "discord:10:14".into(),
                label: "Live stage · Town news".into(),
            }
        );
        assert_eq!(rows[2].key(), "events");
        assert_eq!(rows[1].height(), rows[2].height());
    }

    #[test]
    fn channels_and_roles_and_browse_channels_never_both_show() {
        let head = SideHeader {
            server: Some("discord:10".into()),
            events: Some(2),
            channels_roles: true,
            browse: Some(false),
            members: true,
            ..Default::default()
        };
        let keys = |head: &SideHeader| -> Vec<String> {
            lead_rows(head).iter().map(SideRow::key).collect()
        };
        assert_eq!(
            keys(&head),
            [
                "lead-space",
                "events",
                "channels-roles",
                "server-members",
                "lead-end",
            ]
        );
        let head = SideHeader {
            channels_roles: false,
            ..head
        };
        assert_eq!(keys(&head)[2], "browse");
    }
}
