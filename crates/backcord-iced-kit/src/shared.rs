//! A setting the window switches for the whole program, kept in an atomic
//! and read where it acts. In tests (`test-fixtures` for other crates'), a
//! thread that set one reads its own from then on, while the others still
//! read the program's: the tests, each on its thread and side by side, don't
//! switch each other's.

use std::sync::atomic::{AtomicU64, Ordering};

/// What a [`Shared`] can hold, as the bits of a `u64`.
pub trait Bits: Copy {
    fn to_bits(self) -> u64;
    fn from_bits(bits: u64) -> Self;
}

impl Bits for bool {
    fn to_bits(self) -> u64 {
        u64::from(self)
    }
    fn from_bits(bits: u64) -> Self {
        bits != 0
    }
}

macro_rules! unsigned {
    ($($kind:ty),*) => {$(
        impl Bits for $kind {
            fn to_bits(self) -> u64 {
                u64::from(self)
            }
            #[allow(clippy::cast_possible_truncation, reason = "stored from one")]
            fn from_bits(bits: u64) -> Self {
                bits as $kind
            }
        }
        impl Shared<$kind> {
            pub const fn new(value: $kind) -> Self {
                Self::of_bits(value as u64)
            }
        }
    )*};
}

unsigned!(u8, u16, u32, u64);

impl Shared<bool> {
    pub const fn new(value: bool) -> Self {
        Self::of_bits(value as u64)
    }
}

/// One setting for the whole program.
pub struct Shared<T> {
    global: AtomicU64,
    kind: std::marker::PhantomData<T>,
}

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// The settings this thread set itself, by their address: a test's own.
    static OWN: std::cell::RefCell<std::collections::HashMap<usize, u64>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

impl<T: Bits> Shared<T> {
    const fn of_bits(bits: u64) -> Self {
        Self {
            global: AtomicU64::new(bits),
            kind: std::marker::PhantomData,
        }
    }

    pub fn load(&self) -> T {
        #[cfg(any(test, feature = "test-fixtures"))]
        if let Some(bits) = OWN
            .try_with(|own| own.borrow().get(&self.address()).copied())
            .ok()
            .flatten()
        {
            return T::from_bits(bits);
        }
        T::from_bits(self.global.load(Ordering::Relaxed))
    }

    pub fn store(&self, value: T) {
        let bits = value.to_bits();
        // The kit's own tests: one that never set it reads it as it starts,
        // not as another test has it just then.
        #[cfg(not(test))]
        self.global.store(bits, Ordering::Relaxed);
        #[cfg(any(test, feature = "test-fixtures"))]
        let _ = OWN.try_with(|own| own.borrow_mut().insert(self.address(), bits));
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    fn address(&self) -> usize {
        std::ptr::from_ref(self) as usize
    }
}
