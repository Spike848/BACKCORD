//! What the kit's own tests share: a message to send, and the fonts.

use std::sync::Once;

use iced::widget::scrollable::Viewport;

/// What a widget under test sends.
#[derive(Clone, Debug)]
pub enum Message {
    Nothing,
    Scrolled(Viewport),
    /// The pointer came onto a row of a list, or left it.
    Pointed(u64, bool),
    /// What Ctrl+C copied of a `widgets::Selectable`.
    Copied(String),
    /// What a right press on a `widgets::Selectable` sent, selected.
    Menu(String),
}

/// The window's fonts, once, without Twemoji.
pub fn install_fonts() {
    static FONTS: Once = Once::new();
    FONTS.call_once(|| crate::fonts::install(&[]));
}
