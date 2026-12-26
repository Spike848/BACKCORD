//! The form kit's, as BACKCORD's screens use it, with Settings' sections
//! folding: while Settings draws its page ([`Folding::begin`]), a group's or
//! a page's [`heading`] becomes a header with a chevron that folds what's
//! under it, up to the next heading, and unfolds it again with a click. Which
//! are folded is kept in `layout.json` (`folded_settings`), by page and
//! heading; a search in Settings shows every section open. Anywhere else, or
//! a heading inside a row, it's the kit's heading as ever.

use std::{any::Any, borrow::Cow, cell::RefCell};

use iced::{
    Alignment, Element, Length, Padding, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::Handle,
        layout, mouse, overlay, renderer,
        widget::{Operation, Tree, tree},
    },
    widget::{button, column, container, row, text},
};

pub use backcord_iced_kit::form::*;
use backcord_iced_kit::{fonts::BOLD, theme::Theme, widgets};

use crate::app::Message;
use crate::widgets::press::ByKeys as _;

type Renderer = iced::Renderer;

/// What Settings' page is drawn with while it folds.
struct Folds {
    /// The page, so the same heading on two pages folds apart.
    page: &'static str,
    folded: Vec<String>,
    /// A search is on: every section shows.
    searching: bool,
    /// The chevrons: folded, then open.
    chevrons: [Handle; 2],
    ink: iced::Color,
    lit: iced::Color,
}

thread_local! {
    static FOLDS: RefCell<Option<Folds>> = const { RefCell::new(None) };
}

/// Folding while it lives: Settings' page is built in between.
pub struct Folding(());

impl Folding {
    pub fn begin(
        look: crate::look::Look<'_>,
        page: &'static str,
        folded: &[String],
        searching: bool,
    ) -> Self {
        let theme = look.theme;
        let rgb = backcord_iced_kit::theme::rgb(theme.muted);
        let chevrons = [
            look.icon(backcord_iced_kit::icons::Icon::ChevronRight, 12, rgb),
            look.icon(backcord_iced_kit::icons::Icon::ChevronDown, 12, rgb),
        ];
        FOLDS.with(|folds| {
            *folds.borrow_mut() = Some(Folds {
                page,
                folded: folded.to_vec(),
                searching,
                chevrons,
                ink: theme.muted,
                lit: theme.wash(0.06),
            });
        });
        Folding(())
    }
}

impl Drop for Folding {
    fn drop(&mut self) {
        FOLDS.with(|folds| folds.borrow_mut().take());
    }
}

/// The key a section of `page` headed `label` is kept folded by.
pub fn fold_key(page: &str, label: &str) -> String {
    format!("{page}/{label}")
}

/// The message that folds or unfolds the section kept by `key`, where the
/// form's messages are the app's.
fn fold_message<M: 'static>(key: String) -> Option<M> {
    let message: Box<dyn Any> = Box::new(Message::Settings(crate::settings::Event::Fold(key)));
    message.downcast::<M>().ok().map(|message| *message)
}

/// A group's heading: the kit's, marked so a [`group`] or a [`page`] it's
/// in while Settings folds makes it a section's header.
pub fn heading<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    let label: Cow<'a, str> = label.into_fragment();
    let key = label.to_string();
    let plain = backcord_iced_kit::form::heading(theme, label);
    Element::new(Heading { key, plain })
}

/// A group: its parts [`TIGHT`] apart, a heading's section folding.
pub fn group<'a, M: Clone + 'static>(
    parts: impl IntoIterator<Item = Element<'a, M>>,
) -> Element<'a, M> {
    backcord_iced_kit::form::group(fold(parts, TIGHT))
}

/// A page: its title and groups [`GAP`] apart, a heading's section folding.
pub fn page<'a, M: Clone + 'static>(
    parts: impl IntoIterator<Item = Element<'a, M>>,
) -> Element<'a, M> {
    backcord_iced_kit::form::page(fold(parts, GAP))
}

/// A section of a page: its header, its key, whether it's open, and what's
/// under it.
type Section<'a, M> = (Element<'a, M>, u64, bool, Vec<Element<'a, M>>);

/// `parts`, `spacing` apart, with each heading a header and what's under it,
/// up to the next heading, folding: as they are when Settings isn't folding.
fn fold<'a, M: Clone + 'static>(
    parts: impl IntoIterator<Item = Element<'a, M>>,
    spacing: f32,
) -> Vec<Element<'a, M>> {
    let parts: Vec<Element<'a, M>> = parts.into_iter().collect();
    FOLDS.with(|folds| {
        let folds = folds.borrow();
        let Some(folds) = folds.as_ref() else {
            return parts;
        };
        let mut shown = Vec::with_capacity(parts.len());
        // The section being gathered.
        let mut section: Option<Section<'a, M>> = None;
        let end = |(header, key, open, under): Section<'a, M>| -> Element<'a, M> {
            let under = container(column(under).spacing(spacing).width(Length::Fill))
                .padding(Padding::ZERO.top(spacing));
            column![header, widgets::unroll::fold(under, open, key)]
                .width(Length::Fill)
                .into()
        };
        for part in parts {
            let Some(label) = heading_of(&part) else {
                match &mut section {
                    Some((.., under)) => under.push(part),
                    None => shown.push(part),
                }
                continue;
            };
            shown.extend(section.take().map(end));
            let key = fold_key(folds.page, &label);
            let Some(message) = fold_message::<M>(key.clone()) else {
                shown.push(part);
                continue;
            };
            let open = folds.searching || !folds.folded.contains(&key);
            let key = crate::app::key(&key);
            let header = header(folds, label, (open, key), message);
            section = Some((header, key, open, Vec::new()));
        }
        shown.extend(section.take().map(end));
        shown
    })
}

/// A section's header: its chevron and its heading, a click folding it.
fn header<'a, M: Clone + 'a>(
    folds: &Folds,
    label: String,
    (open, key): (bool, u64),
    on: M,
) -> Element<'a, M> {
    button(
        row![
            widgets::turn::turning(open, &folds.chevrons, 12.0, key),
            text(label.clone())
                .size(12)
                .font(BOLD)
                .color(folds.ink)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([2, 4])
    .width(Length::Fill)
    .on_press(on)
    .style(backcord_iced_kit::controls::lit_style(None, folds.lit, 4.0))
    .by_keys(label, folds.ink)
}

/// The heading a part is, if it's one.
fn heading_of<M>(part: &Element<'_, M>) -> Option<String> {
    let widget = part.as_widget();
    if widget.tag() != tree::Tag::of::<Key>() {
        return None;
    }
    match widget.state() {
        tree::State::Some(state) => state.downcast_ref::<Key>().map(|key| key.0.clone()),
        tree::State::None => None,
    }
}

/// A heading's words, as its widget's state says them.
struct Key(String);

/// A heading drawn as the kit's, that says it's one.
struct Heading<'a, M> {
    key: String,
    plain: Element<'a, M>,
}

impl<M> Widget<M, iced::Theme, Renderer> for Heading<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Key>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Key(self.key.clone()))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.plain)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.plain));
    }

    fn size(&self) -> Size<Length> {
        self.plain.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.plain.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.plain
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.plain
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.plain.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.plain.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.plain.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
        self.plain.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
