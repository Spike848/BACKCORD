//! Local Decoration: an avatar decoration this account wears only in
//! BACKCORD's window, which nobody else sees; Discord isn't told.

use std::sync::{PoisonError, RwLock};

/// This account's user id and the decoration's SKU, while one is worn.
static WORN: RwLock<(u64, Option<u64>)> = RwLock::new((0, None));

/// This account's user id, from Discord's Ready.
pub fn set_me(id: &str) {
    if let Ok(id) = id.parse() {
        WORN.write().unwrap_or_else(PoisonError::into_inner).0 = id;
    }
}

/// The decoration to wear, by its SKU, or none.
pub fn set_decoration(sku: Option<u64>) {
    WORN.write().unwrap_or_else(PoisonError::into_inner).1 = sku;
}

/// The decoration the user `user` shows here: this account's local one.
pub fn decoration_for(user: u64) -> Option<u64> {
    let worn = WORN.read().unwrap_or_else(PoisonError::into_inner);
    (worn.0 == user && user != 0).then_some(worn.1).flatten()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_this_account_wears_it() {
        super::set_me("10");
        super::set_decoration(Some(5));
        assert_eq!(super::decoration_for(10), Some(5));
        assert_eq!(super::decoration_for(11), None);
        super::set_decoration(None);
        assert_eq!(super::decoration_for(10), None);
    }
}
