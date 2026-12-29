//! Controller Navigation's controller (`look_extras.rs` acts on its buttons):
//! read every few hundredths of a second off the UI thread, and only the
//! buttons just pressed come to the window, so nothing runs in the window
//! while none is. On Windows any XInput controller (the first four slots);
//! on Linux the first joystick device, `/dev/input/js0`, with the Xbox
//! layout the kernel gives them. The buttons are XInput's bits everywhere.

use std::time::Duration;

use iced::futures::Stream;

pub const UP: u16 = 0x0001;
pub const DOWN: u16 = 0x0002;
pub const LEFT: u16 = 0x0004;
pub const RIGHT: u16 = 0x0008;
pub const START: u16 = 0x0010;
pub const BACK: u16 = 0x0020;
pub const LB: u16 = 0x0100;
pub const RB: u16 = 0x0200;
pub const A: u16 = 0x1000;
pub const B: u16 = 0x2000;
pub const X: u16 = 0x4000;
pub const Y: u16 = 0x8000;

/// How often the controller is read.
const EVERY: Duration = Duration::from_millis(30);
/// How often one is looked for while there's none.
const LOOKS: Duration = Duration::from_secs(3);

/// How long until the next read: with no controller, once it has `looked`,
/// nothing is read until it's time to look for one again.
fn rest(looked: bool, there: bool) -> Duration {
    if looked && !there { LOOKS } else { EVERY }
}

/// What a button does in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// The channel below (`true`) or above.
    Channel(bool),
    /// The next or last unread channel.
    Unread(bool),
    /// The server below or above.
    Server(bool),
    FirstUnread,
    /// Escape: what's open closes, else the channel is marked read.
    Back,
    Mute,
    Deafen,
    Leave,
    Inbox,
}

/// What the buttons just `pressed` do, in a fixed order.
pub fn acts(pressed: u16) -> Vec<Act> {
    [
        (UP, Act::Channel(false)),
        (DOWN, Act::Channel(true)),
        (LEFT, Act::Unread(false)),
        (RIGHT, Act::Unread(true)),
        (LB, Act::Server(false)),
        (RB, Act::Server(true)),
        (A, Act::FirstUnread),
        (B, Act::Back),
        (X, Act::Mute),
        (Y, Act::Deafen),
        (BACK, Act::Leave),
        (START, Act::Inbox),
    ]
    .into_iter()
    .filter(|(bit, _)| pressed & bit != 0)
    .map(|(_, act)| act)
    .collect()
}

/// The buttons pressed since `before` among those `held` now.
pub fn newly(before: u16, held: u16) -> u16 {
    held & !before
}

/// What a read of the buttons `held` `now` says was just pressed. The first
/// one only notes them: one held as the window comes to the front was pressed
/// for another program.
fn read(held: &mut Option<u16>, now: u16) -> u16 {
    held.replace(now).map_or(0, |before| newly(before, now))
}

/// The buttons just pressed, each time some are, from now on.
pub fn presses() -> impl Stream<Item = u16> + Send + 'static {
    iced::futures::stream::unfold(
        (Reader::default(), None),
        |(mut reader, mut held)| async move {
            loop {
                // At once the first time, so none pressed after is missed.
                if held.is_some() {
                    tokio::time::sleep(reader.rest()).await;
                }
                let pressed = read(&mut held, reader.held());
                if pressed != 0 {
                    return Some((pressed, (reader, held)));
                }
            }
        },
    )
}

/// The controller as read: which slots have one, looked at again now and
/// then, since asking an empty slot is slow.
#[cfg(windows)]
#[derive(Default)]
struct Reader {
    connected: [bool; 4],
    reads: u32,
}

#[cfg(windows)]
mod xinput {
    #[repr(C)]
    #[derive(Default)]
    pub struct Gamepad {
        pub buttons: u16,
        pub left_trigger: u8,
        pub right_trigger: u8,
        pub thumb_lx: i16,
        pub thumb_ly: i16,
        pub thumb_rx: i16,
        pub thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct State {
        pub packet: u32,
        pub gamepad: Gamepad,
    }

    #[link(name = "xinput1_4", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn XInputGetState(index: u32, state: *mut State) -> u32;
    }

    /// Slot `index`'s buttons, if a controller is there.
    pub fn buttons(index: u32) -> Option<u16> {
        let mut state = State::default();
        // SAFETY: XInput writes the state passed, of its layout.
        let result = unsafe { XInputGetState(index, &raw mut state) };
        (result == 0).then_some(state.gamepad.buttons)
    }
}

#[cfg(windows)]
impl Reader {
    fn rest(&self) -> Duration {
        rest(self.reads > 0, self.connected.contains(&true))
    }

