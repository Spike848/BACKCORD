//! The client's widgets around one child hand it on whole: what the child
//! shows over the window (a tooltip) shows through every one of them.

use std::cell::Cell;

use iced::{
    Color, Element, Point, Rectangle, Settings, Size,
    widget::{container, image::Handle, text, tooltip},
};
use iced_test::Simulator;

use crate::{
    app::Message,
    widgets::{
        Above, Autoscroll, AutoscrollLook, Below, Corner, CtrlWheel, Drags, Framed, RightPress,
        Scrub, Spot, Watch,
    },
};

/// A box with a tooltip under it.
fn tipped<'a>() -> Element<'a, Message> {
    let tip = container(text("the tip"))
        .padding(8)
        .style(|_| container::Style {
            background: Some(Color::WHITE.into()),
            ..Default::default()
        });
    tooltip(
        container(text("box")).width(80).height(40),
        tip,
        tooltip::Position::Bottom,
    )
    .into()
}

#[test]
fn every_wrapper_shows_its_childs_tooltip() {
    let spot = Cell::new(Rectangle::default());
    let pressed = Cell::new(Point::ORIGIN);
    let picture = Handle::from_rgba(1, 1, vec![0; 4]);
    let look = AutoscrollLook {
        ground: Color::BLACK,
        edge: Color::BLACK,
        dot: Color::BLACK,
        up: picture.clone(),
        down: picture,
    };
    let wrapped: Vec<(&str, Element<'_, Message>)> = vec![
        ("Above", Above::new(tipped(), 4.0).into()),
        ("Below", Below::new(tipped(), 10.0).into()),
        ("Watch", Watch::new(tipped(), None, None).into()),
        (
            "RightPress",
            RightPress::new(tipped(), |_| Message::Menu(crate::menus::Event::Close)).into(),
        ),
        ("Corner", Corner::new(tipped(), 0.0, 0.0).into()),
        ("Spot", Spot::new(tipped(), &spot).into()),
        (
            "RightPress::spot",
            RightPress::spot(tipped(), &pressed).into(),
        ),
        (
            "Drags",
            Drags::new(tipped())
                .click(Message::Menu(crate::menus::Event::Close))
                .into(),
        ),
        (
            "CtrlWheel",
            CtrlWheel::new(
                tipped(),
                |_: &mut (), _| Some(Message::Menu(crate::menus::Event::Close)),
                |_| {},
            )
            .into(),
        ),
        ("Autoscroll", Autoscroll::new(tipped(), &[], look).into()),
        ("Framed", Framed::new(tipped(), Vec::new(), 0.0, 0.0).into()),
        (
            "Scrub",
            Scrub::new(tipped(), |_| Message::Menu(crate::menus::Event::Close)).into(),
        ),
    ];
    for (name, element) in wrapped {
        let mut ui = Simulator::with_size(
            Settings::default(),
            Size::new(300.0, 200.0),
            container(container(element).width(80)).padding(20),
        );
        // In the box, shifted or not; the tooltip comes under it.
        let over = Point::new(60.0, 45.0);
        let under = Rectangle::new(Point::new(20.0, 60.0), Size::new(200.0, 60.0));
        assert!(
            super::hover_draws(&mut ui, over, under),
            "{name}'s child's tooltip"
        );
    }
}

