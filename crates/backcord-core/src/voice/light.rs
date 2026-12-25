//! Who speaks in a call, right now. It changes up to seven times a second
//! with two people talking, and says nothing else of the call: so it isn't
//! part of what a call publishes ([`super::State`]), whose every change
//! builds the window again, but a light each person of the call has, shared
//! by all who hold them, which the call's worker turns on and off
//! ([`turn`]). What draws a light reads it as it's drawn, and is drawn again
//! as it changes, with nothing built or laid out.

use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::SeqCst},
    },
};

use tokio::sync::watch;

/// It was drawn since it last changed.
const DRAWN: u8 = 1;
/// What was made from it is out of date once it changes.
const TOLD: u8 = 2;

/// What read the lights that changed since [`changed`] was last asked.
static READ: AtomicU8 = AtomicU8::new(0);

/// Wakes who follows the lights.
static TURNS: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::channel(()).0);

/// Whether someone speaks: one light for as long as they're in the call,
/// whichever copy of its state is asked. Two are equal when they're the same
/// light, lit or not.
#[derive(Clone, Default)]
pub struct Light(Arc<Lit>);

#[derive(Default)]
struct Lit {
    on: AtomicBool,
    /// When it last went off, in Unix ms; 0 before it ever was on.
    ended: AtomicU64,
    read: AtomicU8,
}

impl Light {
    /// Whether they speak now, for one who asks once and isn't told of a
    /// change.
    pub fn now(&self) -> bool {
        self.0.on.load(SeqCst)
    }

    /// Whether they speak, for what is being drawn: it's drawn again when
    /// that changes.
    pub fn drawn(&self) -> bool {
        self.reads(DRAWN)
    }

    /// Whether they speak, for what is made from it (rows that come and go,
    /// a file): the window hears of the change, as of any other of the
    /// call's.
    pub fn told(&self) -> bool {
        self.reads(TOLD)
    }

    /// When they last stopped speaking, in Unix ms, 0 for never.
    pub fn ended(&self) -> u64 {
        self.0.ended.load(SeqCst)
    }

    /// Marked before it's read, as [`Self::set`] takes the marks after it's
    /// changed: a change is never missed by one who read the light before it.
    fn reads(&self, how: u8) -> bool {
        self.0.read.fetch_or(how, SeqCst);
        self.now()
    }

    /// Turns it on or off: who read it as it was, if it changed.
    fn set(&self, on: bool, now: impl FnOnce() -> u64) -> Option<u8> {
        if self.0.on.swap(on, SeqCst) == on {
            return None;
        }
        if !on {
            self.0.ended.store(now(), SeqCst);
        }
        Some(self.0.read.swap(0, SeqCst))
    }
}

impl From<bool> for Light {
    fn from(on: bool) -> Self {
        Self(Arc::new(Lit {
            on: AtomicBool::new(on),
            ..Default::default()
        }))
    }
}

impl PartialEq for Light {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Light {}

impl std::fmt::Debug for Light {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Light").field(&self.now()).finish()
    }
}

/// The light of `person`, the same one each time.
pub fn light_of(lights: &mut HashMap<String, Light>, person: &str) -> Light {
    if let Some(light) = lights.get(person) {
        return light.clone();
    }
    lights.entry(person.to_owned()).or_default().clone()
}

/// Turns each light as it's said, and wakes who follows them ([`turns`]) if
/// any changed. Whether one did.
pub fn turn<'a>(lights: impl IntoIterator<Item = (&'a Light, bool)>) -> bool {
    let mut read = None;
    for (light, on) in lights {
        if let Some(by) = light.set(on, crate::clock::now_ms) {
            read = Some(read.unwrap_or(0) | by);
        }
    }
    let Some(read) = read else {
        return false;
    };
    READ.fetch_or(read, SeqCst);
    TURNS.send_replace(());
    true
}

/// Wakes each time a light changes, once for those that change together.
pub fn turns() -> watch::Receiver<()> {
    TURNS.subscribe()
}

/// What the lights that changed ask of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    /// Nobody drew them or made anything from them.
    Nothing,
    /// They were drawn: a redraw shows them.
    Redraw,
    /// Something was made from them, which must be made again.
    View,
}

/// What the lights changed since this was last asked ask for.
pub fn changed() -> Asks {
    asks(READ.swap(0, SeqCst))
}

fn asks(read: u8) -> Asks {
    if read & TOLD != 0 {
        Asks::View
    } else if read & DRAWN != 0 {
        Asks::Redraw
    } else {
        Asks::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A light scrolled out of view, or that nobody shows, asks for nothing;
    /// one drawn asks for one redraw, until it's drawn again.
    #[test]
    fn a_light_asks_only_for_what_read_it() {
        let light = Light::default();
        let set = |on| light.set(on, || 7).map(asks);
        assert_eq!(set(true), Some(Asks::Nothing));
        assert_eq!(set(true), None, "as it was");
        assert!(light.drawn());
        assert_eq!(set(false), Some(Asks::Redraw));
        assert_eq!(set(true), Some(Asks::Nothing), "not drawn since");
        assert!(light.drawn() && light.told());
        assert_eq!(set(false), Some(Asks::View));
        assert_eq!(light.ended(), 7);
    }

    /// Every copy of the call's state has the same light, and is equal to
    /// the others whether they speak or not.
    #[test]
    fn a_copy_shares_the_light() {
        let light = Light::default();
        let copy = light.clone();
        light.set(true, || 0);
        assert!(copy.now());
        assert_eq!(copy, light);
        assert_ne!(Light::from(true), light, "another person's");
    }

    /// A call whose people are listed again publishes nothing new for it.
    #[test]
    fn a_person_keeps_their_light() {
        let mut lights = HashMap::new();
        let ann = light_of(&mut lights, "ann");
        assert_eq!(light_of(&mut lights, "ann"), ann);
        assert_ne!(light_of(&mut lights, "bob"), ann);
    }

    #[test]
    fn a_change_wakes_who_follows() {
        let mut follows = turns();
        follows.mark_unchanged();
        let light = Light::default();
        assert!(turn([(&light, true)]));
        assert!(follows.has_changed().expect("the lights' own sender"));
        assert!(!turn([(&light, true)]), "nothing changed");
    }
}