    fn held(&mut self) -> u16 {
        // Empty slots are asked again about every 3 seconds: at each read
        // while they all are.
        let rescan = self.reads.is_multiple_of(100) || !self.connected.contains(&true);
        self.reads = self.reads.wrapping_add(1);
        let mut held = 0;
        for (index, connected) in self.connected.iter_mut().enumerate() {
            if !*connected && !rescan {
                continue;
            }
            match xinput::buttons(index as u32) {
                Some(buttons) => {
                    *connected = true;
                    held |= buttons;
                }
                None => *connected = false,
            }
        }
        held
    }
}

/// The joystick device, opened when there's one, and its buttons held.
#[cfg(not(windows))]
#[derive(Default)]
struct Reader {
    device: Option<std::fs::File>,
    held: u16,
    looked: bool,
}

#[cfg(not(windows))]
impl Reader {
    fn rest(&self) -> Duration {
        rest(self.looked, self.device.is_some())
    }

    fn held(&mut self) -> u16 {
        use std::io::Read as _;
        if self.device.is_none() {
            self.looked = true;
            self.device = open();
            self.held = 0;
        }
        let Some(device) = &mut self.device else {
            return 0;
        };
        let mut event = [0u8; 8];
        loop {
            match device.read(&mut event) {
                Ok(8) => self.held = joystick(self.held, &event),
                Ok(_) => break,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    self.device = None;
                    return 0;
                }
            }
        }
        self.held
    }
}

/// `/dev/input/js0`, opened without blocking.
#[cfg(not(windows))]
fn open() -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    /// `O_NONBLOCK` on Linux.
    const NONBLOCK: i32 = 0o4000;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(NONBLOCK)
        .open("/dev/input/js0")
        .ok()
}

/// The buttons held after one of the joystick API's events: its value, its
/// kind (1 a button, 2 an axis, with 0x80 for the first state) and its
/// number, in the Xbox layout: buttons A, B, X, Y, LB, RB, Back, Start; the
/// D-pad as axes 6 and 7.
#[cfg_attr(windows, allow(dead_code))]
pub fn joystick(mut held: u16, event: &[u8; 8]) -> u16 {
    let value = i16::from_le_bytes([event[4], event[5]]);
    let kind = event[6] & !0x80;
    let number = event[7];
    let set = |held: &mut u16, bit: u16, on: bool| {
        if on {
            *held |= bit;
        } else {
            *held &= !bit;
        }
    };
    match kind {
        1 => {
            const BUTTONS: [u16; 8] = [A, B, X, Y, LB, RB, BACK, START];
            if let Some(bit) = BUTTONS.get(usize::from(number)) {
                set(&mut held, *bit, value != 0);
            }
        }
        2 if number == 6 || number == 7 => {
            let (less, more) = if number == 6 {
                (LEFT, RIGHT)
            } else {
                (UP, DOWN)
            };
            set(&mut held, less, value < -16_000);
            set(&mut held, more, value > 16_000);
        }
        _ => {}
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_controller_it_only_looks_for_one_now_and_then() {
        assert_eq!(rest(false, false), EVERY, "the first look comes at once");
        assert_eq!(rest(true, false), LOOKS);
        assert_eq!(rest(true, true), EVERY);
    }

    #[test]
    fn one_held_as_the_reads_begin_acts_only_once_pressed_again() {
        let mut held = None;
        assert_eq!(read(&mut held, A | X), 0, "pressed in a game");
        assert_eq!(read(&mut held, A | X | UP), UP);
        assert_eq!(read(&mut held, UP), 0);
        assert_eq!(read(&mut held, UP | X), X);
    }

    #[test]
    fn only_a_button_just_pressed_acts() {
        assert_eq!(newly(0, A | UP), A | UP);
        assert_eq!(newly(A, A | UP), UP, "held stays quiet");
        assert_eq!(newly(A | UP, 0), 0, "let go");
        assert_eq!(acts(DOWN | X), [Act::Channel(true), Act::Mute]);
        assert_eq!(acts(RB), [Act::Server(true)]);
        assert!(acts(0).is_empty());
    }

    #[test]
    fn the_joystick_api_is_read_in_the_xbox_layout() {
        let event = |value: i16, kind: u8, number: u8| {
            let [low, high] = value.to_le_bytes();
            [0, 0, 0, 0, low, high, kind, number]
        };
        let held = joystick(0, &event(1, 1, 0));
        assert_eq!(held, A);
        let held = joystick(held, &event(1, 0x81, 3));
        assert_eq!(held, A | Y, "the first state counts too");
        let held = joystick(held, &event(0, 1, 0));
        assert_eq!(held, Y);
        let held = joystick(held, &event(32_767, 2, 7));
        assert_eq!(held, Y | DOWN);
        let held = joystick(held, &event(-32_767, 2, 6));
        assert_eq!(held, Y | DOWN | LEFT);
        let held = joystick(held, &event(0, 2, 7));
        assert_eq!(held, Y | LEFT);
        assert_eq!(
            joystick(held, &event(500, 2, 0)),
            held,
            "a stick moves nothing"
        );
    }
}