#[test]
fn a_held_scrub_seeks_again_only_where_it_moved_along() {
    let frame = || {
        iced::Event::Window(iced::window::Event::RedrawRequested(
            std::time::Instant::now(),
        ))
    };
    let scrub = Scrub::new(container(text("wave")).width(80).height(40), |at| {
        Message::Menu(crate::menus::Event::Scrolled(at))
    });
    let mut ui = Simulator::with_size(
        Settings::default(),
        Size::new(300.0, 200.0),
        container(scrub).padding(20),
    );
    let moved = |ui: &mut Simulator<'_, Message>, to: Point| {
        ui.point_at(to);
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: to,
        })]);
    };
    moved(&mut ui, Point::new(40.0, 30.0));
    ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
        iced::mouse::Button::Left,
    ))]);
    // Up and down along the same place, then across.
    moved(&mut ui, Point::new(40.0, 50.0));
    ui.simulate([frame()]);
    moved(&mut ui, Point::new(40.0, 25.0));
    ui.simulate([frame()]);
    // Said at the next frame, once.
    moved(&mut ui, Point::new(60.0, 25.0));
    moved(&mut ui, Point::new(80.0, 25.0));
    ui.simulate([frame(), frame()]);
    let seeks: Vec<f32> = ui
        .into_messages()
        .filter_map(|message| match message {
            Message::Menu(crate::menus::Event::Scrolled(at)) => Some(at),
            _ => None,
        })
        .collect();
    assert_eq!(seeks, [0.25, 0.75]);
}

#[test]
fn a_card_at_the_pointer_opens_below_it_while_it_fits() {
    use crate::widgets::{Anchor, Place};
    // 100 px tall at y 90: its foot at 190, inside the 8 px margin of a
    // 200 px window.
    let card: iced::widget::Container<'_, Message> = container(text("card")).width(100).height(100);
    let place = Place::new(card, Point::new(10.0, 90.0), 8.0).anchor(Anchor::Pointer);
    let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 200.0), place);
    let card = ui.find("card").expect("the card");
    assert_eq!(card.visible_bounds().expect("shown").y, 90.0);
}

#[test]
fn a_card_that_fits_neither_below_nor_above_a_pointer_at_the_edge_opens_beside_it() {
    use crate::widgets::{Anchor, Place};
    // 150 px tall in a 200 px window, the pointer half way down: under it,
    // the release of the press that opened a menu could choose a row.
    for at in [280.0, 298.0] {
        let card: iced::widget::Container<'_, Message> =
            container(text("card")).width(200).height(150);
        let place = Place::new(card, Point::new(at, 100.0), 8.0).anchor(Anchor::Pointer);
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 200.0), place);
        let card = ui.find("card").expect("the card");
        let left = card.visible_bounds().expect("shown").x;
        assert!(left + 200.0 < at, "clear of the pointer at {at}: {left}");
        assert!(
            left >= 8.0 && left + 200.0 <= 292.0,
            "inside the window: {left}"
        );
    }
}

/// A button that shows only under the pointer shows, and takes Enter, while
/// it has the keys: Tab reached it before without either.
#[test]
fn a_button_shown_under_the_pointer_takes_enter_from_the_keys() {
    use crate::widgets::{Hover, press};
    use iced::{
        advanced::widget::{Operation, operation::Focusable},
        keyboard::{self, key},
    };
    use iced_runtime::user_interface::{Cache, UserInterface};

    /// Gives the first control it meets the keys.
    struct First(bool);

    impl Operation for First {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            _: Option<&iced::advanced::widget::Id>,
            _: Rectangle,
            state: &mut dyn Focusable,
        ) {
            if !self.0 {
                self.0 = true;
                state.focus();
            }
        }
    }

    let speed = || Message::Clip(crate::playback::Clip::Speed);
    let over = press::key_button(
        "Speed",
        Color::WHITE,
        4.0,
        Some(speed()),
        container(text("1x")).width(40).height(20),
    );
    let tile = Hover::new(container(text("tile")).width(80).height(40), over);
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut ui = UserInterface::build(
        tile,
        Size::new(100.0, 60.0),
        Cache::default(),
        &mut renderer,
    );
    let mut first = First(false);
    ui.operate(&renderer, &mut first);
    assert!(first.0, "Tab meets it");
    let enter = keyboard::Key::Named(key::Named::Enter);
    let mut messages = Vec::new();
    let _ = ui.update(
        &[iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: enter.clone(),
            modified_key: enter,
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            repeat: false,
            text: None,
        })],
        iced::mouse::Cursor::Unavailable,
        &mut renderer,
        &mut iced::advanced::clipboard::Null,
        &mut messages,
    );
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::Clip(crate::playback::Clip::Speed))),
        "Enter presses the speed button"
    );
}
